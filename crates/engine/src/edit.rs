//! Changes to a workspace's items. Each is checked against what the client saw, read back from
//! the new text before anything is written, written safely, and undoable.

use crate::fields::{self, Value};
use crate::mine;
use crate::model::{
    At, Change, CreateRequest, Day, EditError, EditRequest, EditResult, FieldProblem, FileBefore,
    Item, ItemId, ItemKind, Note, Place, RelPath, Rev, Status, Tick, Undo,
};
use crate::parse::{self, Layout};
use crate::recur::{Occurrence, Recurrence};
use crate::workspace::{Workspace, skipped};
use crate::write::{self, WriteError};
use regex::Regex;
use std::collections::{BTreeMap, HashMap};
use std::ops::Range;
use std::path::Path;
use std::sync::LazyLock;
use std::{fs, io};

/// `req` made on `today`: the day a tick writes as done and a next occurrence counts from.
pub fn apply(ws: &mut Workspace, req: &EditRequest, today: Day) -> Result<EditResult, EditError> {
    let src = Source::read(ws.root(), &req.path)?;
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
            kept: None,
        });
    }
    let planned = match req.changes.as_slice() {
        [Change::Delete] => delete(&src, i)?,
        [Change::Move { to }] => moved(ws.root(), &src, i, to)?,
        changes => {
            let old = src.file.clone();
            in_place(src, i, changes, today)?.planned(old, None)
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
    today: Day,
) -> Result<Changed, EditError> {
    if changes.is_empty() {
        return Err(refused("an edit makes at least one change"));
    }
    let mut created = None;
    for change in changes {
        let item = &src.note.items[at];
        let step = match change {
            Change::Toggle => restatus(&src, at, &Mark::Status(ticked(item)?), today)?,
            Change::SetStatus { state } => restatus(&src, at, &Mark::Status(*state), today)?,
            Change::SetField { name, value } => {
                let mark = Mark::Field(name.clone(), value.clone());
                restatus(&src, at, &mark, today)?
            }
            Change::SetText { text } => retext(&src, at, text)?,
            Change::Delete | Change::Move { .. } => {
                return Err(refused(
                    "a delete or a move is an edit of its own, not one of several changes",
                ));
            }
        };
        // A next occurrence goes in above the item, so one written before keeps its place.
        created = step.created.or(created);
        at = step.at;
        src = Source::parse(&src.path, Some(step.note.new));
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
            note_rev: note.after.rev.clone(),
            created: created.map(|c| note.after.items[c].clone()),
            notes: vec![note],
        }
    }
}

/// A new task, `- [ ] ` and its text, at its place: by default at the end of today's inbox note,
/// which is made when missing. The inbox is refused while lode can't follow its setting, since
/// writing to the default instead would go against what the person set.
pub fn create(
    ws: &mut Workspace,
    req: &CreateRequest,
    today: Day,
) -> Result<EditResult, EditError> {
    let place = match &req.place {
        Some(place) => place.clone(),
        None => Place {
            path: ws.settings().inbox_on(today).map_err(refused)?.path,
            at: At::End,
        },
    };
    markdown(&place.path)?;
    let line = format!("- [ ] {}", one_line(&req.text)?);
    let task = alone(&place.path, &line).filter(|t| t.kind == ItemKind::Task);
    let task = task.ok_or_else(|| refused("those words don't make a task"))?;
    typed(&task, &[])?;
    let dest = Source::read(ws.root(), &place.path)?;
    let slot = Slot::find(&dest, &place.at, None)?;
    let block = Prefix::default().moved(&line, &slot.prefix, dest.eol());
    let mut want = dest.seen.clone();
    want.insert(slot.index, Seen::of(&task, slot.depth));
    let note = Rewrite::new(&dest, vec![slot.splice(dest.text(), block)], &want)?;
    let planned = if req.changes.is_empty() {
        let item = note.after.items[slot.index].clone();
        Planned {
            note_rev: note.after.rev.clone(),
            created: Some(item.clone()),
            item,
            notes: vec![note],
        }
    } else {
        let made = Source::parse(&place.path, Some(note.new));
        let changed = in_place(made, slot.index, &req.changes, today)?;
        let at = changed.at;
        changed.planned(dest.file, Some(at))
    };
    planned.commit(ws)
}

/// Puts back each file a change wrote, in order, when every one is still as the change left it;
/// else `Changed`, and nothing is written. A file the change made is removed, one it removed is
/// made again, and a note it renamed is renamed back.
pub fn undo(ws: &mut Workspace, undo: &Undo) -> Result<(), EditError> {
    let mut now = Vec::with_capacity(undo.files.len());
    for file in &undo.files {
        let changed = || EditError::Changed {
            what: file.path.to_string(),
            kept: None,
        };
        let held = match fs::read(file.path.to_fs(ws.root())) {
            Ok(bytes) => Some(bytes),
            Err(e) if e.kind() == io::ErrorKind::NotFound => None,
            Err(e) => {
                return Err(EditError::Io {
                    why: format!("{}: {e}", file.path),
                });
            }
        };
        if held.as_deref().map(Rev::of) != file.after {
            return Err(changed());
        }
        now.push(held);
    }
    if let Some((from, to, text)) = renamed(undo) {
        let back = write::rename(ws.root(), to, from, text.as_bytes());
        // Tell history the move only when the rename succeeded; the error is returned right after.
        let known = match &back {
            Ok(()) => crate::history::Known::Renamed {
                from: to.clone(),
                to: from.clone(),
            },
            Err(_) => crate::history::Known::None,
        };
        ws.reload_known([from.clone(), to.clone()], known);
        return back.map_err(|e| unmoved(ws.root(), to, from, e));
    }
    let mut done = Vec::new();
    let mut restored = Vec::new();
    let mut undone = Ok(());
    for (file, held) in undo.files.iter().zip(now) {
        let (root, path) = (ws.root(), &file.path);
        let recreated = held.is_none() && file.before.is_some();
        let put = match (held, &file.before) {
            (Some(held), Some(before)) => write::replace(root, path, &held, before.as_bytes()),
            (Some(held), None) => write::remove(root, path, &held),
            (None, Some(before)) => write::create(root, path, before.as_bytes()),
            // No change lode makes says this, but an `Undo` is JSON a program hands back: a file
            // that wasn't there before and isn't now is already as it was.
            (None, None) => Ok(()),
        };
        if let Err(e) = put {
            undone = Err(halfway(unwritten(root, path, e), &done));
            break;
        }
        if recreated && let Some(key) = &file.note {
            restored.push((path.clone(), key.clone()));
        }
        done.push(path.clone());
    }
    let known = if restored.is_empty() {
        crate::history::Known::None
    } else {
        crate::history::Known::Restored(restored)
    };
    ws.reload_known(done, known);
    undone
}

/// The rename `undo` undoes, as `Workspace::rename_note` writes it: the path the note was at, the
/// one it was taken to, and its text, which one file lost and the other got.
fn renamed(undo: &Undo) -> Option<(&RelPath, &RelPath, &str)> {
    let [gone, made] = &undo.files[..] else {
        return None;
    };
    let text = gone.before.as_deref()?;
    let same = gone.after.is_none()
        && made.before.is_none()
        && made.after == Some(Rev::of(text.as_bytes()));
    same.then_some((&gone.path, &made.path, text))
}

/// A change ready to write: each note's new text, read back as meant, and what the result says.
struct Planned {
    /// In the order to write them: a move's destination before its source.
    notes: Vec<Rewrite>,
    item: Item,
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
            let file = put(ws, note.path, note.old, &note.new).map_err(|e| halfway(e, &done))?;
            done.push(file.path.clone());
            files.push(file);
        }
        files.reverse();
        Ok(EditResult {
            item: self.item,
            note_rev: self.note_rev,
            created: self.created,
            undo: Undo { files },
        })
    }
}

/// Writes `new` to the note at `path` in place of `old`, or makes the note when `old` is `None`,
/// and reads it into the workspace, which logs it: what undoes it.
pub(crate) fn put(
    ws: &mut Workspace,
    path: RelPath,
    old: Option<String>,
    new: &str,
) -> Result<FileBefore, EditError> {
    let written = match &old {
        Some(old) => write::replace(ws.root(), &path, old.as_bytes(), new.as_bytes()),
        None => write::create(ws.root(), &path, new.as_bytes()),
    };
    written.map_err(|e| unwritten(ws.root(), &path, e))?;
    ws.reload(&path);
    Ok(FileBefore {
        after: Some(Rev::of(new.as_bytes())),
        path,
        before: old,
        note: None,
    })
}

/// A write that failed after others were made says which were.
pub(crate) fn halfway(e: EditError, done: &[RelPath]) -> EditError {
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
    fn read(root: &Path, path: &RelPath) -> Result<Source, EditError> {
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
        Ok(Source::parse(path, file))
    }

    fn parse(path: &RelPath, file: Option<String>) -> Source {
        let (note, layout) = parse::read(path, file.as_deref().unwrap_or_default());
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
pub(crate) fn eol_of(text: &str) -> &'static str {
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
    fields: BTreeMap<String, String>,
    problems: Vec<FieldProblem>,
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
            fields: item.fields.clone(),
            problems: item.problems.clone(),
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
            fields,
            problems,
            tags,
            block_id,
        } = self;
        let Seen {
            depth: want_depth,
            kind: want_kind,
            text: want_text,
            level: want_level,
            status: want_status,
            fields: want_fields,
            problems: want_problems,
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
        if status != want_status {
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
        // Words joined by spaces, or "none".
        let listed = |words: Vec<String>| {
            if words.is_empty() {
                "none".to_string()
            } else {
                words.join(" ")
            }
        };
        if problems != want_problems {
            let words = |p: &[FieldProblem]| listed(p.iter().map(|p| p.word.clone()).collect());
            said.push(format!(
                "its field words lode can't trust would be {}, not {}",
                words(problems),
                words(want_problems)
            ));
        }
        if tags != want_tags {
            let tagged = |t: &[String]| listed(t.iter().map(|t| format!("#{t}")).collect());
            said.push(format!(
                "its tags would be {}, not {}",
                tagged(tags),
                tagged(want_tags)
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
    ) -> Result<Rewrite, EditError> {
        let new = spliced(src.text(), splices);
        let after = parse::note(&src.path, &new);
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
fn alone(path: &RelPath, line: &str) -> Option<Item> {
    parse::note(path, line).items.into_iter().next()
}

/// Refuses typed words that leave `item` with a problem it `had` not: written, the word would be
/// one lode can't trust, which nobody meant.
fn typed(item: &Item, had: &[FieldProblem]) -> Result<(), EditError> {
    let mut had = had.to_vec();
    for problem in &item.problems {
        match had.iter().position(|p| p == problem) {
            Some(n) => {
                had.remove(n);
            }
            None => {
                let FieldProblem { word, why, .. } = problem;
                return Err(refused(format!(
                    "{why}; to keep {word} as text, write it inside inline code: `{word}`"
                )));
            }
        }
    }
    Ok(())
}

/// Whether a change to field `name` fixes `item`: one of its problems names that field.
pub(crate) fn fixes(item: &Item, name: &str) -> bool {
    item.problems.iter().any(|p| p.field == name)
}

/// Refuses a change to the status or fields of `item` while it has a problem, unless `setting`
/// is a field that `fixes` it.
fn untrusted(item: &Item, setting: Option<&str>) -> Result<(), Refusal> {
    let problems = &item.problems;
    if problems.is_empty() || setting.is_some_and(|name| fixes(item, name)) {
        return Ok(());
    }
    let mut names: Vec<&str> = Vec::new();
    let mut fixes = Vec::new();
    for p in problems {
        // Every problem of one field has the same fixes.
        if !names.contains(&p.field.as_str()) {
            names.push(&p.field);
            fixes.extend(p.fixes.iter().cloned());
        }
    }
    let words: Vec<&str> = problems.iter().map(|p| p.word.as_str()).collect();
    let whys: Vec<&str> = problems.iter().map(|p| p.why.as_str()).collect();
    let why = format!(
        "fix {} first, by setting or removing {}: {}",
        joined(&words),
        joined(&names),
        whys.join("; ")
    );
    Err(Refusal { why, fixes })
}

/// Why lode won't make a change to an item, and the changes that get past it: an
/// `EditError::Refused`, before it is one.
struct Refusal {
    why: String,
    fixes: Vec<Change>,
}

impl From<Refusal> for EditError {
    fn from(Refusal { why, fixes }: Refusal) -> EditError {
        EditError::Refused { why, fixes }
    }
}

/// `a`, `a and b`, `a, b and c`.
fn joined(words: &[&str]) -> String {
    match words {
        [] => String::new(),
        [one] => one.to_string(),
        [rest @ .., last] => format!("{} and {last}", rest.join(", ")),
    }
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

/// A change writes notes only, where the scan reads them.
pub(crate) fn markdown(path: &RelPath) -> Result<(), EditError> {
    if path.extension() != Some("md") {
        return Err(refused(format!(
            "{path} isn't a note: a note's name ends in .md"
        )));
    }
    match path.as_str().split('/').find(|name| skipped(name)) {
        Some(name) => Err(refused(format!(
            "{path} isn't in this mine: lode reads nothing in {name}"
        ))),
        None => Ok(()),
    }
}

/// A change that keeps an item's lines where they are: to its checkbox, or to one field.
enum Mark {
    Status(Status),
    Field(String, Option<String>),
}

/// Fields to write (`Some`) or take out (`None`), in order.
type Fields = Vec<(&'static str, Option<Value>)>;

/// What a mark does to an item: the status it moves to, then the fields it changes, and the next
/// occurrence of a recurring task it completes.
struct Plan {
    status: Option<Status>,
    fields: Fields,
    next: Option<Fields>,
}

/// Field `name` with `value`, as it writes it, refused when lode can't write it there.
fn written(name: &'static str, value: &str) -> Result<(&'static str, Option<Value>), EditError> {
    Ok((name, Some(fields::write(name, value).map_err(refused)?)))
}

fn plan(item: &Item, mark: &Mark, today: Day) -> Result<Plan, EditError> {
    let setting = match mark {
        Mark::Field(name, _) => Some(name.as_str()),
        Mark::Status(_) => None,
    };
    untrusted(item, setting)?;
    let to = match mark {
        Mark::Field(name, value) => {
            item.state
                .ok_or_else(|| refused("only a task has fields"))?;
            let (name, _) = fields::field(name).ok_or_else(|| refused(fields::unknown(name)))?;
            let field = match value {
                Some(value) => written(name, value)?,
                None => (name, None),
            };
            return Ok(Plan {
                status: None,
                fields: vec![field],
                next: None,
            });
        }
        Mark::Status(to) => *to,
    };
    let from = item.state.ok_or_else(|| refused("not a task"))?;
    // The day it became done, or cancelled, written as it becomes so, kept while it stays so,
    // and taken out when it is anything else.
    let mut fields = Vec::new();
    for (status, field) in [
        (Status::Done, fields::DONE),
        (Status::Cancelled, fields::CANCELLED),
    ] {
        if to != status {
            fields.push((field, None));
        } else if from != status {
            fields.push(written(field, &today.to_string())?);
        }
    }
    // Only becoming done writes the next occurrence: not a cancel.
    let completes = to == Status::Done && from != Status::Done;
    let mut next = None;
    if completes && let Some(rule) = item.fields.get(fields::EVERY) {
        let (done, upcoming) = recurs(item, rule, today)?;
        fields.extend(done);
        next = upcoming;
    }
    Ok(Plan {
        status: Some(to),
        fields,
        next,
    })
}

/// What completing recurring `item` on `today` writes besides its status and done date: the
/// fields its line changes, and its next occurrence, none after its last. With several times a
/// day, the done line keeps the time it was done at, and the next occurrence is the next time,
/// which `next:` names unless it is the first. The next occurrence's dates move as its rule
/// says, and it has none of the days it was made, done or cancelled.
fn recurs(item: &Item, rule: &str, today: Day) -> Result<(Fields, Option<Fields>), EditError> {
    // `Kind::read` holds only a rule lode follows and an until that is a day, so on a task lode
    // read neither of these two refusals is reached.
    let rule = Recurrence::parse(rule)
        .map_err(|why| refused(format!("lode can't follow the repeat rule {rule:?}: {why}")))?;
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
        line.push(written(fields::TIME, &times[now.slot].to_string())?);
        line.push((fields::NEXT, None));
    }
    let Some(next) = next else {
        return Ok((line, None));
    };
    let mut upcoming = Vec::new();
    for (name, day) in &next.dates {
        upcoming.push(written(name, &day.format("%Y-%m-%d").to_string())?);
    }
    if several {
        upcoming.push(match next.slot {
            0 => (fields::NEXT, None),
            n => written(fields::NEXT, &times[n].to_string())?,
        });
    }
    upcoming.extend([fields::CREATED, fields::DONE, fields::CANCELLED].map(|name| (name, None)));
    Ok((line, Some(upcoming)))
}

/// A mark on item `i`: its checkbox and fields rewritten in place, every other byte kept, and a
/// recurring task's next occurrence written on a new line above it.
fn restatus(src: &Source, i: usize, mark: &Mark, today: Day) -> Result<Step, EditError> {
    let item = &src.note.items[i];
    let layout = &src.layout[i];
    let plan = plan(item, mark, today)?;
    let mut changes = field_splices(layout, &plan.fields);
    if let (Some(to), Some(was)) = (plan.status, item.status) {
        // A task's words start with its checkbox: `[`, then the status symbol.
        changes.push((1..1 + was.len_utf8(), to.symbol().to_string()));
    }
    let mut splices = Vec::with_capacity(changes.len());
    for (at, with) in changes {
        // The checkbox and the fields are among the task's words, so this refuses none.
        let at = (layout.in_note(&at)).ok_or_else(|| refused("lode lost its place in the task"))?;
        splices.push((at, with));
    }
    let mut want = src.seen.clone();
    want[i] = marked(&src.seen[i], plan.status, &plan.fields);
    let mut at = i;
    if let Some(next) = &plan.next {
        let (line, seen) = occurrence(src, i, next)?;
        let start = line_start(src.text(), item.line);
        splices.push((start..start, line));
        want.insert(i, seen);
        at = i + 1;
    }
    Ok(Step {
        note: Rewrite::new(src, splices, &want)?,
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
fn marked(seen: &Seen, status: Option<Status>, fields: &Fields) -> Seen {
    let mut seen = seen.clone();
    if let Some(to) = status {
        seen.status = Some(to.symbol());
    }
    for (name, value) in fields {
        match value {
            Some(v) => seen.fields.insert(name.to_string(), v.held.clone()),
            None => seen.fields.remove(*name),
        };
        seen.problems.retain(|p| p.field != *name);
    }
    seen
}

/// The splices in a task's `Layout::written` that write `fields`: a field is written at the
/// first word with its name, read or not, else at the end of the first line, before a block id
/// there, and every other word with its name goes with a space beside it.
fn field_splices(layout: &Layout, fields: &Fields) -> Vec<(Range<usize>, String)> {
    let mut splices = Vec::new();
    for (name, value) in fields {
        let mut words = layout.fields.iter().filter(|f| f.name == *name);
        if let Some(v) = value {
            match words.next() {
                Some(f) => splices.push((f.at.clone(), v.word.clone())),
                None => {
                    let at = layout.line_end;
                    splices.push((at..at, format!(" {}", v.word)));
                }
            }
        }
        splices.extend(words.map(|f| (cut(&layout.written, f.at.clone()), String::new())));
    }
    splices
}

/// Item `i`'s next occurrence as a line: its words on one line, todo, with the occurrence's
/// fields, and without the block id, which only one line may have.
fn occurrence(src: &Source, i: usize, next: &Fields) -> Result<(String, Seen), EditError> {
    let item = &src.note.items[i];
    let layout = &src.layout[i];
    let lead = &src.text()[line_start(src.text(), item.line)..layout.words.start];
    if lead.contains('\n') {
        return Err(refused("the task's checkbox isn't on its first line"));
    }
    let mut splices = field_splices(layout, next);
    splices.push((0..layout.after_checkbox, String::new()));
    splices.extend(layout.block_id.clone().map(|id| (id, String::new())));
    let words = spliced(&layout.written, splices);
    let todo = Status::Todo;
    let line = format!("{lead}[{}] {}{}", todo.symbol(), words.trim(), src.eol());
    let mut seen = marked(&src.seen[i], Some(todo), next);
    seen.block_id = None;
    Ok((line, seen))
}

/// Item `i` with `text` for its words, written on one line after its checkbox, with its field
/// words, read or not, in the order written, and its block id after them.
fn retext(src: &Source, i: usize, text: &str) -> Result<Step, EditError> {
    let item = &src.note.items[i];
    let layout = &src.layout[i];
    let text = one_line(text)?;
    let checkbox = layout.written[..layout.after_checkbox].trim_end();
    let kept = layout.fields.iter().map(|f| &layout.written[f.at.clone()]);
    let id = (layout.block_id.as_ref()).map(|id| layout.written[id.clone()].trim());
    let words: Vec<&str> = [checkbox, text]
        .into_iter()
        .filter(|w| !w.is_empty())
        .chain(kept)
        .chain(id)
        .collect();
    let words = words.join(" ");
    let marker = if item.kind == ItemKind::Heading {
        "#"
    } else {
        "-"
    };
    let read = alone(&src.path, &format!("{marker} {words}"));
    let read = read.filter(|r| r.kind == item.kind && r.status == item.status);
    let read =
        read.ok_or_else(|| refused(format!("{text:?} would make it another kind of item")))?;
    let mut fixes = Vec::new();
    for (name, value) in &read.fields {
        if item.fields.get(name) != Some(value) {
            // `set-field` is the way past only when the item's own problems let it through.
            untrusted(item, Some(name))?;
            fixes.push(Change::SetField {
                name: name.clone(),
                value: Some(value.clone()),
            });
        }
    }
    if !fixes.is_empty() {
        let why = format!("{text:?} holds a field: set it with set-field");
        return Err(EditError::Refused { why, fixes });
    }
    if read.block_id != item.block_id {
        return Err(refused(format!(
            "{text:?} ends in a block id, and lode adds or changes none: write it in the note itself"
        )));
    }
    typed(&read, &item.problems)?;
    let mut want = src.seen.clone();
    want[i].text = read.text;
    want[i].tags = read.tags;
    Ok(Step {
        note: Rewrite::new(src, vec![(layout.words.clone(), words)], &want)?,
        at: i,
        created: None,
    })
}

/// Item `i` and everything nested under it, taken out.
fn delete(src: &Source, i: usize) -> Result<Planned, EditError> {
    let item = &src.note.items[i];
    in_a_list(item)?;
    let mut want = src.seen.clone();
    want.drain(src.subtree(i));
    let out = (src.taken(i, None), String::new());
    let note = Rewrite::new(src, vec![out], &want)?;
    Ok(Planned {
        item: item.clone(),
        note_rev: note.after.rev.clone(),
        created: None,
        notes: vec![note],
    })
}

/// Item `i` and everything nested under it, taken to `to` and indented for where they land.
fn moved(root: &Path, src: &Source, i: usize, to: &Place) -> Result<Planned, EditError> {
    in_a_list(&src.note.items[i])?;
    let same = to.path == src.path;
    let read;
    let dest = if same {
        src
    } else {
        markdown(&to.path)?;
        read = Source::read(root, &to.path)?;
        &read
    };
    let sub = src.subtree(i);
    let slot = Slot::find(dest, &to.at, same.then(|| sub.clone()))?;
    if same && src.holds(i, &slot) {
        return Ok(Planned {
            item: src.note.items[i].clone(),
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
        let note = Rewrite::new(src, vec![(taken, String::new()), put], &want)?;
        return Ok(Planned {
            item: note.after.items[at].clone(),
            note_rev: note.after.rev.clone(),
            created: None,
            notes: vec![note],
        });
    }
    let mut there = dest.seen.clone();
    there.splice(slot.index..slot.index, entries);
    let mut here = src.seen.clone();
    here.drain(sub);
    let there = Rewrite::new(dest, vec![put], &there)?;
    let here = Rewrite::new(src, vec![(taken, String::new())], &here)?;
    Ok(Planned {
        item: there.after.items[slot.index].clone(),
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

/// The status a tick gives `item`, or why lode won't tick it.
fn ticked(item: &Item) -> Result<Status, Refusal> {
    let no = |why| Refusal {
        why,
        fixes: Vec::new(),
    };
    let symbol = item.status.ok_or_else(|| no("not a task".into()))?;
    let from = Status::of(symbol).ok_or_else(|| {
        no(format!(
            "lode can't know what [{symbol}] means, so it doesn't tick the task: it ticks only \
             [ ] todo, [/] doing, [x] done and [-] cancelled"
        ))
    })?;
    untrusted(item, None)?;
    Ok(if from.done() {
        Status::Todo
    } else {
        Status::Done
    })
}

/// `ticked` as `Item::tick` says it; `None` for an item that isn't a task.
pub(crate) fn tick(item: &Item) -> Option<Tick> {
    item.status?;
    Some(ticked(item).map_or_else(|refusal| Tick::Refused(refusal.why), Tick::To))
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

/// Why a write of lode's to `path` wasn't made.
pub(crate) fn unwritten(root: &Path, path: &RelPath, e: WriteError) -> EditError {
    match e {
        WriteError::Changed => EditError::Changed {
            what: path.to_string(),
            kept: None,
        },
        WriteError::Kept(at) => EditError::Changed {
            what: path.to_string(),
            kept: Some(at.strip_prefix(root).unwrap_or(&at).display().to_string()),
        },
        WriteError::Link => refused(format!("{path} is a symlink or inside one")),
        WriteError::LeftOut(folder) => refused(format!(
            "{path} isn't in this mine: {}",
            mine::left_out_why(&[folder.strip_prefix(root).unwrap_or(&folder).display()])
        )),
        WriteError::Io(e) => EditError::Io {
            why: format!("{path}: {e}"),
        },
    }
}

/// Why the note at `from` wasn't taken to `to`.
pub(crate) fn unmoved(root: &Path, from: &RelPath, to: &RelPath, e: WriteError) -> EditError {
    match e {
        WriteError::Kept(_) => unwritten(root, from, e),
        WriteError::Io(e) => EditError::Io {
            why: format!("{from} to {to}: {e}"),
        },
        WriteError::Changed | WriteError::Link | WriteError::LeftOut(_) => unwritten(root, to, e),
    }
}

fn refused(why: impl Into<String>) -> EditError {
    EditError::refused(why)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::write::tests::{rel, workspace};

    fn today() -> Day {
        Day::parse("2026-12-10").unwrap()
    }

    /// `lines` after `mark` on their first item, made on 2026-12-09 and read back.
    fn edited(lines: &str, mark: Mark) -> Result<String, EditError> {
        let src = Source::parse(&rel("n.md"), Some(lines.into()));
        let day = Day::parse("2026-12-09").unwrap();
        Ok(restatus(&src, 0, &mark, day)?.note.new)
    }

    fn set(name: &str, value: Option<&str>) -> Mark {
        Mark::Field(name.into(), value.map(Into::into))
    }

    /// A client goes by `kept`, not by the words, to say another program's text was set aside.
    #[test]
    fn a_write_that_set_another_programs_text_aside_says_where() {
        let root = Path::new("/mine");
        for (error, kept) in [
            (WriteError::Changed, None),
            (
                WriteError::Kept(root.join("a/.n.md.tmp")),
                Some("a/.n.md.tmp"),
            ),
        ] {
            let said = serde_json::to_value(unwritten(root, &rel("a/n.md"), error)).unwrap();
            assert_eq!(said["what"], "a/n.md");
            assert_eq!(said.get("kept").and_then(|at| at.as_str()), kept);
        }
    }

    #[test]
    fn a_tick_writes_the_done_date_and_an_untick_takes_it_out() {
        let ticked = edited(
            "- [ ] Pay rent due:2026-12-10\n",
            Mark::Status(Status::Done),
        );
        assert_eq!(
            ticked.unwrap(),
            "- [x] Pay rent due:2026-12-10 done:2026-12-09\n"
        );
        let unticked = edited(
            "- [x] Pay rent done:2026-12-01 due:2026-12-10\n",
            Mark::Status(Status::Todo),
        );
        assert_eq!(unticked.unwrap(), "- [ ] Pay rent due:2026-12-10\n");
    }

    #[test]
    fn a_cancel_writes_the_cancelled_date_and_reopening_takes_it_out() {
        let cancel = || Mark::Status(Status::Cancelled);
        let open = edited("- [ ] Pay rent\n", cancel());
        assert_eq!(open.unwrap(), "- [-] Pay rent cancelled:2026-12-09\n");

        let was_done = edited("- [x] Pay rent done:2026-12-01\n", cancel());
        assert_eq!(was_done.unwrap(), "- [-] Pay rent cancelled:2026-12-09\n");

        let reopened = edited(
            "- [-] Pay rent cancelled:2026-12-01\n",
            Mark::Status(Status::Todo),
        );
        assert_eq!(reopened.unwrap(), "- [ ] Pay rent\n");
    }

    #[test]
    fn the_block_id_the_line_endings_and_the_other_lines_are_kept() {
        let lines = "> - [ ] Pay rent ^rent  \r\n>   - [ ] by card\r\n";
        let ticked = edited(lines, Mark::Status(Status::Done));
        assert_eq!(
            ticked.unwrap(),
            "> - [x] Pay rent done:2026-12-09 ^rent  \r\n>   - [ ] by card\r\n"
        );
    }

    #[test]
    fn a_field_is_added_replaced_where_it_is_and_taken_out() {
        let line = "- [ ] Call Ana #home ^call\n";
        let due = edited(line, set("due", Some("2026-12-10"))).unwrap();
        assert_eq!(due, "- [ ] Call Ana #home due:2026-12-10 ^call\n");
        let moved = edited(
            "- [ ] Call due:2026-12-10 Ana #home\n",
            set("due", Some("2026-12-11")),
        );
        assert_eq!(moved.unwrap(), "- [ ] Call due:2026-12-11 Ana #home\n");
        assert_eq!(edited(&due, set("due", None)).unwrap(), line);

        let high = edited(line, set("priority", Some("high"))).unwrap();
        assert_eq!(high, "- [ ] Call Ana #home priority:high ^call\n");
        assert_eq!(
            edited(&high, set("priority", Some("low"))).unwrap(),
            "- [ ] Call Ana #home priority:low ^call\n"
        );

        let rule = set("every", Some("every week on Tuesday,  Friday"));
        assert_eq!(
            edited(line, rule).unwrap(),
            "- [ ] Call Ana #home every:week-on-tuesday,friday ^call\n",
            "a rule as lode repeat takes it, written as one word"
        );
        assert_eq!(
            edited(line, set("time", Some("9:00, 21:00"))).unwrap(),
            "- [ ] Call Ana #home time:09:00,21:00 ^call\n"
        );
    }

    #[test]
    fn what_lode_cant_do_right_is_refused() {
        let a = "- [ ] a\n";
        for (name, value) in [
            ("time", "9am"),
            ("every", "every day until 2027-01-01"),
            ("every", "every fortnight"),
            ("due", "soon"),
            ("due", "2026-02-30"),
            ("scheduled", "2026-1-5"),
            ("until", "2026-13-01"),
            ("priority", "urgent"),
        ] {
            let refused = edited(a, set(name, Some(value)));
            assert!(
                matches!(refused, Err(EditError::Refused { .. })),
                "{name} {value}: {refused:?}"
            );
        }
        let owner = edited(a, set("owner", Some("Ana")));
        assert!(
            matches!(&owner, Err(EditError::Refused { why, .. }) if why.contains("a task's fields are")),
            "{owner:?}"
        );
        let item = edited("- Call Ana\n", set("due", Some("2026-12-10")));
        assert!(
            matches!(&item, Err(EditError::Refused { why, .. }) if why.contains("only a task")),
            "{item:?}"
        );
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
            field("every", Some("every week")),
            field("due", Some("2026-12-24")),
            Change::SetText {
                text: "Call Ana back".into(),
            },
        ];
        let done = apply(&mut ws, &changes(&call, when), today()).unwrap();
        let written =
            "- [ ] Call Ana back time:09:00 every:week due:2026-12-24 ^call\r\n- [ ] Other\r\n";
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

        let wrapped = "- [ ] Call [Ana\n  at home](https://example.com)\n";
        fs::write(ws.root().join("k.md"), wrapped).unwrap();
        ws.reload(&rel("k.md"));
        let at_home = item(&ws, "k.md", "Call [Ana at home](https://example.com)");
        let due = field("due", Some("2026-12-24"));
        let unread = apply(&mut ws, &change(&at_home, due), today());
        let Err(EditError::ReadBack { why }) = unread else {
            panic!("{unread:?}")
        };
        assert_eq!(
            why,
            "k.md: the task \"Call [Ana at home](https://example.com)\" would read differently: \
             its words would be \"Call [Ana due:2026-12-24 at home](https://example.com)\"; it \
             would lose the field due",
            "a read-back refusal says in words what would go wrong: here, a field written inside a \
             link that goes on to the next line"
        );
        assert_eq!(text(&ws, "k.md"), wrapped, "nothing written");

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
            format!("{before}- [ ] Book the dentist scheduled:2026-12-14\r\n")
        );
        assert_eq!(made.created.as_ref(), Some(&made.item));
        undo(&mut ws, &made.undo).unwrap();
        assert_eq!(text(&ws, "n.md"), before);
    }

    #[test]
    fn a_tick_is_written_read_back_and_undone_and_a_stale_one_is_refused() {
        let before = "# Rent\n- [ ] Pay rent due:2026-12-10 ^rent\r\n- [ ] Other\n";
        let mut ws = workspace("edit-tick", &[("n.md", before)]);
        let rent = item(&ws, "n.md", "Pay rent");
        let tick = change(&rent, Change::Toggle);

        let done = apply(&mut ws, &tick, today()).unwrap();
        let written = format!(
            "# Rent\n- [x] Pay rent due:2026-12-10 done:{} ^rent\r\n- [ ] Other\n",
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
    fn a_tick_follows_the_four_statuses_and_refuses_a_box_with_another_symbol() {
        let before = "- [ ] a\n- [/] b\n- [x] c done:2026-12-01\n- [X] d done:2026-12-01\n- [-] e cancelled:2026-12-01\n- [?] f\n";
        let mut ws = workspace("edit-statuses", &[("n.md", before)]);
        for task in ["a", "b", "c", "d", "e"] {
            let it = item(&ws, "n.md", task);
            let done = apply(&mut ws, &change(&it, Change::Toggle), today()).unwrap();
            let to = done.item.state.map(Tick::To);
            assert_eq!(it.tick, to, "{task} says what a tick does before one");
        }
        let ticked = "- [x] a done:2026-12-10\n- [x] b done:2026-12-10\n- [ ] c\n- [ ] d\n- [ ] e\n- [?] f\n";
        assert_eq!(text(&ws, "n.md"), ticked);

        let odd = item(&ws, "n.md", "f");
        let refused = apply(&mut ws, &change(&odd, Change::Toggle), today());
        assert!(
            matches!(&refused, Err(EditError::Refused { why, .. }) if why.contains("[?]")
                && odd.tick == Some(Tick::Refused(why.clone()))),
            "refused, as the item says before a tick: {refused:?}"
        );
        assert_eq!(text(&ws, "n.md"), ticked, "nothing written");
        let retext = Change::SetText {
            text: "f again".into(),
        };
        apply(&mut ws, &change(&odd, retext), today()).unwrap();
        assert!(
            text(&ws, "n.md").ends_with("- [?] f again\n"),
            "other edits work"
        );
    }

    #[test]
    fn a_field_lode_cant_trust_stops_status_and_field_changes_until_it_is_fixed() {
        let fern = "- [ ] Water the fern every:fortnightly due:2026-12-12 due:2026-12-13 ^fern\n";
        let ana = "- [ ] Call Ana due:friday due:2026-12-14\n";
        let mut ws = workspace("edit-untrusted", &[("n.md", &format!("{fern}{ana}"))]);
        let water = item(&ws, "n.md", "Water the fern");
        let before = text(&ws, "n.md");
        let every = [field("every", None)];
        let due = [field("due", Some("2026-12-12")), field("due", None)];
        let of_each: Vec<_> = water.problems.iter().map(|p| &p.fixes[..]).collect();
        assert_eq!(of_each, [&every[..], &due[..]]);
        for problem in &water.problems {
            for fix in &problem.fixes {
                let fixed = apply(&mut ws, &change(&water, fix.clone()), today()).unwrap();
                let left = &fixed.item.problems;
                assert!(left.iter().all(|p| p.field != problem.field), "{fix:?}");
                undo(&mut ws, &fixed.undo).unwrap();
            }
        }
        let offered = [&every[..], &due[..]].concat();
        for refused in [
            Change::Toggle,
            Change::SetStatus {
                state: Status::Cancelled,
            },
            field("priority", Some("high")),
        ] {
            let refused = apply(&mut ws, &change(&water, refused), today());
            let fix = "fix every:fortnightly and due:2026-12-13 first, by setting or removing every \
                       and due: lode can't follow the repeat rule";
            assert!(
                matches!(&refused, Err(EditError::Refused { why, fixes }) if why.starts_with(fix)
                    && water.tick == Some(Tick::Refused(why.clone()))
                    && *fixes == offered),
                "{refused:?}"
            );
        }
        assert_eq!(text(&ws, "n.md"), before, "nothing written");

        let due = field("due", Some("2026-12-20"));
        let due = apply(&mut ws, &change(&water, due), today()).unwrap();
        assert_eq!(
            text(&ws, "n.md"),
            format!("- [ ] Water the fern every:fortnightly due:2026-12-20 ^fern\n{ana}"),
            "set at the first word with its name, and the other taken out"
        );
        let tick = apply(&mut ws, &change(&due.item, Change::Toggle), today());
        assert!(
            matches!(&tick, Err(EditError::Refused { why, .. }) if why.starts_with("fix every:")),
            "one field fixed at a time: {tick:?}"
        );
        let fixed = apply(&mut ws, &change(&due.item, field("every", None)), today()).unwrap();
        assert_eq!(
            (&fixed.item.id, fixed.item.problems.len()),
            (&water.id, 0),
            "fixed, with the id it had"
        );
        apply(&mut ws, &change(&fixed.item, Change::Toggle), today()).unwrap();

        let call = item(&ws, "n.md", "Call Ana");
        let back = Change::SetText {
            text: "Call Ana back".into(),
        };
        let back = apply(&mut ws, &change(&call, back), today()).unwrap();
        let done = format!(
            "- [x] Water the fern due:2026-12-20 done:{} ^fern\n",
            today()
        );
        assert_eq!(
            text(&ws, "n.md"),
            format!("{done}- [ ] Call Ana back due:friday due:2026-12-14\n"),
            "new words keep the field words"
        );
        let up = Place {
            path: rel("n.md"),
            at: At::Before { item: water.id },
        };
        let up = apply(
            &mut ws,
            &change(&back.item, Change::Move { to: up }),
            today(),
        )
        .unwrap();
        apply(&mut ws, &change(&up.item, field("due", None)), today()).unwrap();
        assert_eq!(
            text(&ws, "n.md"),
            format!("- [ ] Call Ana back\n{done}"),
            "a task lode can't trust moves, and taking out its due takes out every due"
        );
    }

    #[test]
    fn new_words_that_set_a_field_are_refused_with_the_change_that_sets_it_and_a_block_id_with_none()
     {
        let before = "- [ ] Book\n- [ ] Pack priority:urgent\n- [ ] Call due:friday\n";
        let mut ws = workspace("edit-retext-refused", &[("n.md", before)]);
        let [book, pack, call] = ["Book", "Pack", "Call"].map(|words| item(&ws, "n.md", words));
        let mut refusal = |item: &Item, typed: &str| {
            let text = Change::SetText { text: typed.into() };
            match apply(&mut ws, &change(item, text), today()) {
                Err(EditError::Refused { why, fixes }) => (why, fixes),
                other => panic!("{typed}: {other:?}"),
            }
        };
        let (_, fixes) = refusal(&book, "Book every:week due:2026-12-24");
        let (why, none) = refusal(&book, "Book ^book");
        assert!(none.is_empty(), "no change writes a block id: {none:?}");
        assert!(why.contains("block id") && !why.contains("set-"), "{why}");
        let (why, first) = refusal(&pack, "Pack due:2026-12-28");
        assert!(why.starts_with("fix priority:urgent first"), "{why}");
        assert_eq!(first, [field("priority", None)], "not a due lode refuses");
        let (_, due) = refusal(&call, "Call due:2026-12-28");
        for (item, fixes) in [(&book, fixes), (&pack, first), (&call, due)] {
            apply(&mut ws, &changes(item, fixes), today()).unwrap();
        }
        assert_eq!(
            text(&ws, "n.md"),
            "- [ ] Book due:2026-12-24 every:week\n- [ ] Pack\n- [ ] Call due:2026-12-28\n"
        );
    }

    #[test]
    fn a_task_moves_to_another_note_with_its_subtasks_and_undo_puts_both_back() {
        let trip = concat!(
            "# Before\n",
            "- [ ] Pack the kit due:2026-12-12\n",
            "\t- [ ] Rock hammer\n",
            "\t\t- [x] Spare chisel done:2026-12-05\n",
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
                "\t- [ ] Pack the kit due:2026-12-12\r\n",
                "\t\t- [ ] Rock hammer\r\n",
                "\t\t\t- [x] Spare chisel done:2026-12-05\r\n",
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
    }

    #[test]
    fn a_new_task_lands_in_the_inbox_note_made_for_it() {
        let lode = "format = 1\ninbox = \"Inbox {date}\"\n";
        let book = "- [ ] Book due:2026-12-24\n";
        let mut ws = workspace("edit-create", &[(".lode.toml", lode), ("a.md", book)]);
        let booked = item(&ws, "a.md", "Book");
        let typed = |text: &str| Change::SetText { text: text.into() };
        let as_text = |e: &Result<EditResult, EditError>| match e {
            Err(EditError::Refused { why, .. }) => why.contains("inside inline code"),
            _ => false,
        };
        for unread in [
            "Call Ana due:2026-02-30",
            "Call Ana every:fortnight",
            "Call Ana every:0-weeks",
            "Call Ana due:2026-12-24 due:2026-12-25",
        ] {
            let req = CreateRequest {
                place: None,
                text: unread.into(),
                changes: Vec::new(),
            };
            let refused = create(&mut ws, &req, today());
            assert!(as_text(&refused), "a field lode can't follow: {refused:?}");
            let refused = apply(&mut ws, &change(&booked, typed(unread)), today());
            assert!(
                as_text(&refused),
                "set-text checks as create does: {refused:?}"
            );
        }
        let twice = apply(
            &mut ws,
            &change(&booked, typed("Book due:2026-12-24")),
            today(),
        );
        assert!(
            as_text(&twice),
            "a field the task holds, typed again: {twice:?}"
        );
        assert_eq!(text(&ws, "a.md"), book, "nothing written");
        let req = CreateRequest {
            place: None,
            text: " Call Ana every:week due:2026-12-24 ".into(),
            changes: Vec::new(),
        };
        let made = create(&mut ws, &req, today()).unwrap();
        let inbox = format!("Inbox {}.md", today());
        assert_eq!(
            text(&ws, &inbox),
            "- [ ] Call Ana every:week due:2026-12-24\n"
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

        let req = CreateRequest {
            place: None,
            text: "Call Bo ^bo".into(),
            changes: Vec::new(),
        };
        create(&mut ws, &req, today()).unwrap();
        let req = CreateRequest {
            place: None,
            text: "Call Bo again ^bo".into(),
            changes: Vec::new(),
        };
        let twice = create(&mut ws, &req, today());
        assert!(
            matches!(&twice, Err(EditError::Refused { why, .. }) if why.contains("^bo")),
            "a block id the note has is refused: {twice:?}"
        );
    }

    #[test]
    fn completing_a_recurring_task_writes_its_next_occurrence_above_it() {
        let water = "- [ ] Water the fern every:week scheduled:2026-12-08 due:2026-12-10 ^fern\n";
        let mut ws = workspace("edit-recur", &[("n.md", water)]);
        let fern = item(&ws, "n.md", "Water the fern");
        let done = apply(&mut ws, &change(&fern, Change::Toggle), today()).unwrap();
        assert_eq!(
            text(&ws, "n.md"),
            format!(
                "- [ ] Water the fern every:week scheduled:2026-12-15 due:2026-12-17\n- [x] Water the fern every:week scheduled:2026-12-08 due:2026-12-10 done:{} ^fern\n",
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
    fn a_task_twice_a_day_is_done_at_each_time_until_its_last_day() {
        let fields = "until:2026-12-10 every:day scheduled:";
        let pills = format!("- [ ] Take the pills time:09:00,21:00 {fields}2026-12-09\n");
        let mut ws = workspace("edit-twice", &[("n.md", pills.as_str())]);
        let tick = |ws: &mut Workspace| {
            let open = item(ws, "n.md", "Take the pills");
            apply(ws, &change(&open, Change::Toggle), today()).unwrap()
        };
        let at = |r: &EditResult| r.created.as_ref().and_then(|c| c.slot.clone());
        let done = |time: &str| {
            let today = today();
            format!("- [x] Take the pills time:{time} {fields}2026-12-09 done:{today}\n")
        };

        let morning = tick(&mut ws);
        assert_eq!(
            text(&ws, "n.md"),
            format!(
                "- [ ] Take the pills time:09:00,21:00 {fields}2026-12-09 next:21:00\n{}",
                done("09:00")
            )
        );
        let evening = tick(&mut ws);
        assert_eq!(
            text(&ws, "n.md"),
            format!(
                "- [ ] Take the pills time:09:00,21:00 {fields}2026-12-10\n{}{}",
                done("21:00"),
                done("09:00")
            )
        );
        let slots = crate::model::Slot::list("21:00,09:00").unwrap();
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
