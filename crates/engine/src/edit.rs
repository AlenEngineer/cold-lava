//! One change to one item: checked, written safely, read back.

use crate::model::{
    Change, EditError, EditRequest, EditResult, Item, ItemId, ItemKind, Note, RelPath, Settings,
    Status, StatusKind,
};
use crate::workspace::Workspace;
use crate::write::{self, WriteError};
use crate::{fields, parse};
use regex::Regex;
use std::fmt::Debug;
use std::ops::Range;
use std::path::Path;
use std::sync::LazyLock;
use std::{fs, io};

pub fn apply(ws: &mut Workspace, req: &EditRequest) -> Result<EditResult, EditError> {
    let path = &req.path;
    let bytes = fs::read(path.to_fs(ws.root())).map_err(|e| match e.kind() {
        io::ErrorKind::NotFound => EditError::NotFound {
            what: path.to_string(),
        },
        _ => EditError::Io {
            why: format!("{path}: {e}"),
        },
    })?;
    let text =
        std::str::from_utf8(&bytes).map_err(|_| refused(format!("{path} isn't UTF-8 text")))?;
    let settings = ws.settings();
    let before = parse::note(path, text, settings);
    let what = || format!("item {} in {path}", req.item.0);
    let item = before.items.iter().find(|i| i.id == req.item);
    let item = item.ok_or_else(|| EditError::NotFound { what: what() })?;
    if item.rev != req.rev {
        return Err(EditError::Changed { what: what() });
    }
    let plan = plan(item, &req.change, settings, &today())?;
    let span = lines(text, item.line, item.end_line);
    let changed = changed_lines(&text[span.clone()], &plan)?;
    let new = [&text[..span.start], changed.as_str(), &text[span.end..]].concat();
    let after = parse::note(path, &new, settings);
    let item = read_back(&before, &after, &expected(item, &plan, settings))?;
    if new != text {
        write::replace(ws.root(), path, &bytes, new.as_bytes())
            .map_err(|e| unwritten(ws.root(), path, e))?;
        ws.reload(path);
    }
    Ok(EditResult {
        item,
        note_rev: after.rev,
        created: None,
        undo: Default::default(),
    })
}

/// What a change does to an item: the status it moves to, then the fields it writes (`Some`)
/// or takes out (`None`), in order.
struct Plan {
    status: Option<char>,
    fields: Vec<(String, Option<String>)>,
}

/// Fields that make a task recurring. Obsidian writes the next occurrence when one is done,
/// which lode doesn't do yet, so such a task is refused rather than half done. `repeat` is how
/// the Tasks plugin's Dataview format writes it.
const RECURRING: [&str; 2] = ["recurrence", "repeat"];

fn plan(item: &Item, change: &Change, settings: &Settings, today: &str) -> Result<Plan, EditError> {
    let symbol = match change {
        Change::SetField { name, value } => {
            let fields = vec![(name.clone(), value.clone())];
            return Ok(Plan {
                status: None,
                fields,
            });
        }
        Change::Toggle => known(settings, status_of(item)?)?.next,
        Change::SetStatus { symbol } => status_of(item).map(|_| *symbol)?,
        Change::SetText { .. } | Change::Cancel | Change::Delete | Change::Move { .. } => {
            return Err(refused("not built yet"));
        }
    };
    let to = known(settings, symbol)?;
    let from = item.status.and_then(|s| settings.status(s));
    let was_done = from.is_some_and(|s| s.done);
    if to.done && !was_done && RECURRING.iter().any(|k| item.fields.contains_key(*k)) {
        return Err(refused(
            "this task recurs, and Obsidian adds its next occurrence when one is done, which lode doesn't do yet",
        ));
    }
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
    Ok(Plan {
        status: Some(symbol),
        fields,
    })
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

static CHECKBOX: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^(?:[ \t]*>)*[ \t]*(?:[-*+]|\d{1,9}[.)])[ \t]+\[(.)\]").unwrap());

static BLOCK_ID: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"[ \t]\^[A-Za-z0-9-]+$").unwrap());

fn first_line(text: &str) -> &str {
    let line = text.split('\n').next().unwrap_or_default();
    line.strip_suffix('\r').unwrap_or(line)
}

/// Set where the item already writes the field, else added at the end of its first line,
/// before a block id that ends it. `None` takes it out.
fn with_field(text: &str, name: &str, value: Option<&str>) -> Result<String, EditError> {
    let form = Form::of(name);
    if let Some(v) = value {
        form.check(name, v)?;
    }
    let (range, with) = match (form.find(text, name).as_slice(), value) {
        ([], None) => return Ok(text.to_string()),
        ([], Some(v)) => {
            let line = first_line(text).trim_end_matches([' ', '\t']);
            let at = BLOCK_ID.find(line).map_or(line.len(), |m| m.start());
            (at..at, format!(" {}", form.written(name, v)))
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
            Form::Date(_) if !DATE.is_match(value) => format!("{name} is a date, YYYY-MM-DD"),
            Form::Priority if priority(value).is_none() => {
                "priority is highest, high, medium, low or lowest".into()
            }
            Form::Inline
                if name.is_empty() || name.contains(['[', ']', '(', ')', ':', '\n', '\r']) =>
            {
                format!(
                    "{name:?} can't name a field, which holds no brackets, colons or line breaks"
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
            Form::Inline => return inline(text, name),
        };
        let re = Regex::new(&pattern).expect("a field's emoji pattern");
        let emoji = re.captures_iter(text).map(|c| {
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

static DATE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^\d{4}-\d{2}-\d{2}$").unwrap());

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

/// The bytes of lines `from..to` (0-based, end exclusive), line endings included.
fn lines(text: &str, from: u32, to: u32) -> Range<usize> {
    let start_of = |n: u32| match n {
        0 => 0,
        n => text
            .match_indices('\n')
            .nth(n as usize - 1)
            .map_or(text.len(), |(i, _)| i + 1),
    };
    let start = start_of(from);
    start..start_of(to).max(start)
}

fn expected(item: &Item, plan: &Plan, settings: &Settings) -> Item {
    let mut want = item.clone();
    if let Some(to) = plan.status {
        want.status = Some(to);
        want.done = settings.status(to).map(|s| s.done);
    }
    for (name, value) in &plan.fields {
        match value {
            Some(v) => want.fields.insert(name.clone(), v.clone()),
            None => want.fields.remove(name),
        };
    }
    want
}

/// The new text is read before anything is written, so an edit that wouldn't read back as
/// meant leaves the file as it was.
fn read_back(before: &Note, after: &Note, want: &Item) -> Result<Item, EditError> {
    let wrong = |why: String| EditError::ReadBack {
        why: format!("{}: {why}", after.path),
    };
    let got = after.items.iter().find(|i| i.id == want.id);
    let got = got.ok_or_else(|| wrong("the item would lose its id".into()))?;
    if read(got) != read(want) {
        return Err(wrong(format!(
            "the item would read {:?}, not {:?}",
            read(got),
            read(want)
        )));
    }
    let others = |n: &Note| {
        let mut ids: Vec<ItemId> = n
            .items
            .iter()
            .filter(|i| i.id != want.id)
            .map(|i| i.id.clone())
            .collect();
        ids.sort();
        ids
    };
    if others(before) != others(after) {
        return Err(wrong("other items' ids would change".into()));
    }
    Ok(got.clone())
}

/// What an edit may change about an item, and what it must keep.
fn read(i: &Item) -> impl PartialEq + Debug + '_ {
    (
        i.kind,
        &i.text,
        i.status,
        i.done,
        &i.fields,
        &i.tags,
        &i.block_id,
    )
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

fn refused(why: impl Into<String>) -> EditError {
    EditError::Refused { why: why.into() }
}

/// The local date, as the person ticking the task sees it.
pub(crate) fn today() -> String {
    chrono::Local::now().format("%Y-%m-%d").to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Rev;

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

    /// `lines` after `change`, made on 2026-12-09.
    fn edited(lines: &str, item: &Item, change: Change) -> Result<String, EditError> {
        let plan = plan(item, &change, &Settings::default(), "2026-12-09")?;
        changed_lines(lines, &plan)
    }

    fn set(name: &str, value: Option<&str>) -> Change {
        Change::SetField {
            name: name.into(),
            value: value.map(Into::into),
        }
    }

    #[test]
    fn a_tick_writes_the_done_date_and_an_untick_takes_it_out() {
        let open = task(' ', &[("due", "2026-12-10")]);
        let ticked = edited("- [ ] Pay rent 📅 2026-12-10\n", &open, Change::Toggle);
        assert_eq!(
            ticked.unwrap(),
            "- [x] Pay rent 📅 2026-12-10 ✅ 2026-12-09\n"
        );

        let done = task('x', &[("due", "2026-12-10"), ("done", "2026-12-01")]);
        let unticked = edited(
            "- [x] Pay rent ✅ 2026-12-01 📅 2026-12-10\n",
            &done,
            Change::Toggle,
        );
        assert_eq!(unticked.unwrap(), "- [ ] Pay rent 📅 2026-12-10\n");
    }

    #[test]
    fn a_cancel_writes_the_cancelled_date_and_reopening_takes_it_out() {
        let cancel = Change::SetStatus { symbol: '-' };
        let open = edited("- [ ] Pay rent\n", &task(' ', &[]), cancel.clone());
        assert_eq!(open.unwrap(), "- [-] Pay rent ❌ 2026-12-09\n");

        let done = task('x', &[("done", "2026-12-01")]);
        let was_done = edited("- [x] Pay rent ✅ 2026-12-01\n", &done, cancel);
        assert_eq!(was_done.unwrap(), "- [-] Pay rent ❌ 2026-12-09\n");

        let cancelled = task('-', &[("cancelled", "2026-12-01")]);
        let reopened = edited("- [-] Pay rent ❌ 2026-12-01\n", &cancelled, Change::Toggle);
        assert_eq!(reopened.unwrap(), "- [ ] Pay rent\n");
    }

    #[test]
    fn the_block_id_the_line_endings_and_the_other_lines_are_kept() {
        let lines = "> - [ ] Pay rent ^rent  \r\n>   by card\r\n";
        let ticked = edited(lines, &task(' ', &[]), Change::Toggle);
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
            "- [ ] Call 📅 2026-12-10 Ana\n",
            &any,
            set("due", Some("2026-12-11")),
        );
        assert_eq!(moved.unwrap(), "- [ ] Call 📅 2026-12-11 Ana\n");
        let other_emoji = edited(
            "- [ ] Call 📆 2026-12-10\n",
            &any,
            set("due", Some("2026-12-11")),
        );
        assert_eq!(other_emoji.unwrap(), "- [ ] Call 📆 2026-12-11\n");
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
    }

    #[test]
    fn what_lode_cant_do_right_is_refused() {
        let recurring = task(' ', &[("recurrence", "every week")]);
        let water = edited("- [ ] Water 🔁 every week\n", &recurring, Change::Toggle);
        assert!(matches!(water, Err(EditError::Refused { .. })), "{water:?}");
        let unknown = edited("- [?] Odd\n", &task('?', &[]), Change::Toggle);
        assert!(
            matches!(unknown, Err(EditError::Refused { .. })),
            "{unknown:?}"
        );
        let soon = edited("- [ ] a\n", &task(' ', &[]), set("due", Some("soon")));
        assert!(matches!(soon, Err(EditError::Refused { .. })), "{soon:?}");
    }

    #[test]
    fn a_tick_is_written_and_read_back_and_a_stale_one_is_refused() {
        let root = crate::write::tests::folder("edit-tick");
        let text = "# Rent\n- [ ] Pay rent 📅 2026-12-10 ^rent\r\n- [ ] Other\n";
        fs::write(root.join("n.md"), text).unwrap();
        let mut ws = Workspace::open(&root).unwrap();
        let path = RelPath::new("n.md").unwrap();
        let note = ws.note(&path).unwrap();
        let item = note
            .items
            .iter()
            .find(|i| i.text == "Pay rent")
            .unwrap()
            .clone();
        let req = EditRequest {
            path,
            item: item.id.clone(),
            rev: item.rev,
            change: Change::Toggle,
        };

        let done = apply(&mut ws, &req).unwrap();
        let written = format!(
            "# Rent\n- [x] Pay rent 📅 2026-12-10 ✅ {} ^rent\r\n- [ ] Other\n",
            today()
        );
        assert_eq!(fs::read_to_string(root.join("n.md")).unwrap(), written);
        assert_eq!((done.item.id, done.item.status), (item.id, Some('x')));

        let stale = apply(&mut ws, &req);
        assert!(matches!(stale, Err(EditError::Changed { .. })), "{stale:?}");
        assert_eq!(fs::read_to_string(root.join("n.md")).unwrap(), written);
    }
}
