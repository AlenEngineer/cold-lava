//! `lode`: a workspace's notes and items as JSON, for scripts and extensions.

use anyhow::{Context, Result, bail, ensure};
use lode_engine::watch::Watcher;
use lode_engine::{
    At, Change, CreateRequest, EditError, EditRequest, EditResult, Item, ItemId, ItemKind, Note,
    Place, Query, RelPath, Slot, Undo, Workspace, edit, query, recur, render,
};
use serde_json::{Map, Value, json};
use std::io::{self, IsTerminal, Write};
use std::path::{Path, PathBuf};
use std::process::ExitCode;

const USAGE: &str = "\
lode: Markdown notes as data. Prints JSON; ROOT is the workspace folder, `.` when left out.

  lode notes [ROOT]               every note, without its items and links
  lode note [ROOT] PATH           one note and the links to it
  lode render [ROOT] PATH         one note as HTML for reading
  lode summary [ROOT]             counts, tags, folders, task statuses and today's inbox note
  lode search [ROOT] TEXT         lines of notes that hold TEXT, case and accents aside
  lode query [ROOT] [QUERY]       items matching a Query, as JSON
      --tasks  --open  --tag T  --path P  --text T  --limit N
      --due-before YYYY-MM-DD  --due-after YYYY-MM-DD
      --done-before YYYY-MM-DD  --done-after YYYY-MM-DD
      --text-output                one line per item, for people
  lode add [ROOT] TEXT            a new task at the end of today's inbox note
      --to PATH                    at the end of the note at PATH instead, made when missing
      --under ID                   last in that heading's section, or nested under that item
  lode create [ROOT] CREATE       a new task where a CreateRequest puts it
  lode edit [ROOT] EDIT           one change to one item (an EditRequest): toggle, set-status,
                                  set-field, set-text, cancel, delete or move
  lode toggle [ROOT] ITEM_ID      tick or untick a task as it is now
  lode cancel [ROOT] ITEM_ID      cancel a task as it is now
  lode delete [ROOT] ITEM_ID      take out an item and everything nested under it
  lode undo [ROOT] UNDO           put back the files an edit wrote (its result's `undo`)
  lode repeat RULE                the next days a task repeating by RULE (`every week on Monday`)
                                  is on, as ticking it would write them; a rule lode can't follow
                                  prints its refusal and exits with 2
      --times \"09:00, 21:00\"       at these times of day
      --from YYYY-MM-DD            the day the task is on now, today when left out
      -n N                         how many, 5 when left out
  lode watch [ROOT]               one JSON line per change, until stopped

The inbox is `.lode.toml`'s `inbox` (`inbox = \"Inbox.md\"`, or `\"Journal/{date}.md\"` for a
note a day), else Obsidian's daily note when that is set up, else Inbox.md.
Errors go to stderr with exit code 1. A refused edit prints its JSON and exits with 2.
LODE_TODAY=YYYY-MM-DD makes lode take that day as today.
";

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match run(&args) {
        Ok(code) => code,
        Err(e) if broken_pipe(&e) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("lode: {e:#}");
            ExitCode::FAILURE
        }
    }
}

fn run(args: &[String]) -> Result<ExitCode> {
    let Some((command, words)) = args.split_first() else {
        return usage();
    };
    if args.iter().any(|a| a == "--help" || a == "-h") {
        return usage();
    }
    match command.as_str() {
        "help" => usage(),
        "notes" => notes(&split(words, 0)?.0),
        "note" => {
            let (root, rest) = split(words, 1)?;
            note(&root, &RelPath::new(rest[0].as_str())?)
        }
        "render" => {
            let (root, rest) = split(words, 1)?;
            let path = RelPath::new(rest[0].as_str())?;
            let page = render::note(&open(&root)?, &path)
                .with_context(|| format!("no note {path} in the workspace"))?;
            print(&json!(page))
        }
        "summary" => print(&json!(open(&split(words, 0)?.0)?.summary())),
        "search" => {
            let (root, rest) = split(words, 1)?;
            print(&json!(open(&root)?.search(&rest[0])))
        }
        "query" => query_items(words),
        "edit" => {
            let (root, rest) = split(words, 1)?;
            let req: EditRequest =
                serde_json::from_str(&rest[0]).context("EDIT isn't an edit request")?;
            edited(edit::apply(&mut open(&root)?, &req))
        }
        "toggle" | "cancel" | "delete" => {
            let (root, rest) = split(words, 1)?;
            let change = match command.as_str() {
                "toggle" => Change::Toggle,
                "cancel" => Change::Cancel,
                _ => Change::Delete,
            };
            by_id(&root, ItemId(rest[0].clone()), change)
        }
        "add" => add(words),
        "create" => {
            let (root, rest) = split(words, 1)?;
            let req: CreateRequest =
                serde_json::from_str(&rest[0]).context("CREATE isn't a create request")?;
            edited(edit::create(&mut open(&root)?, &req))
        }
        "undo" => {
            let (root, rest) = split(words, 1)?;
            let undo: Undo = serde_json::from_str(&rest[0])
                .context("UNDO isn't an undo, the `undo` of an edit's result")?;
            match edit::undo(&mut open(&root)?, &undo) {
                Ok(()) => {
                    let paths: Vec<&RelPath> = undo.files.iter().map(|f| &f.path).collect();
                    print(&json!({ "undone": paths }))
                }
                Err(refused) => print(&json!(refused)).map(|_| ExitCode::from(2)),
            }
        }
        "watch" => watch(&split(words, 0)?.0),
        "repeat" => repeat(words),
        other => bail!("no command {other:?}; see `lode help`"),
    }
}

fn usage() -> Result<ExitCode> {
    write!(io::stdout().lock(), "{USAGE}")?;
    Ok(ExitCode::SUCCESS)
}

/// The workspace root and the command's own words: the root is the first word when there is
/// one more word than the command takes, else `.`.
fn split(words: &[String], takes: usize) -> Result<(PathBuf, &[String])> {
    if let Some(flag) = words.iter().find(|w| w.starts_with("--")) {
        bail!("unknown flag {flag}; see `lode help`");
    }
    let (root, rest) = match words.split_first() {
        Some((root, rest)) if words.len() == takes + 1 => (root.as_str(), rest),
        _ if words.len() == takes => (".", words),
        _ => bail!("wrong number of arguments; see `lode help`"),
    };
    let root = std::fs::canonicalize(root).with_context(|| format!("no workspace at {root}"))?;
    Ok((root, rest))
}

fn open(root: &Path) -> Result<Workspace> {
    Workspace::open(root).with_context(|| format!("can't read the workspace {}", root.display()))
}

fn notes(root: &Path) -> Result<ExitCode> {
    let ws = open(root)?;
    let notes: Vec<Note> = ws
        .notes()
        .map(|n| Note {
            items: Vec::new(),
            links: Vec::new(),
            ..n.clone()
        })
        .collect();
    print(&json!(notes))
}

fn note(root: &Path, path: &RelPath) -> Result<ExitCode> {
    let ws = open(root)?;
    let note = ws
        .note(path)
        .with_context(|| format!("no note {path} in the workspace"))?;
    let backlinks: Vec<Value> = ws
        .backlinks(path)
        .into_iter()
        .map(|(from, link)| json!({ "from": from, "link": link }))
        .collect();
    print(&json!({ "note": note, "backlinks": backlinks }))
}

/// `[ROOT] [QUERY] [FLAGS]`: the flags set their fields over the QUERY's.
fn query_items(args: &[String]) -> Result<ExitCode> {
    let mut words = Vec::new();
    let mut flags = Map::new();
    let mut text_output = false;
    let mut args = args.iter();
    while let Some(arg) = args.next() {
        let mut value = || args.next().with_context(|| format!("{arg} needs a value"));
        let (field, set) = match arg.as_str() {
            "--text-output" => {
                text_output = true;
                continue;
            }
            "--tasks" => ("kind", json!(ItemKind::Task)),
            "--open" => ("done", json!(false)),
            "--tag" => ("tag", json!(value()?)),
            "--path" => ("path", json!(value()?)),
            "--text" => ("text", json!(value()?)),
            "--due-before" => ("due_before", json!(value()?)),
            "--due-after" => ("due_after", json!(value()?)),
            "--done-before" => ("done_before", json!(value()?)),
            "--done-after" => ("done_after", json!(value()?)),
            "--limit" => {
                let n = value()?;
                (
                    "limit",
                    json!(n.parse::<usize>().with_context(|| format!("--limit {n}"))?),
                )
            }
            _ => {
                words.push(arg.clone());
                continue;
            }
        };
        flags.insert(field.into(), set);
    }
    let given = words.last().is_some_and(|w| w.starts_with('{'));
    let (root, rest) = split(&words, usize::from(given))?;
    let mut fields: Map<String, Value> = match rest.first() {
        Some(json) => serde_json::from_str(json).context("QUERY isn't a JSON object")?,
        None => Map::new(),
    };
    fields.extend(flags);
    let q: Query = serde_json::from_value(Value::Object(fields)).context("not a query")?;
    let days = [&q.due_before, &q.due_after, &q.done_before, &q.done_after];
    for day in days.into_iter().flatten() {
        ensure!(
            query::date(day) == Some(day.as_str()),
            "{day} isn't a date (YYYY-MM-DD)"
        );
    }
    let items = query::run(&open(&root)?, &q);
    if !text_output {
        return print(&json!(items));
    }
    let mut out = io::stdout().lock();
    for item in &items {
        writeln!(out, "{}", line(item))?;
    }
    Ok(ExitCode::SUCCESS)
}

/// `path:line  [status] text  due DATE`, the line counted from 1 as editors do, with nothing a
/// terminal would act on.
fn line(item: &Item) -> String {
    let mark = match item.kind {
        ItemKind::Task => format!("[{}] ", item.status.unwrap_or(' ')),
        ItemKind::Heading => format!("{} ", "#".repeat(item.level.unwrap_or(1).into())),
        ItemKind::ListItem => "- ".into(),
    };
    let due = item
        .fields
        .get("due")
        .map(|d| format!("  due {d}"))
        .unwrap_or_default();
    let line = format!("{}:{}  {mark}{}{due}", item.path, item.line + 1, item.text);
    line.chars()
        .filter(|&c| c == '\t' || !(c.is_control() || c == '\u{2028}' || c == '\u{2029}'))
        .collect()
}

/// The change to the item with this id, as it is now.
fn by_id(root: &Path, id: ItemId, change: Change) -> Result<ExitCode> {
    let mut ws = open(root)?;
    let Some(item) = ws.notes().flat_map(|n| &n.items).find(|i| i.id == id) else {
        return edited(Err(EditError::NotFound {
            what: format!("item {}", id.0),
        }));
    };
    let req = EditRequest {
        path: item.path.clone(),
        item: id,
        rev: item.rev.clone(),
        change,
    };
    edited(edit::apply(&mut ws, &req))
}

/// `[ROOT] TEXT [--to PATH] [--under ID]`: `--under` a heading is last in its section, under
/// any other item last among those nested under it.
fn add(args: &[String]) -> Result<ExitCode> {
    let mut words = Vec::new();
    let (mut to, mut under) = (None, None);
    let mut args = args.iter();
    while let Some(arg) = args.next() {
        let mut value = || args.next().with_context(|| format!("{arg} needs a value"));
        match arg.as_str() {
            "--to" => to = Some(RelPath::new(value()?.as_str())?),
            "--under" => under = Some(ItemId(value()?.clone())),
            _ => words.push(arg.clone()),
        }
    }
    let (root, rest) = split(&words, 1)?;
    let mut ws = open(&root)?;
    let place = match (to, under) {
        (to, Some(id)) => {
            let notes = ws
                .notes()
                .filter(|n| to.as_ref().is_none_or(|to| &n.path == to));
            let Some(item) = notes.flat_map(|n| &n.items).find(|i| i.id == id) else {
                return edited(Err(EditError::NotFound {
                    what: format!("item {}", id.0),
                }));
            };
            let at = match item.kind {
                ItemKind::Heading => At::InSection { heading: id },
                _ => At::Under { item: id },
            };
            Some(Place {
                path: item.path.clone(),
                at,
            })
        }
        (Some(path), None) => Some(Place { path, at: At::End }),
        (None, None) => None,
    };
    let req = CreateRequest {
        place,
        text: rest[0].clone(),
    };
    edited(edit::create(&mut ws, &req))
}

/// `RULE [--times T] [--from DAY] [-n N]`: the rule's words may come unquoted.
fn repeat(args: &[String]) -> Result<ExitCode> {
    let mut rule = Vec::new();
    let (mut times, mut from, mut count) = (Vec::new(), edit::today(), 5);
    let mut args = args.iter();
    while let Some(arg) = args.next() {
        let mut value = || args.next().with_context(|| format!("{arg} needs a value"));
        match arg.as_str() {
            "--times" => {
                let value = value()?;
                times = Slot::list(value).with_context(|| {
                    format!(
                        "--times {value:?}: times of day like 09:00 or 09:00-10:15, between commas"
                    )
                })?;
            }
            "--from" => from = value()?.clone(),
            "-n" => {
                let n = value()?;
                count = n.parse().with_context(|| format!("-n {n}"))?;
            }
            flag if flag.starts_with("--") => bail!("unknown flag {flag}; see `lode help`"),
            word => rule.push(word),
        }
    }
    ensure!(
        !rule.is_empty(),
        "lode repeat needs a RULE; see `lode help`"
    );
    match recur::preview(&rule.join(" "), &times, &from, count) {
        Ok(days) => print(&json!(days)),
        Err(why) => print(&json!(EditError::Refused { why })).map(|_| ExitCode::from(2)),
    }
}

/// The result on stdout either way, so a script reads one JSON document and branches on the
/// exit code.
fn edited(result: Result<EditResult, EditError>) -> Result<ExitCode> {
    match result {
        Ok(done) => print(&json!(done)),
        Err(refused) => print(&json!(refused)).map(|_| ExitCode::from(2)),
    }
}

/// Starts watching before reading, so no change made during the scan is missed.
fn watch(root: &Path) -> Result<ExitCode> {
    let (_watcher, news) = Watcher::new(root).context("can't watch the workspace")?;
    let mut ws = open(root)?;
    let mut out = io::stdout().lock();
    for heard in news {
        for event in ws.heard(heard) {
            writeln!(out, "{}", serde_json::to_string(&event)?)?;
            out.flush()?;
        }
    }
    bail!("the watcher stopped")
}

/// One JSON document: indented for a person at a terminal, on one line for a program.
fn print(value: &Value) -> Result<ExitCode> {
    let out = io::stdout();
    let text = if out.is_terminal() {
        serde_json::to_string_pretty(value)?
    } else {
        value.to_string()
    };
    writeln!(out.lock(), "{text}")?;
    Ok(ExitCode::SUCCESS)
}

/// A reader that stops early (`lode query | head`) is not an error.
fn broken_pipe(e: &anyhow::Error) -> bool {
    e.chain()
        .filter_map(|cause| cause.downcast_ref::<io::Error>())
        .any(|io| io.kind() == io::ErrorKind::BrokenPipe)
}
