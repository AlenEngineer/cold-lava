//! Changes to a workspace's items. Each is checked against what the client saw, read back from
//! the new text before anything is written, written safely, and undoable.

use crate::fields;
use crate::model::{
    self, At, Change, CreateRequest, Day, EditError, EditRequest, EditResult, FileBefore, Item,
    ItemId, ItemKind, Note, Place, RelPath, Rev, Settings, SettingsPart, Status, StatusKind, Undo,
    Unread,
};
use crate::parse::{self, Layout};
use crate::recur::{Occurrence, Recurrence};
use crate::workspace::Workspace;
use crate::write::{self, WriteError};
use regex::Regex;
use std::collections::{BTreeMap, HashMap};
use std::ops::Range;
use std::path::Path;
use std::sync::LazyLock;
use std::{fs, io};

/// What is refused while lode can't read this settings file, and why, as a sentence without a
/// subject: the refusal of an edit, and what a client says when it opens the workspace. Which
/// edits go by which file is `apply`'s and `create`'s `settled` call, below.
pub fn refusing(unread: &Unread) -> String {
    let refused = match unread.part {
        SettingsPart::Tasks => "edits and new tasks are refused",
        SettingsPart::Inbox => "new tasks in the inbox are refused",
    };
    format!("{refused} until lode can read {}", unread.why)
}

/// `req` made on `today`: the day a tick writes as done and a next occurrence counts from.
pub fn apply(ws: &mut Workspace, req: &EditRequest, today: Day) -> Result<EditResult, EditError> {
    let settings = settled(ws, &[SettingsPart::Tasks])?;
    let src = Source::read(ws.root(), &req.path, &settings)?;
    if src.file.is_none() {
        return Err(EditError::NotFound {
            what: req.path.to_string(),
        });
    }
    let i = src.find(&req.item)?;
    let item = &src.note.items[i];
    if item.rev != req.rev {
        return Err(EditError::Changed {
            what: format!("item {} in {}", req.item.0, req.path),
        });
    }
    let planned = match req.changes.as_slice() {
        [Change::Delete] => delete(&src, i, &settings)?,
        [Change::Move { to }] => moved(ws.root(), &src, i, to, &settings)?,
        changes => {
            let old = src.file.clone();
            in_place(src, i, changes, &settings, today)?.planned(old, None)
        }
    };
    planned.commit(ws)
}

/// `changes` made to item `at` of `src` one after another, each read back as meant before the
/// next, which reads the text the one before left: what they leave, and where.
fn in_place(
    mut src: Source,
    mut at: usize,
    changes: &[Change],
    settings: &Settings,
    today: Day,
) -> Result<Changed, EditError> {
    if changes.is_empty() {
        return Err(refused("an edit makes at least one change"));
    }
    let mut created = None;
    for change in changes {
        let item = &src.note.items[at];
        let step = match change {
            Change::Toggle => {
                let to = known(settings, status_of(item)?)?.next;
                restatus(&src, at, &Mark::Status(to), settings, today)?
            }
            Change::SetStatus { symbol } => {
                status_of(item)?;
                restatus(&src, at, &Mark::Status(*symbol), settings, today)?
            }
            Change::Cancel => {
                status_of(item)?;
                let cancelled = settings
                    .statuses
                    .iter()
                    .find(|s| s.kind == StatusKind::Cancelled);
                let none = || refused("none of this workspace's statuses is a cancelled one");
                let to = cancelled.ok_or_else(none)?.symbol;
                restatus(&src, at, &Mark::Status(to), settings, today)?
            }
            Change::SetField { name, value } => {
                let mark = Mark::Field(name.clone(), value.clone());
                restatus(&src, at, &mark, settings, today)?
            }
            Change::SetText { text } => retext(&src, at, text, settings)?,
            Change::Delete | Change::Move { .. } => {
                return Err(refused(
                    "a delete or a move is an edit of its own, not one of several changes",
                ));
            }
        };
        // A next occurrence goes in above the item, so one written before keeps its place.
        created = step.created.or(created);
        at = step.at;
        src = Source::parse(&src.path, Some(step.note.new), settings);
    }
    Ok(Changed { src, at, created })
}

/// What changes made in place leave: the note's text, the item's place in it, and the place of
/// the next occurrence the last completion of a recurring task wrote.
struct Changed {
    src: Source,
    at: usize,
    created: Option<usize>,
}

impl Changed {
    /// The one write that takes the note from `old` to what the changes left. `created`, when
    /// given, is the task the result says was written besides the item.
    fn planned(self, old: Option<String>, created: Option<usize>) -> Planned {
        let Changed {
            src,
            at,
            created: next,
        } = self;
        let created = created.or(next);
        let note = Rewrite {
            path: src.path,
            old,
            new: src.file.unwrap_or_default(),
            after: src.note,
        };
        Planned {
            item: note.after.items[at].clone(),
            in_note: true,
            note_rev: note.after.rev.clone(),
            created: created.map(|c| note.after.items[c].clone()),
            notes: vec![note],
        }
    }
}

/// A new task, `- [ ] ` and its text, at its place: by default at the end of today's inbox note,
/// which is made when missing. With `Settings::created_date` it is dated `➕` today, unless its
/// text says when it was made.
pub fn create(
    ws: &mut Workspace,
    req: &CreateRequest,
    today: Day,
) -> Result<EditResult, EditError> {
    let parts: &[SettingsPart] = match req.place {
        Some(_) => &[SettingsPart::Tasks],
        None => &[SettingsPart::Tasks, SettingsPart::Inbox],
    };
    let settings = settled(ws, parts)?;
    let place = req.place.clone().unwrap_or_else(|| Place {
        path: settings.inbox.path_on(today),
        at: At::End,
    });
    markdown(&place.path)?;
    let mut line = format!("- [ ] {}", one_line(&req.text)?);
    let task = alone(&place.path, &line, &settings).filter(|t| t.kind == ItemKind::Task);
    let mut task = task.ok_or_else(|| {
        refused(match &settings.global_filter {
            Some(filter) => format!(
                "a checkbox is a task in this workspace only when its text holds {filter:?}"
            ),
            None => "those words don't make a task".to_string(),
        })
    })?;
    for (name, value) in &task.fields {
        check(name, value)?;
    }
    if settings.created_date && !task.fields.contains_key("created") {
        line = with_field(&line, "created", Some(&today.to_string()))?;
        task.fields.insert("created".into(), today.to_string());
    }
    let dest = Source::read(ws.root(), &place.path, &settings)?;
    let slot = Slot::find(&dest, &place.at, None)?;
    let block = Prefix::default().moved(&line, &slot.prefix, dest.eol());
    let mut want = dest.seen.clone();
    want.insert(slot.index, Seen::of(&task, slot.depth));
    let note = Rewrite::new(
        &dest,
        vec![slot.splice(dest.text(), block)],
        &want,
        &settings,
    )?;
    let planned = if req.changes.is_empty() {
        let item = note.after.items[slot.index].clone();
        Planned {
            note_rev: note.after.rev.clone(),
            created: Some(item.clone()),
            item,
            in_note: true,
            notes: vec![note],
        }
    } else {
        let made = Source::parse(&place.path, Some(note.new), &settings);
        let changed = in_place(made, slot.index, &req.changes, &settings, today)?;
        let at = changed.at;
        changed.planned(dest.file, Some(at))
    };
    planned.commit(ws)
}

/// Puts back each file an edit wrote, in order, when every one still holds what the edit wrote;
/// else `Changed`, and nothing is written. A file the edit made is removed.
pub fn undo(ws: &mut Workspace, undo: &Undo) -> Result<(), EditError> {
    let mut now = Vec::with_capacity(undo.files.len());
    for file in &undo.files {
        let changed = || EditError::Changed {
            what: file.path.to_string(),
        };
        let bytes = fs::read(file.path.to_fs(ws.root())).map_err(|e| match e.kind() {
            io::ErrorKind::NotFound => changed(),
            _ => EditError::Io {
                why: format!("{}: {e}", file.path),
            },
        })?;
        if Rev::of(&bytes) != file.after {
            return Err(changed());
        }
        now.push(bytes);
    }
    let mut done = Vec::new();
    for (file, bytes) in undo.files.iter().zip(now) {
        let put = match &file.before {
            Some(before) => write::replace(ws.root(), &file.path, &bytes, before.as_bytes()),
            None => write::remove(ws.root(), &file.path, &bytes),
        };
        put.map_err(|e| halfway(unwritten(ws.root(), &file.path, e), &done))?;
        ws.reload(&file.path);
        done.push(file.path.clone());
    }
    Ok(())
}

/// A change ready to write: each note's new text, read back as meant, and what the result says.
struct Planned {
    /// In the order to write them: a move's destination before its source.
    notes: Vec<Rewrite>,
    item: Item,
    /// Whether `item` is in the note it wrote: a deleted one is not.
    in_note: bool,
    note_rev: Rev,
    created: Option<Item>,
}

impl Planned {
    /// Writes each note that changes, in order, and reads it into the workspace. The undo puts
    /// them back in the opposite order, so one that stops halfway leaves a copy, never a loss.
    fn commit(self, ws: &mut Workspace) -> Result<EditResult, EditError> {
        let mut files = Vec::new();
        let mut done = Vec::new();
        for note in self.notes {
            if note.old.as_deref() == Some(note.new.as_str()) {
                continue;
            }
            let written = match &note.old {
                Some(old) => {
                    write::replace(ws.root(), &note.path, old.as_bytes(), note.new.as_bytes())
                }
                None => write::create(ws.root(), &note.path, note.new.as_bytes()),
            };
            written.map_err(|e| halfway(unwritten(ws.root(), &note.path, e), &done))?;
            ws.reload(&note.path);
            done.push(note.path.clone());
            files.push(FileBefore {
                after: Rev::of(note.new.as_bytes()),
                path: note.path,
                before: note.old,
            });
        }
        files.reverse();
        // The workspace's copy has what only the whole workspace decides, like `blocked`. It is
        // read only from the note lode wrote, while that note still holds what lode wrote: a
        // deleted item's id can pass to a twin, and another program can change the note between
        // the write and the reload.
        let note = ws
            .note(&self.item.path)
            .filter(|n| self.in_note && n.rev == self.note_rev);
        let read = |item: Item| {
            note.and_then(|n| n.items.iter().find(|i| i.id == item.id))
                .cloned()
                .unwrap_or(item)
        };
        Ok(EditResult {
            item: read(self.item),
            note_rev: self.note_rev,
            created: self.created.map(read),
            undo: Undo { files },
        })
    }
}

/// A write that failed after others were made says which were.
fn halfway(e: EditError, done: &[RelPath]) -> EditError {
    if done.is_empty() {
        return e;
    }
    let done: Vec<&str> = done.iter().map(RelPath::as_str).collect();
    EditError::Io {
        why: format!("{} was written, then this failed: {e}", done.join(" and ")),
    }
}

/// A note as a change reads it: its text (none when there is no file), its items with where they
/// are written, and how each reads.
struct Source {
    path: RelPath,
    file: Option<String>,
    note: Note,
    layout: Vec<Layout>,
    seen: Vec<Seen>,
}

impl Source {
    fn read(root: &Path, path: &RelPath, settings: &Settings) -> Result<Source, EditError> {
        let file = match fs::read(path.to_fs(root)) {
            Ok(bytes) => Some(
                String::from_utf8(bytes)
                    .map_err(|_| refused(format!("{path} isn't UTF-8 text")))?,
            ),
            Err(e) if e.kind() == io::ErrorKind::NotFound => None,
            Err(e) => {
                return Err(EditError::Io {
                    why: format!("{path}: {e}"),
                });
            }
        };
        Ok(Source::parse(path, file, settings))
    }

    fn parse(path: &RelPath, file: Option<String>, settings: &Settings) -> Source {
        let (note, layout) = parse::read(path, file.as_deref().unwrap_or_default(), settings);
        Source {
            path: path.clone(),
            seen: outline(&note),
            file,
            note,
            layout,
        }
    }

    fn text(&self) -> &str {
        self.file.as_deref().unwrap_or_default()
    }

    fn find(&self, id: &ItemId) -> Result<usize, EditError> {
        let found = self.note.items.iter().position(|i| &i.id == id);
        found.ok_or_else(|| EditError::NotFound {
            what: format!("item {} in {}", id.0, self.path),
        })
    }

    /// Item `i` and the items nested under it, which follow it.
    fn subtree(&self, i: usize) -> Range<usize> {
        let depth = self.seen[i].depth;
        let end = self.seen[i + 1..].iter().position(|s| s.depth <= depth);
        i..end.map_or(self.seen.len(), |n| i + 1 + n)
    }

    /// The bytes of item `i` and everything nested in it, as whole lines.
    fn lines_of(&self, i: usize) -> Range<usize> {
        let start = line_start(self.text(), self.note.items[i].line);
        start..line_start(self.text(), self.layout[i].end)
    }

    /// The bytes a delete or a move takes out for item `i`: `lines_of`, and when a blank line is
    /// before them, or nothing is, the blank lines after them too, so the gap left isn't
    /// doubled. Not when a move puts the lines back among those blank lines, at `back`.
    fn taken(&self, i: usize, back: Option<u32>) -> Range<usize> {
        let line = self.note.items[i].line;
        let gap = self.gap(i);
        let after = gap.end;
        let end = if gap.start < line || line == 0 {
            match back {
                Some(b) if (line..=after).contains(&b) => self.layout[i].end,
                _ => after,
            }
        } else {
            self.layout[i].end
        };
        lines(self.text(), line, end)
    }

    /// The lines from the first of the blank lines before item `i` to the line after the last
    /// of those after it and everything nested in it.
    fn gap(&self, i: usize) -> Range<u32> {
        let blank = |n: u32| n < self.line_count() && self.line(n).trim().is_empty();
        let mut start = self.note.items[i].line;
        while start > 0 && blank(start - 1) {
            start -= 1;
        }
        let mut end = self.layout[i].end;
        while blank(end) {
            end += 1;
        }
        start..end
    }

    /// Whether lines put at `slot` would be where item `i` is: as deep, indented the same, and
    /// with nothing but blank lines between.
    fn holds(&self, i: usize, slot: &Slot) -> bool {
        let gap = self.gap(i);
        slot.depth == self.seen[i].depth
            && slot.prefix == self.prefix(i)
            && (gap.start..=gap.end).contains(&slot.line)
    }

    /// Line `n` without its ending.
    fn line(&self, n: u32) -> &str {
        self.text()[lines(self.text(), n, n + 1)].trim_end_matches(['\n', '\r'])
    }

    fn line_count(&self) -> u32 {
        self.text().matches('\n').count() as u32 + 1
    }

    /// The line after the last that isn't blank in `from..to`, or `from` when all are.
    fn filled(&self, from: u32, to: u32) -> u32 {
        let last = (from..to).rev().find(|&n| !self.line(n).trim().is_empty());
        last.map_or(from, |n| n + 1)
    }

    fn eol(&self) -> &'static str {
        eol_of(self.text())
    }

    fn prefix(&self, i: usize) -> Prefix {
        Prefix::of(self.line(self.note.items[i].line))
    }

    /// What starts a line nested one level under item `a`: its first child's prefix, else its
    /// own and one step more, a tab when the note nests with tabs.
    fn child_prefix(&self, a: usize) -> Prefix {
        let items = &self.note.items;
        if let Some(child) = items
            .iter()
            .find(|i| i.parent.as_ref() == Some(&items[a].id))
        {
            return Prefix::of(self.line(child.line));
        }
        let line = self.line(items[a].line);
        let tabs = (items.iter().filter(|i| i.parent.is_some()))
            .any(|i| Prefix::of(self.line(i.line)).indent.contains('\t'));
        let step = match LIST_ITEM.captures(line) {
            _ if tabs => "\t".to_string(),
            Some(c) => " ".repeat(c[3].len() + c[4].len().clamp(1, 4)),
            None => "  ".to_string(),
        };
        let mut prefix = Prefix::of(line);
        prefix.indent.push_str(&step);
        prefix
    }
}

/// The line ending a text writes: its first one, `\n` when it has none.
fn eol_of(text: &str) -> &'static str {
    match text.find('\n') {
        Some(n) if text[..n].ends_with('\r') => "\r\n",
        _ => "\n",
    }
}

/// An item as a reader of its note sees it, wherever it is written: what a change must leave as
/// it meant. `depth` is how many list items it is nested in.
#[derive(Clone, Debug, PartialEq)]
struct Seen {
    depth: usize,
    kind: ItemKind,
    text: String,
    level: Option<u8>,
    status: Option<char>,
    done: Option<bool>,
    fields: BTreeMap<String, String>,
    tags: Vec<String>,
    block_id: Option<String>,
}

impl Seen {
    fn of(item: &Item, depth: usize) -> Seen {
        Seen {
            depth,
            kind: item.kind,
            text: item.text.clone(),
            level: item.level,
            status: item.status,
            done: item.done,
            fields: item.fields.clone(),
            tags: item.tags.clone(),
            block_id: item.block_id.clone(),
        }
    }

    /// `the task "Pay rent"`, for a person.
    fn named(&self) -> String {
        format!("the {} {:?}", kind_word(self.kind), self.text)
    }

    /// How this reads unlike `want`, each difference as words for a person.
    fn unlike(&self, want: &Seen) -> Vec<String> {
        let Seen {
            depth,
            kind,
            text,
            level,
            status,
            done,
            fields,
            tags,
            block_id,
        } = self;
        let Seen {
            depth: want_depth,
            kind: want_kind,
            text: want_text,
            level: want_level,
            status: want_status,
            done: want_done,
            fields: want_fields,
            tags: want_tags,
            block_id: want_block_id,
        } = want;
        let mut said = Vec::new();
        if kind != want_kind {
            said.push(format!("it would be a {}", kind_word(*kind)));
        }
        if depth != want_depth {
            said.push(format!("it would be nested {depth} deep, not {want_depth}"));
        }
        if text != want_text {
            said.push(format!("its words would be {text:?}"));
        }
        if level != want_level {
            said.push("its heading level would change".into());
        }
        if (status, done) != (want_status, want_done) {
            let marked = |s: Option<char>| s.map_or("none".into(), |c| format!("[{c}]"));
            said.push(format!(
                "its status would be {}, not {}",
                marked(*status),
                marked(*want_status)
            ));
        }
        let names = fields.keys().chain(want_fields.keys());
        let names: std::collections::BTreeSet<&String> = names.collect();
        for name in names {
            match (fields.get(name), want_fields.get(name)) {
                (Some(got), None) => said.push(format!("it would gain the field {name} {got}")),
                (None, Some(_)) => said.push(format!("it would lose the field {name}")),
                (Some(got), Some(meant)) if got != meant => {
                    said.push(format!("its {name} would be {got}, not {meant}"))
                }
                _ => {}
            }
        }
        if tags != want_tags {
            let listed = |t: &[String]| match t {
                [] => "none".to_string(),
                t => t
                    .iter()
                    .map(|t| format!("#{t}"))
                    .collect::<Vec<_>>()
                    .join(" "),
            };
            said.push(format!(
                "its tags would be {}, not {}",
                listed(tags),
                listed(want_tags)
            ));
        }
        if block_id != want_block_id {
            let id = |b: &Option<String>| b.as_ref().map_or("none".into(), |b| format!("^{b}"));
            said.push(format!(
                "its block id would be {}, not {}",
                id(block_id),
                id(want_block_id)
            ));
        }
        said
    }
}

fn kind_word(kind: ItemKind) -> &'static str {
    match kind {
        ItemKind::Task => "task",
        ItemKind::Heading => "heading",
        ItemKind::ListItem => "list item",
    }
}

fn outline(note: &Note) -> Vec<Seen> {
    let mut depths: HashMap<&ItemId, usize> = HashMap::new();
    let mut seen = Vec::with_capacity(note.items.len());
    for item in &note.items {
        let parent = item.parent.as_ref().and_then(|p| depths.get(p));
        let depth = parent.map_or(0, |d| d + 1);
        depths.insert(&item.id, depth);
        seen.push(Seen::of(item, depth));
    }
    seen
}

/// A note's new text, read back as meant.
struct Rewrite {
    path: RelPath,
    /// `None`: no file is there, and writing makes it.
    old: Option<String>,
    new: String,
    after: Note,
}

impl Rewrite {
    /// The new text is read before anything is written: its items must be those `want` holds,
    /// in order and as deep. Ids aren't compared, since a change to an item's words or place
    /// moves its id, and the rest of what it reads as decides them.
    fn new(
        src: &Source,
        splices: Vec<(Range<usize>, String)>,
        want: &[Seen],
        settings: &Settings,
    ) -> Result<Rewrite, EditError> {
        let new = spliced(src.text(), splices);
        let after = parse::note(&src.path, &new, settings);
        let got = outline(&after);
        let wrong = (0..got.len().max(want.len())).find(|&n| got.get(n) != want.get(n));
        if let Some(n) = wrong {
            let why = match (got.get(n), want.get(n)) {
                (Some(got), Some(want)) => format!(
                    "{} would read differently: {}",
                    want.named(),
                    got.unlike(want).join("; ")
                ),
                (Some(got), None) => format!("{} would be read as an item too", got.named()),
                (None, Some(want)) => format!("{} would be lost", want.named()),
                (None, None) => unreachable!("`wrong` is a place where the two differ"),
            };
            return Err(EditError::ReadBack {
                why: format!("{}: {why}", src.path),
            });
        }
        let held = |seen: &[Seen], id: &str| {
            let ids = seen.iter().filter_map(|s| s.block_id.as_deref());
            ids.filter(|b| *b == id).count()
        };
        let ids = got.iter().filter_map(|s| s.block_id.as_deref());
        if let Some(twice) = ids
            .clone()
            .find(|id| held(&got, id) > held(&src.seen, id).max(1))
        {
            return Err(refused(format!(
                "{} already has a block with the id ^{twice}, and a block id names one block in \
                 a note",
                src.path
            )));
        }
        Ok(Rewrite {
            path: src.path.clone(),
            old: src.file.clone(),
            new,
            after,
        })
    }
}

/// `text` with each range replaced. At one place, an insertion goes before a replacement.
fn spliced(text: &str, mut splices: Vec<(Range<usize>, String)>) -> String {
    splices.sort_by_key(|(range, _)| (range.start, range.end));
    let mut out = String::with_capacity(text.len());
    let mut at = 0;
    for (range, with) in splices {
        out.push_str(text.get(at..range.start).unwrap_or_default());
        out.push_str(&with);
        at = at.max(range.end);
    }
    out.push_str(&text[at..]);
    out
}

/// The item read from `line` alone.
fn alone(path: &RelPath, line: &str, settings: &Settings) -> Option<Item> {
    parse::note(path, line, settings).items.into_iter().next()
}

/// `text` as one line of words, refused when empty or broken over lines.
fn one_line(text: &str) -> Result<&str, EditError> {
    let text = text.trim();
    if text.contains(['\n', '\r']) {
        return Err(refused("an item's words are one line"));
    }
    if text.is_empty() {
        return Err(refused("an item needs words"));
    }
    Ok(text)
}

/// A change writes notes only.
fn markdown(path: &RelPath) -> Result<(), EditError> {
    match path.extension() {
        Some("md") => Ok(()),
        _ => Err(refused(format!(
            "{path} isn't a note: a note's name ends in .md"
        ))),
    }
}

/// A change that keeps an item's lines where they are: to its checkbox, or to one field.
enum Mark {
    Status(char),
    Field(String, Option<String>),
}

/// Fields to write (`Some`) or take out (`None`), in order.
type Fields = Vec<(String, Option<String>)>;

/// What a mark does to an item: the status it moves to, then the fields it changes, and the next
/// occurrence of a recurring task it completes.
struct Plan {
    status: Option<char>,
    fields: Fields,
    next: Option<Next>,
}

/// A recurring task's next occurrence: the status it starts in, and the fields it changes from
/// the task's.
struct Next {
    status: char,
    fields: Fields,
}

/// The fields a recurring task writes its rule in. `repeat` is how the Tasks plugin's Dataview
/// format writes it.
const RECURRING: [&str; 2] = ["recurrence", "repeat"];

/// The rule a recurring task's field holds, refused when lode can't follow it.
fn recurrence(rule: &str) -> Result<Recurrence, EditError> {
    Recurrence::parse(rule)
        .map_err(|why| refused(format!("lode can't follow the recurrence {rule:?}: {why}")))
}

fn plan(item: &Item, mark: &Mark, settings: &Settings, today: Day) -> Result<Plan, EditError> {
    let symbol = match mark {
        Mark::Field(name, value) => {
            return Ok(Plan {
                status: None,
                fields: vec![(name.clone(), value.clone())],
                next: None,
            });
        }
        Mark::Status(symbol) => *symbol,
    };
    let to = known(settings, symbol)?;
    let from = item.status.and_then(|s| settings.status(s));
    // As the Tasks plugin dates a task: the day it became done, or cancelled, written as it
    // becomes so, kept while it stays so, and taken out when it is anything else.
    let mut fields = Vec::new();
    for (kind, field) in [
        (StatusKind::Done, "done"),
        (StatusKind::Cancelled, "cancelled"),
    ] {
        if to.kind != kind {
            fields.push((field.to_string(), None));
        } else if from.is_none_or(|s| s.kind != kind) && settings.done_date {
            fields.push((field.to_string(), Some(today.to_string())));
        }
    }
    // Only becoming done writes the next occurrence, as in the Tasks plugin: not a cancel.
    let completes = to.kind == StatusKind::Done && from.is_none_or(|s| s.kind != StatusKind::Done);
    let mut next = None;
    if completes && let Some(rule) = RECURRING.iter().find_map(|k| item.fields.get(*k)) {
        let (done, upcoming) = recurs(item, rule, to, settings, today)?;
        fields.extend(done);
        next = upcoming;
    }
    Ok(Plan {
        status: Some(symbol),
        fields,
        next,
    })
}

/// What completing recurring `item` on `today` writes besides its status and done date: the
/// fields its line changes, and its next occurrence, none after its last. With several times a
/// day, the done line keeps the time it was done at, and the next occurrence is the next time,
/// which `[next:: …]` names unless it is the first. The next occurrence's dates move as its rule
/// says, its status is of kind todo, and it has none of the days it was done or cancelled. It is
/// made today (`➕`) with `Settings::created_date`, and otherwise has no day it was made, as the
/// Tasks plugin's `createNextOccurrence` writes it.
fn recurs(
    item: &Item,
    rule: &str,
    done: &Status,
    settings: &Settings,
    today: Day,
) -> Result<(Fields, Option<Next>), EditError> {
    let rule = recurrence(rule)?;
    let until = item.fields.get(fields::UNTIL);
    let until = until.map(|u| Day::parse(u).map_err(|why| refused(format!("its until: {why}"))));
    let until = until.transpose()?.map(Day::date);
    let times = &item.times;
    let slot = (item.slot.as_ref()).and_then(|s| times.iter().position(|t| t == s));
    let recurring = |why| refused(format!("the task recurs, but {why}"));
    let now = Occurrence::of(&item.fields, slot.unwrap_or(0)).map_err(recurring)?;
    let next = now.next(&rule, times.len(), until, today.date());
    let next = next.map_err(recurring)?;
    let several = times.len() > 1;
    let mut line = Vec::new();
    if several {
        line.push((fields::TIME.into(), Some(times[now.slot].to_string())));
        line.push((fields::NEXT.into(), None));
    }
    let Some(next) = next else {
        return Ok((line, None));
    };
    let dates = next.dates.iter().map(|(name, day)| {
        let day = day.format("%Y-%m-%d").to_string();
        (name.to_string(), Some(day))
    });
    let at = (next.slot > 0).then(|| times[next.slot].to_string());
    let at = several.then(|| (fields::NEXT.to_string(), at));
    let made = settings.created_date.then(|| today.to_string());
    let undated = [("done", None), ("cancelled", None), ("created", made)];
    let undated = undated.map(|(name, day)| (name.to_string(), day));
    let todo = settings
        .status(done.next)
        .filter(|s| s.kind == StatusKind::Todo);
    let todo = todo.or_else(|| {
        settings
            .statuses
            .iter()
            .find(|s| s.kind == StatusKind::Todo)
    });
    let next = Next {
        status: todo.map_or(' ', |s| s.symbol),
        fields: dates.chain(at).chain(undated).collect(),
    };
    Ok((line, Some(next)))
}

/// A mark on item `i`: its lines rewritten in place, and a recurring task's next occurrence
/// written on a new line above it.
fn restatus(
    src: &Source,
    i: usize,
    mark: &Mark,
    settings: &Settings,
    today: Day,
) -> Result<Step, EditError> {
    let item = &src.note.items[i];
    let plan = plan(item, mark, settings, today)?;
    let span = lines(src.text(), item.line, item.end_line);
    let changed = changed_lines(&src.text()[span.clone()], &plan)?;
    let mut want = src.seen.clone();
    want[i] = marked(&src.seen[i], plan.status, &plan.fields, settings);
    let mut splices = vec![(span.clone(), changed)];
    let mut at = i;
    if let Some(next) = &plan.next {
        let (line, seen) = occurrence(src, i, next, settings)?;
        splices.push((span.start..span.start, line));
        want.insert(i, seen);
        at = i + 1;
    }
    Ok(Step {
        note: Rewrite::new(src, splices, &want, settings)?,
        at,
        created: plan.next.map(|_| i),
    })
}

/// One change made in place to a note's text, read back: the item's place in it, and the place
/// of the next occurrence it wrote.
struct Step {
    note: Rewrite,
    at: usize,
    created: Option<usize>,
}

/// `seen` with the status and fields a change writes.
fn marked(
    seen: &Seen,
    status: Option<char>,
    fields: &[(String, Option<String>)],
    settings: &Settings,
) -> Seen {
    let mut seen = seen.clone();
    if let Some(to) = status {
        seen.status = Some(to);
        seen.done = settings.status(to).map(|s| s.done);
    }
    for (name, value) in fields {
        match value {
            Some(v) => seen.fields.insert(name.clone(), v.clone()),
            None => seen.fields.remove(name),
        };
    }
    seen
}

/// Item `i`'s next occurrence as a line: its words on one line with the occurrence's status and
/// fields, and without the block id, which only one line may have.
fn occurrence(
    src: &Source,
    i: usize,
    next: &Next,
    settings: &Settings,
) -> Result<(String, Seen), EditError> {
    let item = &src.note.items[i];
    let layout = &src.layout[i];
    let lead = &src.text()[line_start(src.text(), item.line)..layout.words.start];
    if lead.contains('\n') {
        return Err(refused("the task's checkbox isn't on its first line"));
    }
    let end = match item.block_id {
        Some(_) => layout
            .kept
            .last()
            .map_or(layout.written.len(), |id| id.start),
        None => layout.written.len(),
    };
    let mut words = layout.written[layout.after_checkbox..end]
        .trim_end()
        .to_string();
    for (name, value) in &next.fields {
        words = with_field(&words, name, value.as_deref())?;
    }
    let line = format!("{lead}[{}] {words}{}", next.status, src.eol());
    let mut seen = marked(&src.seen[i], Some(next.status), &next.fields, settings);
    seen.block_id = None;
    Ok((line, seen))
}

/// Item `i` with `text` for its words, written on one line after its checkbox, with its fields
/// and block id after them.
fn retext(src: &Source, i: usize, text: &str, settings: &Settings) -> Result<Step, EditError> {
    let item = &src.note.items[i];
    let layout = &src.layout[i];
    let text = one_line(text)?;
    let checkbox = layout.written[..layout.after_checkbox].trim_end();
    let kept = layout.kept.iter().map(|k| layout.written[k.clone()].trim());
    let words: Vec<&str> = [checkbox, text]
        .into_iter()
        .filter(|w| !w.is_empty())
        .chain(kept)
        .collect();
    let words = words.join(" ");
    let marker = if item.kind == ItemKind::Heading {
        "#"
    } else {
        "-"
    };
    let read = alone(&src.path, &format!("{marker} {words}"), settings);
    let read = read.filter(|r| r.kind == item.kind && r.status == item.status);
    let read = read.ok_or_else(|| match (&settings.global_filter, item.kind) {
        (Some(filter), ItemKind::Task) => refused(format!(
            "a checkbox is a task in this workspace only when its text holds {filter:?}"
        )),
        _ => refused(format!("{text:?} would make it another kind of item")),
    })?;
    if read.fields != item.fields || read.block_id != item.block_id {
        return Err(refused(format!(
            "{text:?} holds a field or a block id: set those with set-field"
        )));
    }
    let mut want = src.seen.clone();
    want[i].text = read.text;
    want[i].tags = read.tags;
    Ok(Step {
        note: Rewrite::new(src, vec![(layout.words.clone(), words)], &want, settings)?,
        at: i,
        created: None,
    })
}

/// Item `i` and everything nested under it, taken out.
fn delete(src: &Source, i: usize, settings: &Settings) -> Result<Planned, EditError> {
    let item = &src.note.items[i];
    in_a_list(item)?;
    let mut want = src.seen.clone();
    want.drain(src.subtree(i));
    let out = (src.taken(i, None), String::new());
    let note = Rewrite::new(src, vec![out], &want, settings)?;
    Ok(Planned {
        item: item.clone(),
        in_note: false,
        note_rev: note.after.rev.clone(),
        created: None,
        notes: vec![note],
    })
}

/// Item `i` and everything nested under it, taken to `to` and indented for where they land.
fn moved(
    root: &Path,
    src: &Source,
    i: usize,
    to: &Place,
    settings: &Settings,
) -> Result<Planned, EditError> {
    in_a_list(&src.note.items[i])?;
    let same = to.path == src.path;
    let read;
    let dest = if same {
        src
    } else {
        markdown(&to.path)?;
        read = Source::read(root, &to.path, settings)?;
        &read
    };
    let sub = src.subtree(i);
    let slot = Slot::find(dest, &to.at, same.then(|| sub.clone()))?;
    if same && src.holds(i, &slot) {
        return Ok(Planned {
            item: src.note.items[i].clone(),
            in_note: true,
            note_rev: src.note.rev.clone(),
            created: None,
            notes: Vec::new(),
        });
    }
    let lines = src.lines_of(i);
    let taken = src.taken(i, same.then_some(slot.line));
    let from = src.prefix(i);
    let block = from.moved(&src.text()[lines], &slot.prefix, dest.eol());
    let depth = |s: &Seen| s.depth - src.seen[i].depth + slot.depth;
    let entries = src.seen[sub.clone()].iter().map(|s| Seen {
        depth: depth(s),
        ..s.clone()
    });
    let put = slot.splice(dest.text(), block);
    if same {
        let at = if slot.index >= sub.end {
            slot.index - sub.len()
        } else {
            slot.index
        };
        let mut want = src.seen.clone();
        let entries: Vec<Seen> = entries.collect();
        want.drain(sub);
        want.splice(at..at, entries);
        let note = Rewrite::new(src, vec![(taken, String::new()), put], &want, settings)?;
        return Ok(Planned {
            item: note.after.items[at].clone(),
            in_note: true,
            note_rev: note.after.rev.clone(),
            created: None,
            notes: vec![note],
        });
    }
    let mut there = dest.seen.clone();
    there.splice(slot.index..slot.index, entries);
    let mut here = src.seen.clone();
    here.drain(sub);
    let there = Rewrite::new(dest, vec![put], &there, settings)?;
    let here = Rewrite::new(src, vec![(taken, String::new())], &here, settings)?;
    Ok(Planned {
        item: there.after.items[slot.index].clone(),
        in_note: true,
        note_rev: there.after.rev.clone(),
        created: None,
        notes: vec![there, here],
    })
}

/// A heading's section would stay behind if it moved or went: lode moves and deletes list items.
fn in_a_list(item: &Item) -> Result<(), EditError> {
    match item.kind {
        ItemKind::Heading => Err(refused(
            "a heading's section would stay behind: lode moves and deletes list items and tasks",
        )),
        ItemKind::Task | ItemKind::ListItem => Ok(()),
    }
}

/// Where lines go in a note: before line `line`, at `index` among its items, `depth` list items
/// deep, each line starting with `prefix`.
struct Slot {
    line: u32,
    index: usize,
    depth: usize,
    prefix: Prefix,
}

impl Slot {
    /// Where `at` is in `dest`. `moving`: the items a move within the note takes, which nothing
    /// goes next to or under.
    fn find(dest: &Source, at: &At, moving: Option<Range<usize>>) -> Result<Slot, EditError> {
        let anchor = |id: &ItemId| {
            let a = dest.find(id)?;
            match &moving {
                Some(moving) if moving.contains(&a) => Err(refused(
                    "an item can't go next to or under itself, or what's nested under it",
                )),
                _ => Ok(a),
            }
        };
        let items = &dest.note.items;
        let top = |line, index| Slot {
            line,
            index,
            depth: 0,
            prefix: Prefix::default(),
        };
        Ok(match at {
            At::End => top(dest.filled(0, dest.line_count()), items.len()),
            At::InSection { heading } => {
                let h = anchor(heading)?;
                let level = items[h]
                    .level
                    .ok_or_else(|| refused("in-section takes a heading"))?;
                let next = (items.iter().enumerate().skip(h + 1))
                    .find(|(_, i)| i.level.is_some_and(|l| l <= level));
                let (end, index) =
                    next.map_or((dest.line_count(), items.len()), |(k, i)| (i.line, k));
                top(dest.filled(dest.layout[h].end, end), index)
            }
            At::Before { item } => {
                let a = anchor(item)?;
                Slot {
                    line: items[a].line,
                    index: a,
                    depth: dest.seen[a].depth,
                    prefix: dest.prefix(a),
                }
            }
            At::After { item } => {
                let a = anchor(item)?;
                Slot {
                    line: dest.layout[a].end,
                    index: dest.subtree(a).end,
                    depth: dest.seen[a].depth,
                    prefix: dest.prefix(a),
                }
            }
            At::Under { item } => {
                let a = anchor(item)?;
                if items[a].kind == ItemKind::Heading {
                    return Err(refused(
                        "nothing is nested under a heading: put it in-section",
                    ));
                }
                Slot {
                    line: dest.layout[a].end,
                    index: dest.subtree(a).end,
                    depth: dest.seen[a].depth + 1,
                    prefix: dest.child_prefix(a),
                }
            }
        })
    }

    /// The splice that puts `block`, whole lines, here in `text`.
    fn splice(&self, text: &str, block: String) -> (Range<usize>, String) {
        let at = line_start(text, self.line);
        if at == text.len() && !text.is_empty() && !text.ends_with('\n') {
            let eol = eol_of(text);
            let block = block.strip_suffix(eol).unwrap_or(&block);
            return (at..at, format!("{eol}{block}"));
        }
        (at..at, block)
    }
}

/// What starts each line of a list item where it is written: the quote markers it is in, then
/// its indentation.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct Prefix {
    quote: String,
    indent: String,
}

/// A list item's first line: quote markers, indentation, its marker and the space after it.
static LIST_ITEM: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^((?:[ \t]*>[ \t]?)*)([ \t]*)([-*+]|\d{1,9}[.)])([ \t]+|$)")
        .expect("the list item pattern")
});

impl Prefix {
    fn of(line: &str) -> Prefix {
        LIST_ITEM
            .captures(line)
            .map_or_else(Prefix::default, |c| Prefix {
                quote: c[1].to_string(),
                indent: c[2].to_string(),
            })
    }

    /// `lines`, whole lines written here, as written at `to`, each ending with `eol`.
    fn moved(&self, lines: &str, to: &Prefix, eol: &str) -> String {
        let mut out = String::with_capacity(lines.len());
        for line in lines.split_inclusive('\n') {
            let rest = self.strip(line.trim_end_matches(['\n', '\r']));
            if rest.trim().is_empty() {
                out.push_str(to.quote.trim_end());
            } else {
                out.push_str(&to.quote);
                out.push_str(&to.indent);
                out.push_str(rest);
            }
            out.push_str(eol);
        }
        out
    }

    /// `line` without this prefix: as many quote markers, then this indentation, or as much
    /// whitespace as it is wide when the line is indented another way.
    fn strip<'l>(&self, line: &'l str) -> &'l str {
        let mut rest = line;
        for _ in 0..self.quote.matches('>').count() {
            match rest.trim_start_matches([' ', '\t']).strip_prefix('>') {
                Some(after) => rest = after.strip_prefix([' ', '\t']).unwrap_or(after),
                None => break,
            }
        }
        if let Some(after) = rest.strip_prefix(self.indent.as_str()) {
            return after;
        }
        let width = columns(&self.indent);
        let mut column = 0;
        for (n, c) in rest.char_indices() {
            column = match c {
                ' ' => column + 1,
                '\t' => column + 4 - column % 4,
                _ => return &rest[n..],
            };
            if column > width {
                return &rest[n..];
            }
        }
        ""
    }
}

/// How wide whitespace is, a tab reaching the next multiple of 4.
fn columns(s: &str) -> usize {
    s.chars()
        .fold(0, |c, ch| if ch == '\t' { c + 4 - c % 4 } else { c + 1 })
}

fn status_of(item: &Item) -> Result<char, EditError> {
    match item.status {
        Some(s) if item.kind == ItemKind::Task => Ok(s),
        _ => Err(refused("not a task")),
    }
}

fn known(settings: &Settings, symbol: char) -> Result<&Status, EditError> {
    let unknown = || refused(format!("[{symbol}] isn't a status this workspace knows"));
    settings.status(symbol).ok_or_else(unknown)
}

/// `lines` is the item's lines with their line endings. Only the checkbox and the fields the
/// plan names change; every other byte stays.
fn changed_lines(lines: &str, plan: &Plan) -> Result<String, EditError> {
    let mut out = lines.to_string();
    if let Some(to) = plan.status {
        let checkbox = CHECKBOX.captures(first_line(&out)).and_then(|c| c.get(1));
        let at = checkbox
            .ok_or_else(|| refused("the item's first line has no checkbox"))?
            .range();
        out.replace_range(at, to.encode_utf8(&mut [0; 4]));
    }
    for (name, value) in &plan.fields {
        out = with_field(&out, name, value.as_deref())?;
    }
    Ok(out)
}

static CHECKBOX: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^(?:[ \t]*>)*[ \t]*(?:[-*+]|\d{1,9}[.)])[ \t]+\[(.)\]")
        .expect("the checkbox pattern")
});

static BLOCK_ID: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"[ \t]\^[A-Za-z0-9-]+$").expect("the block id pattern"));

fn first_line(text: &str) -> &str {
    let line = text.split('\n').next().unwrap_or_default();
    line.strip_suffix('\r').unwrap_or(line)
}

/// Set where the item already writes the field, else added at the end of its first line,
/// before a block id that ends it. A Dataview field is added before the Tasks emoji there,
/// which the Tasks plugin reads only at the end of a line. `None` takes it out.
fn with_field(text: &str, name: &str, value: Option<&str>) -> Result<String, EditError> {
    let form = Form::of(name);
    if let Some(v) = value {
        check(name, v)?;
    }
    let (range, with) = match (form.find(text, name).as_slice(), value) {
        ([], None) => return Ok(text.to_string()),
        ([], Some(v)) => {
            let line = first_line(text).trim_end_matches([' ', '\t']);
            let at = BLOCK_ID.find(line).map_or(line.len(), |m| m.start());
            let field = form.written(name, v);
            match parse::EMOJI.find(&line[..at]) {
                Some(emoji) if matches!(form, Form::Inline) => {
                    (emoji.start()..emoji.start(), format!("{field} "))
                }
                _ => (at..at, format!(" {field}")),
            }
        }
        ([found], Some(v)) => (found.value.clone(), form.in_place(found, v)),
        ([found], None) => (cut(text, found.whole.clone()), String::new()),
        _ => {
            return Err(refused(format!(
                "{name} is written more than once on this item"
            )));
        }
    };
    let mut out = text.to_string();
    out.replace_range(range, &with);
    Ok(out)
}

/// Whether an edit writes `value` in field `name`, or why it refuses to.
pub(crate) fn check(name: &str, value: &str) -> Result<(), EditError> {
    Form::of(name).check(name, value)?;
    if RECURRING.contains(&name) {
        recurrence(value)?;
    }
    Ok(())
}

/// How a field is written.
#[derive(Clone, Copy)]
enum Form {
    /// The Tasks plugin's emoji and a date: `📅 2026-01-01`. Any of the field's emoji is found,
    /// and the first is written.
    Date(&'static [&'static str]),
    /// `🔁 every week`.
    Recurrence,
    /// One emoji, which is the value: `⏫` is `high`.
    Priority,
    /// An emoji and the task ids of `fields::IDS`, with the pattern of the value: `⛔ ab,cd`.
    Ids(&'static str, &'static str),
    /// Dataview's `[name:: value]`.
    Inline,
}

/// A field as the item writes it: all of it, and where its value is.
struct Found {
    whole: Range<usize>,
    value: Range<usize>,
    emoji: bool,
}

impl Form {
    fn of(name: &str) -> Form {
        if let Some(&(_, emoji, value)) = fields::IDS.iter().find(|(n, ..)| *n == name) {
            return Form::Ids(emoji, value);
        }
        match name {
            "recurrence" => Form::Recurrence,
            "priority" => Form::Priority,
            _ => fields::DATES
                .iter()
                .find(|(n, _)| *n == name)
                .map_or(Form::Inline, |&(_, emoji)| Form::Date(emoji)),
        }
    }

    fn check(self, name: &str, value: &str) -> Result<(), EditError> {
        let why = match self {
            _ if value.contains(['\n', '\r']) => format!("{name} can't hold a line break"),
            Form::Date(_) if Day::parse(value).is_err() => {
                format!("{name} is a day, YYYY-MM-DD, and {value:?} isn't one")
            }
            Form::Priority if priority(value).is_none() => {
                "priority is highest, high, medium, low or lowest".into()
            }
            Form::Ids(_, ids)
                if !Regex::new(&format!("^(?:{ids})$")).is_ok_and(|re| re.is_match(value)) =>
            {
                match name {
                    "onCompletion" => format!(
                        "{value:?} isn't what becomes of a done task: one word, keep or delete"
                    ),
                    _ => format!(
                        "{value:?} isn't a task id: letters, digits, - and _, several at commas"
                    ),
                }
            }
            Form::Inline
                if name.is_empty() || name.contains(['[', ']', '(', ')', ':', '\n', '\r']) =>
            {
                format!(
                    "{name:?} can't name a field, which holds no brackets, colons or line breaks"
                )
            }
            Form::Inline if name == fields::UNTIL && Day::parse(value).is_err() => {
                format!("until is a day, YYYY-MM-DD, and {value:?} isn't one")
            }
            Form::Inline
                if [fields::TIME, fields::NEXT].contains(&name)
                    && model::Slot::list(value).is_none() =>
            {
                format!(
                    "{name} is a time of day like 09:00, a span like 09:00-10:15, or several between commas"
                )
            }
            _ => return Ok(()),
        };
        Err(refused(why))
    }

    fn find(self, text: &str, name: &str) -> Vec<Found> {
        let pattern = match self {
            Form::Date(emoji) => format!(
                r"(?:{})\x{{FE0F}}?[ \t]*(\d{{4}}-\d{{2}}-\d{{2}})",
                fields::any(emoji.iter().copied())
            ),
            Form::Recurrence => format!(
                r"{}\x{{FE0F}}?[ \t]*([A-Za-z0-9, !]*[A-Za-z0-9!])",
                regex::escape(fields::RECURRENCE)
            ),
            Form::Priority => format!(
                r"(?:{})\x{{FE0F}}?",
                fields::any(fields::PRIORITIES.iter().map(|(_, emoji)| *emoji))
            ),
            Form::Ids(emoji, ids) => format!(r"{}\x{{FE0F}}?[ \t]*({ids})", regex::escape(emoji)),
            Form::Inline => return inline(text, name),
        };
        let re = Regex::new(&pattern).expect("a field's emoji pattern");
        let read = parse::read_emoji(first_line(text));
        let read = |c: &regex::Captures| {
            read.iter()
                .any(|r| c.get(0).is_some_and(|m| m.start() == r.start))
        };
        let emoji = re.captures_iter(text).filter(read).map(|c| {
            let whole = c.get(0).expect("a match");
            let value = c.get(1).unwrap_or(whole).range();
            Found {
                whole: whole.range(),
                value,
                emoji: true,
            }
        });
        emoji.chain(inline(text, name)).collect()
    }

    fn written(self, name: &str, value: &str) -> String {
        match self {
            Form::Date(emoji) => format!("{} {value}", emoji[0]),
            Form::Recurrence => format!("{} {value}", fields::RECURRENCE),
            Form::Priority => priority(value).unwrap_or_default().into(),
            Form::Ids(emoji, _) => format!("{emoji} {value}"),
            Form::Inline => format!("[{name}:: {value}]"),
        }
    }

    fn in_place(self, found: &Found, value: &str) -> String {
        match self {
            Form::Priority if found.emoji => priority(value).unwrap_or_default().into(),
            _ => value.into(),
        }
    }
}

fn priority(value: &str) -> Option<&'static str> {
    fields::PRIORITIES
        .iter()
        .find(|(n, _)| *n == value)
        .map(|(_, emoji)| *emoji)
}

/// A bracket inside the value (`[owner:: [[Ana]]]`) is counted, so the field ends at its own.
fn inline(text: &str, name: &str) -> Vec<Found> {
    let open = format!(r"[\[(][ \t]*{}[ \t]*::", regex::escape(name));
    let open = Regex::new(&open).expect("an escaped name");
    let field = |m: regex::Match| {
        let (o, c) = if text[m.start()..].starts_with('[') {
            ('[', ']')
        } else {
            ('(', ')')
        };
        let mut depth = 0usize;
        for (i, ch) in text[m.end()..].char_indices() {
            match ch {
                '\n' => return None,
                ch if ch == c && depth == 0 => {
                    let end = m.end() + i;
                    let whole = m.start()..end + c.len_utf8();
                    return Some(Found {
                        whole,
                        value: trimmed(text, m.end()..end),
                        emoji: false,
                    });
                }
                ch if ch == c => depth -= 1,
                ch if ch == o => depth += 1,
                _ => {}
            }
        }
        None
    };
    open.find_iter(text).filter_map(field).collect()
}

fn trimmed(text: &str, r: Range<usize>) -> Range<usize> {
    let s = &text[r.clone()];
    let start = r.start + (s.len() - s.trim_start_matches([' ', '\t']).len());
    let end = r.start + s.trim_end_matches([' ', '\t']).len();
    start..end.max(start)
}

/// With one space beside it, the one before else the one after, so no double space is left.
fn cut(text: &str, r: Range<usize>) -> Range<usize> {
    if text[..r.start].ends_with([' ', '\t']) {
        r.start - 1..r.end
    } else if text[r.end..].starts_with([' ', '\t']) {
        r.start..r.end + 1
    } else {
        r
    }
}

/// Where line `n` (0-based) starts; the text's end when it has fewer lines.
fn line_start(text: &str, n: u32) -> usize {
    match n {
        0 => 0,
        n => text
            .match_indices('\n')
            .nth(n as usize - 1)
            .map_or(text.len(), |(i, _)| i + 1),
    }
}

/// The bytes of lines `from..to` (0-based, end exclusive), line endings included.
fn lines(text: &str, from: u32, to: u32) -> Range<usize> {
    let start = line_start(text, from);
    start..line_start(text, to).max(start)
}

fn unwritten(root: &Path, path: &RelPath, e: WriteError) -> EditError {
    match e {
        WriteError::Changed => EditError::Changed {
            what: path.to_string(),
        },
        WriteError::Kept(at) => EditError::Changed {
            what: format!(
                "{path} (another program wrote it while lode saved, and that text is kept at {})",
                at.strip_prefix(root).unwrap_or(&at).display()
            ),
        },
        WriteError::Link => refused(format!("{path} is a symlink or inside one")),
        WriteError::Io(e) => EditError::Io {
            why: format!("{path}: {e}"),
        },
    }
}

/// The workspace's settings, when lode could read every settings file this edit goes by: the
/// Tasks plugin's always (a done date, which lines are tasks), the inbox's when the edit adds to
/// it. Writing by the defaults instead would go against what the person set, so the edit is
/// refused until lode can read them.
fn settled(ws: &Workspace, parts: &[SettingsPart]) -> Result<Settings, EditError> {
    let settings = ws.settings();
    match settings.unread.iter().find(|u| parts.contains(&u.part)) {
        None => Ok(settings.clone()),
        Some(unread) => Err(refused(refusing(unread))),
    }
}

fn refused(why: impl Into<String>) -> EditError {
    EditError::Refused { why: why.into() }
}

/// A field as an edit writes it into a line: a Tasks plugin field as its emoji (`📅 2026-12-10`),
/// any other as `[name:: value]`.
pub fn written(name: &str, value: &str) -> String {
    Form::of(name).written(name, value)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn today() -> Day {
        Day::parse("2026-12-10").unwrap()
    }

    fn task(status: char, fields: &[(&str, &str)]) -> Item {
        let path = RelPath::new("n.md").unwrap();
        Item {
            id: ItemId::of(&path, ItemKind::Task, "t"),
            rev: Rev::of(b""),
            kind: ItemKind::Task,
            path,
            line: 0,
            end_line: 1,
            text: String::new(),
            level: None,
            status: Some(status),
            done: Settings::default().status(status).map(|s| s.done),
            state: None,
            day: None,
            times: vec![],
            slot: None,
            when: None,
            blocked: false,
            fields: fields
                .iter()
                .map(|(k, v)| (k.to_string(), v.to_string()))
                .collect(),
            tags: vec![],
            block_id: None,
            parent: None,
            section: None,
        }
    }

    /// `lines` after `mark`, made on 2026-12-09.
    fn edited(lines: &str, item: &Item, mark: Mark) -> Result<String, EditError> {
        let plan = plan(
            item,
            &mark,
            &Settings::default(),
            Day::parse("2026-12-09").unwrap(),
        )?;
        changed_lines(lines, &plan)
    }

    fn set(name: &str, value: Option<&str>) -> Mark {
        Mark::Field(name.into(), value.map(Into::into))
    }

    #[test]
    fn a_tick_writes_the_done_date_and_an_untick_takes_it_out() {
        let open = task(' ', &[("due", "2026-12-10")]);
        let ticked = edited("- [ ] Pay rent 📅 2026-12-10\n", &open, Mark::Status('x'));
        assert_eq!(
            ticked.unwrap(),
            "- [x] Pay rent 📅 2026-12-10 ✅ 2026-12-09\n"
        );

        let done = task('x', &[("due", "2026-12-10"), ("done", "2026-12-01")]);
        let unticked = edited(
            "- [x] Pay rent ✅ 2026-12-01 📅 2026-12-10\n",
            &done,
            Mark::Status(' '),
        );
        assert_eq!(unticked.unwrap(), "- [ ] Pay rent 📅 2026-12-10\n");
    }

    #[test]
    fn a_cancel_writes_the_cancelled_date_and_reopening_takes_it_out() {
        let cancel = || Mark::Status('-');
        let open = edited("- [ ] Pay rent\n", &task(' ', &[]), cancel());
        assert_eq!(open.unwrap(), "- [-] Pay rent ❌ 2026-12-09\n");

        let done = task('x', &[("done", "2026-12-01")]);
        let was_done = edited("- [x] Pay rent ✅ 2026-12-01\n", &done, cancel());
        assert_eq!(was_done.unwrap(), "- [-] Pay rent ❌ 2026-12-09\n");

        let cancelled = task('-', &[("cancelled", "2026-12-01")]);
        let reopened = edited(
            "- [-] Pay rent ❌ 2026-12-01\n",
            &cancelled,
            Mark::Status(' '),
        );
        assert_eq!(reopened.unwrap(), "- [ ] Pay rent\n");
    }

    #[test]
    fn the_block_id_the_line_endings_and_the_other_lines_are_kept() {
        let lines = "> - [ ] Pay rent ^rent  \r\n>   by card\r\n";
        let ticked = edited(lines, &task(' ', &[]), Mark::Status('x'));
        assert_eq!(
            ticked.unwrap(),
            "> - [x] Pay rent ✅ 2026-12-09 ^rent  \r\n>   by card\r\n"
        );
    }

    #[test]
    fn a_field_is_added_replaced_where_it_is_and_taken_out() {
        let any = task(' ', &[]);
        let line = "- [ ] Call Ana #home ^call\n";
        let due = edited(line, &any, set("due", Some("2026-12-10"))).unwrap();
        assert_eq!(due, "- [ ] Call Ana #home 📅 2026-12-10 ^call\n");
        let moved = edited(
            "- [ ] Call Ana 📅 2026-12-10 #home\n",
            &any,
            set("due", Some("2026-12-11")),
        );
        assert_eq!(moved.unwrap(), "- [ ] Call Ana 📅 2026-12-11 #home\n");
        let other_emoji = edited(
            "- [ ] Call 📆 2026-12-10\n",
            &any,
            set("due", Some("2026-12-11")),
        );
        assert_eq!(other_emoji.unwrap(), "- [ ] Call 📆 2026-12-11\n");
        let words = edited(
            "- [ ] Pay 📅 2025-12-01 early\n",
            &any,
            set("due", Some("2026-01-01")),
        );
        assert_eq!(
            words.unwrap(),
            "- [ ] Pay 📅 2025-12-01 early 📅 2026-01-01\n",
            "an emoji the Tasks plugin doesn't read, mid-line, is words"
        );
        assert_eq!(edited(&due, &any, set("due", None)).unwrap(), line);

        let owner = edited(line, &any, set("owner", Some("[[Ana]]"))).unwrap();
        assert_eq!(owner, "- [ ] Call Ana #home [owner:: [[Ana]]] ^call\n");
        let bo = edited(&owner, &any, set("owner", Some("Bo")));
        assert_eq!(bo.unwrap(), "- [ ] Call Ana #home [owner:: Bo] ^call\n");
        assert_eq!(edited(&owner, &any, set("owner", None)).unwrap(), line);

        let high = edited(line, &any, set("priority", Some("high"))).unwrap();
        assert_eq!(high, "- [ ] Call Ana #home ⏫ ^call\n");
        assert_eq!(
            edited(&high, &any, set("priority", Some("low"))).unwrap(),
            "- [ ] Call Ana #home 🔽 ^call\n"
        );

        let dated = "- [ ] Call Ana 🔁 every week 📅 2026-12-10 ^call\n";
        let at = edited(dated, &any, set("time", Some("09:00-09:30"))).unwrap();
        assert_eq!(
            at, "- [ ] Call Ana [time:: 09:00-09:30] 🔁 every week 📅 2026-12-10 ^call\n",
            "before the Tasks emoji, which the Tasks plugin reads only at the end of a line"
        );
    }

    #[test]
    fn what_lode_cant_do_right_is_refused() {
        let recurring = task(' ', &[("recurrence", "every 6 hours")]);
        let water = edited(
            "- [ ] Water 🔁 every 6 hours\n",
            &recurring,
            Mark::Status('x'),
        );
        assert!(matches!(water, Err(EditError::Refused { .. })), "{water:?}");
        let at = edited("- [ ] a\n", &task(' ', &[]), set("time", Some("9am")));
        assert!(matches!(at, Err(EditError::Refused { .. })), "{at:?}");
        let till = set("recurrence", Some("every day until 2027-01-01"));
        let till = edited("- [ ] a\n", &task(' ', &[]), till);
        assert!(matches!(till, Err(EditError::Refused { .. })), "{till:?}");
        let unknown = edited("- [ ] Odd\n", &task(' ', &[]), Mark::Status('?'));
        assert!(
            matches!(unknown, Err(EditError::Refused { .. })),
            "{unknown:?}"
        );
        for (field, day) in [
            ("due", "soon"),
            ("due", "2026-02-30"),
            ("scheduled", "2026-1-5"),
            ("until", "2026-13-01"),
        ] {
            let not_a_day = edited("- [ ] a\n", &task(' ', &[]), set(field, Some(day)));
            assert!(
                matches!(not_a_day, Err(EditError::Refused { .. })),
                "{field} {day}: {not_a_day:?}"
            );
        }
        let then = edited(
            "- [ ] a\n",
            &task(' ', &[]),
            set("onCompletion", Some("bin it")),
        );
        assert!(
            matches!(&then, Err(EditError::Refused { why }) if why.contains("keep or delete")),
            "{then:?}"
        );
    }

    fn workspace(name: &str, files: &[(&str, &str)]) -> Workspace {
        let root = crate::write::tests::folder(name);
        for (path, text) in files {
            fs::write(root.join(path), text).unwrap();
        }
        Workspace::open(&root).unwrap()
    }

    fn rel(path: &str) -> RelPath {
        RelPath::new(path).unwrap()
    }

    fn item(ws: &Workspace, path: &str, text: &str) -> Item {
        let note = ws.note(&rel(path)).unwrap();
        note.items.iter().find(|i| i.text == text).unwrap().clone()
    }

    fn text(ws: &Workspace, path: &str) -> String {
        fs::read_to_string(ws.root().join(path)).unwrap()
    }

    fn change(item: &Item, change: Change) -> EditRequest {
        changes(item, vec![change])
    }

    fn changes(item: &Item, changes: Vec<Change>) -> EditRequest {
        EditRequest {
            path: item.path.clone(),
            item: item.id.clone(),
            rev: item.rev.clone(),
            changes,
        }
    }

    fn field(name: &str, value: Option<&str>) -> Change {
        Change::SetField {
            name: name.into(),
            value: value.map(Into::into),
        }
    }

    #[test]
    fn several_changes_are_one_write_with_one_undo_and_a_refused_one_writes_nothing() {
        let before = "- [ ] Call Ana ^call\r\n- [ ] Other\r\n";
        let mut ws = workspace("edit-several", &[("n.md", before)]);
        let call = item(&ws, "n.md", "Call Ana");
        let when = vec![
            field("time", Some("09:00")),
            field("recurrence", Some("every week")),
            field("due", Some("2026-12-24")),
            Change::SetText {
                text: "Call Ana back".into(),
            },
        ];
        let done = apply(&mut ws, &changes(&call, when), today()).unwrap();
        let written = "- [ ] Call Ana back [time:: 09:00] 🔁 every week 📅 2026-12-24 ^call\r\n- [ ] Other\r\n";
        assert_eq!(text(&ws, "n.md"), written);
        assert_eq!(done.item.text, "Call Ana back");
        assert_eq!(done.undo.files.len(), 1, "one file, put back in one step");
        undo(&mut ws, &done.undo).unwrap();
        assert_eq!(text(&ws, "n.md"), before);

        let soon = vec![field("due", Some("2026-12-24")), field("due", Some("soon"))];
        let refused = apply(&mut ws, &changes(&call, soon), today());
        assert!(
            matches!(refused, Err(EditError::Refused { .. })),
            "{refused:?}"
        );
        let gone = vec![field("due", Some("2026-12-24")), Change::Delete];
        let refused = apply(&mut ws, &changes(&call, gone), today());
        assert!(
            matches!(refused, Err(EditError::Refused { .. })),
            "{refused:?}"
        );
        assert_eq!(text(&ws, "n.md"), before, "nothing written");

        let late = "- [ ] alpha 📅 2026-12-12 [p:: 1]  ^blk\n";
        fs::write(ws.root().join("k.md"), late).unwrap();
        ws.reload(&rel("k.md"));
        let alpha = item(&ws, "k.md", "alpha 📅 2026-12-12");
        let unread = apply(&mut ws, &change(&alpha, field("p", None)), today());
        let Err(EditError::ReadBack { why }) = unread else {
            panic!("{unread:?}")
        };
        assert_eq!(
            why,
            "k.md: the task \"alpha 📅 2026-12-12\" would read differently: its words would \
             be \"alpha\"; it would gain the field due 2026-12-12",
            "a read-back refusal says in words what would go wrong"
        );
        assert_eq!(text(&ws, "k.md"), late, "nothing written");

        let req = CreateRequest {
            place: Some(Place {
                path: rel("n.md"),
                at: At::End,
            }),
            text: "Book the dentist".into(),
            changes: vec![field("scheduled", Some("2026-12-14"))],
        };
        let made = create(&mut ws, &req, today()).unwrap();
        assert_eq!(
            text(&ws, "n.md"),
            format!("{before}- [ ] Book the dentist ⏳ 2026-12-14\r\n")
        );
        assert_eq!(made.created.as_ref(), Some(&made.item));
        undo(&mut ws, &made.undo).unwrap();
        assert_eq!(text(&ws, "n.md"), before);
    }

    #[test]
    fn a_tick_is_written_read_back_and_undone_and_a_stale_one_is_refused() {
        let before = "# Rent\n- [ ] Pay rent 📅 2026-12-10 ^rent\r\n- [ ] Other\n";
        let mut ws = workspace("edit-tick", &[("n.md", before)]);
        let rent = item(&ws, "n.md", "Pay rent");
        let tick = change(&rent, Change::Toggle);

        let done = apply(&mut ws, &tick, today()).unwrap();
        let written = format!(
            "# Rent\n- [x] Pay rent 📅 2026-12-10 ✅ {} ^rent\r\n- [ ] Other\n",
            today()
        );
        assert_eq!(text(&ws, "n.md"), written);
        assert_eq!((&done.item.id, done.item.status), (&rent.id, Some('x')));

        let stale = apply(&mut ws, &tick, today());
        assert!(matches!(stale, Err(EditError::Changed { .. })), "{stale:?}");
        assert_eq!(text(&ws, "n.md"), written);

        undo(&mut ws, &done.undo).unwrap();
        assert_eq!(text(&ws, "n.md"), before, "undone byte for byte");
        let again = undo(&mut ws, &done.undo);
        assert!(matches!(again, Err(EditError::Changed { .. })), "{again:?}");

        let done = apply(&mut ws, &tick, today()).unwrap();
        let theirs = format!("{written}- [ ] Added in vim\n");
        fs::write(ws.root().join("n.md"), &theirs).unwrap();
        let undone = undo(&mut ws, &done.undo);
        assert!(
            matches!(undone, Err(EditError::Changed { .. })),
            "{undone:?}"
        );
        assert_eq!(text(&ws, "n.md"), theirs, "another program's text stays");
    }

    #[test]
    fn a_task_moves_to_another_note_with_its_subtasks_and_undo_puts_both_back() {
        let trip = concat!(
            "# Before\n",
            "- [ ] Pack the kit 📅 2026-12-12\n",
            "\t- [ ] Rock hammer\n",
            "\t\t- [x] Spare chisel ✅ 2026-12-05\n",
            "\n",
            "\tWrapped in a towel.\n",
            "- [ ] Book the truck\n",
        );
        let kit = "Kit list\r\n\r\n- Gear\r\n\t- [ ] Rope\r\n\r\nLast line";
        let mut ws = workspace("edit-move", &[("Trip.md", trip), ("Kit.md", kit)]);
        let pack = item(&ws, "Trip.md", "Pack the kit");
        let rope = item(&ws, "Kit.md", "Rope");
        let to = Place {
            path: rel("Kit.md"),
            at: At::After {
                item: rope.id.clone(),
            },
        };
        let moved = apply(&mut ws, &change(&pack, Change::Move { to }), today()).unwrap();
        assert_eq!(
            text(&ws, "Kit.md"),
            concat!(
                "Kit list\r\n\r\n- Gear\r\n\t- [ ] Rope\r\n",
                "\t- [ ] Pack the kit 📅 2026-12-12\r\n",
                "\t\t- [ ] Rock hammer\r\n",
                "\t\t\t- [x] Spare chisel ✅ 2026-12-05\r\n",
                "\r\n",
                "\t\tWrapped in a towel.\r\n",
                "\r\nLast line",
            )
        );
        assert_eq!(text(&ws, "Trip.md"), "# Before\n- [ ] Book the truck\n");
        assert_eq!(moved.item.path, rel("Kit.md"));
        assert_eq!(
            moved.item.parent, rope.parent,
            "a sibling of Rope, under Gear"
        );
        assert_eq!(
            ws.note(&rel("Kit.md")).unwrap().items.len(),
            5,
            "Gear, Rope, Pack the kit and its two subtasks"
        );

        undo(&mut ws, &moved.undo).unwrap();
        assert_eq!(
            (text(&ws, "Trip.md"), text(&ws, "Kit.md")),
            (trip.into(), kit.into())
        );

        let truck = item(&ws, "Trip.md", "Book the truck");
        let to = Place {
            path: rel("Trip.md"),
            at: At::Before { item: truck.id },
        };
        let stayed = apply(&mut ws, &change(&pack, Change::Move { to }), today()).unwrap();
        assert_eq!(text(&ws, "Trip.md"), trip, "already there: nothing written");
        assert!(stayed.undo.files.is_empty());
    }

    #[test]
    fn a_deleted_task_takes_its_subtasks_and_leaves_no_wider_gap() {
        let before = "## Today\n\n- [ ] Call Ana\n  - [ ] Find her number\n\n## Later\n";
        let mut ws = workspace("edit-delete", &[("n.md", before)]);
        let call = item(&ws, "n.md", "Call Ana");
        let gone = apply(&mut ws, &change(&call, Change::Delete), today()).unwrap();
        assert_eq!(text(&ws, "n.md"), "## Today\n\n## Later\n");
        assert_eq!(gone.item, call, "the task as it was");

        undo(&mut ws, &gone.undo).unwrap();
        assert_eq!(text(&ws, "n.md"), before);

        let twins = "- [ ] a 📅 2026-12-01\n- [ ] a 📅 2026-12-02\n";
        let mut ws = workspace("edit-delete-twin", &[("n.md", twins)]);
        let first = ws.note(&rel("n.md")).unwrap().items[0].clone();
        let gone = apply(&mut ws, &change(&first, Change::Delete), today()).unwrap();
        assert_eq!(text(&ws, "n.md"), "- [ ] a 📅 2026-12-02\n");
        assert_eq!(
            gone.item, first,
            "the deleted twin, not the one now at its id"
        );
    }

    #[test]
    fn a_new_task_lands_in_the_inbox_note_made_for_it() {
        let lode = "inbox = \"Inbox {date}\"\n";
        let mut ws = workspace("edit-create", &[(".lode.toml", lode), ("a.md", "")]);
        for unread in [
            "Call Ana 📅 2026-02-30",
            "Call Ana 🔁 every fortnight",
            "Call Ana 🔁 every 0 weeks",
        ] {
            let req = CreateRequest {
                place: None,
                text: unread.into(),
                changes: Vec::new(),
            };
            let refused = create(&mut ws, &req, today());
            assert!(
                matches!(refused, Err(EditError::Refused { .. })),
                "a field lode can't follow: {refused:?}"
            );
        }
        let req = CreateRequest {
            place: None,
            text: " Call Ana 🔁 every week 📅 2026-12-24 ".into(),
            changes: Vec::new(),
        };
        let made = create(&mut ws, &req, today()).unwrap();
        let inbox = format!("Inbox {}.md", today());
        assert_eq!(
            text(&ws, &inbox),
            "- [ ] Call Ana 🔁 every week 📅 2026-12-24\n"
        );
        assert_eq!(made.created.as_ref(), Some(&made.item));
        assert_eq!(
            (made.item.path.as_str(), made.item.text.as_str()),
            (inbox.as_str(), "Call Ana")
        );
        assert_eq!(made.undo.files[0].before, None);

        undo(&mut ws, &made.undo).unwrap();
        assert!(
            !ws.root().join(&inbox).exists(),
            "the note lode made is gone"
        );
        assert!(ws.note(&rel(&inbox)).is_none());

        let tasks = ws.root().join(".obsidian/plugins/obsidian-tasks-plugin");
        fs::create_dir_all(&tasks).unwrap();
        fs::write(tasks.join("data.json"), r#"{ "setCreatedDate": true }"#).unwrap();
        ws.rescan().unwrap();
        for text in ["Call Bo ^bo", "Call Cy ➕ 2026-01-01"] {
            let req = CreateRequest {
                place: None,
                text: text.into(),
                changes: Vec::new(),
            };
            create(&mut ws, &req, today()).unwrap();
        }
        assert_eq!(
            text(&ws, &inbox),
            format!(
                "- [ ] Call Bo ➕ {} ^bo\n- [ ] Call Cy ➕ 2026-01-01\n",
                today()
            ),
            "dated the day it was made, as the Tasks plugin is set to, unless its words date it"
        );
        let req = CreateRequest {
            place: None,
            text: "Call Bo again ^bo".into(),
            changes: Vec::new(),
        };
        let twice = create(&mut ws, &req, today());
        assert!(
            matches!(&twice, Err(EditError::Refused { why }) if why.contains("^bo")),
            "a block id the note has is refused: {twice:?}"
        );
    }

    #[test]
    fn completing_a_recurring_task_writes_its_next_occurrence_above_it() {
        let water = "- [ ] Water the fern 🔁 every week ⏳ 2026-12-08 📅 2026-12-10 ^fern\n";
        let mut ws = workspace("edit-recur", &[("n.md", water)]);
        let fern = item(&ws, "n.md", "Water the fern");
        let done = apply(&mut ws, &change(&fern, Change::Toggle), today()).unwrap();
        assert_eq!(
            text(&ws, "n.md"),
            format!(
                "- [ ] Water the fern 🔁 every week ⏳ 2026-12-15 📅 2026-12-17\n- [x] Water the fern 🔁 every week ⏳ 2026-12-08 📅 2026-12-10 ✅ {} ^fern\n",
                today()
            )
        );
        assert_eq!((&done.item.id, done.item.status), (&fern.id, Some('x')));
        let next = done.created.unwrap();
        assert_eq!(
            (next.status, next.fields["due"].as_str()),
            (Some(' '), "2026-12-17")
        );
    }

    #[test]
    fn the_next_occurrence_is_made_today_only_when_the_tasks_plugin_is_set_to() {
        let water = "- [ ] Water the fern 🔁 every week ➕ 2026-12-01 📅 2026-12-10\n";
        let mut ws = workspace("edit-recur-made", &[("n.md", water)]);
        let tick = |ws: &mut Workspace| {
            let fern = item(ws, "n.md", "Water the fern");
            let done = apply(ws, &change(&fern, Change::Toggle), today()).unwrap();
            let next = text(ws, "n.md").lines().next().unwrap().to_string();
            undo(ws, &done.undo).unwrap();
            next
        };
        assert_eq!(
            tick(&mut ws),
            "- [ ] Water the fern 🔁 every week 📅 2026-12-17"
        );

        let tasks = ws.root().join(".obsidian/plugins/obsidian-tasks-plugin");
        fs::create_dir_all(&tasks).unwrap();
        fs::write(tasks.join("data.json"), r#"{ "setCreatedDate": true }"#).unwrap();
        ws.rescan().unwrap();
        assert_eq!(
            tick(&mut ws),
            format!(
                "- [ ] Water the fern 🔁 every week ➕ {} 📅 2026-12-17",
                today()
            )
        );
    }

    #[test]
    fn a_task_twice_a_day_is_done_at_each_time_until_its_last_day() {
        let fields = "[until:: 2026-12-10] 🔁 every day ⏳";
        let pills = format!("- [ ] Take the pills [time:: 09:00, 21:00] {fields} 2026-12-09\n");
        let mut ws = workspace("edit-twice", &[("n.md", pills.as_str())]);
        let tick = |ws: &mut Workspace| {
            let open = item(ws, "n.md", "Take the pills");
            apply(ws, &change(&open, Change::Toggle), today()).unwrap()
        };
        let at = |r: &EditResult| r.created.as_ref().and_then(|c| c.slot.clone());
        let done = |time: &str| {
            let today = today();
            format!("- [x] Take the pills [time:: {time}] {fields} 2026-12-09 ✅ {today}\n")
        };

        let morning = tick(&mut ws);
        assert_eq!(
            text(&ws, "n.md"),
            format!(
                "- [ ] Take the pills [time:: 09:00, 21:00] [until:: 2026-12-10] [next:: 21:00] 🔁 every day ⏳ 2026-12-09\n{}",
                done("09:00")
            )
        );
        let evening = tick(&mut ws);
        assert_eq!(
            text(&ws, "n.md"),
            format!(
                "- [ ] Take the pills [time:: 09:00, 21:00] {fields} 2026-12-10\n{}{}",
                done("21:00"),
                done("09:00")
            )
        );
        let slots = model::Slot::list("21:00, 09:00").unwrap();
        assert_eq!(
            (at(&morning), at(&evening)),
            (Some(slots[0].clone()), Some(slots[1].clone()))
        );

        tick(&mut ws);
        let before = text(&ws, "n.md");
        let last = tick(&mut ws);
        assert_eq!(last.created, None, "the 11th is past its last day");
        let note = ws.note(&rel("n.md")).unwrap();
        assert!(note.items.iter().all(|i| i.done == Some(true)));
        undo(&mut ws, &last.undo).unwrap();
        assert_eq!(text(&ws, "n.md"), before);
    }
}
