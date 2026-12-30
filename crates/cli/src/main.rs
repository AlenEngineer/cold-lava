//! `lode`: a workspace's notes and items as JSON, for scripts and extensions.

mod sorted;

use anyhow::{Context, Result, anyhow, bail, ensure};
use lode_engine::settings::MineSettings;
use lode_engine::watch::Watcher;
use lode_engine::{
    At, Change, CreateRequest, Day, EditError, EditRequest, Item, ItemId, ItemKind, Link, Place,
    PlacesRequest, PropChange, Query, RelPath, Rev, Slot, Status, Undo, Workspace, agenda,
    backfill, edit, fields, history, import, mine, places, query, recur, render, settings, shown,
    shown_json, when,
};
use serde::Serialize;
use serde_json::{Map, Value, json};
use std::io::{self, IsTerminal, Read, Write};
use std::path::{Path, PathBuf};
use std::process::ExitCode;

const USAGE: &str = "\
lode: Markdown notes as data. Prints JSON; ROOT is a folder in a mine, `.` when left out.
A mine is a folder whose .lode.toml says format = 1, and `lode init` makes one. lode opens the
mine ROOT is in, found the way git finds a repository: by the nearest folder, at ROOT or above,
that holds a .lode.toml or .obsidian/. A folder that holds .obsidian/ without being a mine is an
Obsidian vault: lode opens none and writes nothing into one. A PATH is a note's path from the
mine's root, wherever ROOT is.

  lode init [FOLDER]              make FOLDER a mine: write its .lode.toml, with format = 1,
                                  making FOLDER when it isn't there yet; refused, with what
                                  lode found, when FOLDER or a folder above it holds a
                                  .lode.toml or .obsidian/
  lode find [FOLDER]              the root of the mine FOLDER is in, or why lode opens nothing
                                  there: prints {unopened, why} and exits 2, `unopened` naming
                                  which refusal it is: `nothing` when FOLDER is there and in
                                  no mine, so `lode init` would make it one, `unreadable` when
                                  FOLDER isn't there or lode can't look
  lode import VAULT MINE          copy the Obsidian vault, or lode workspace from before the
                                  mine, at VAULT into a new mine at MINE, an empty folder or a
                                  new one, translating task lines, links and settings as
                                  docs/mine.md says; never writes to VAULT. Prints the mine, how
                                  many notes and attachments it copied, and `reported`: each
                                  thing it couldn't translate or didn't copy, by file and line
  lode notes [ROOT]               the notes list: each note's path, title, folder, tags and
                                  open tasks
      --search WORDS               only the notes whose path and tags hold each word, case
                                   and accents aside, `found` marking those in the title and
                                   `fit` (`exact`, `prefix`, `title`, `other`) ranking the match
      --links                      each with `link` too, the shortest target that leads to it, to
                                   write as `[[target]]` (omitted when none can)
  lode tags [ROOT]                every tag with how many notes have it, most first
      --prefix TEXT                only the tags that start with TEXT, case and accents aside,
                                   `exact` (true, else omitted) on the one TEXT is in full,
                                   accents counting, as a query for TEXT finds it
  lode links [ROOT]               each note's links, as the files they lead to, by note
      --ambiguous                  instead, each link that leads to no file because two or more
                                   have the name it gives, with the note it is in; the link's
                                   `ambiguous` lists those files, and writing a path picks one
  lode note [ROOT] PATH           one note, the links to it, `frontmatter_tags`, those of its tags
                                  its frontmatter lists, and `number_texts`, each number among its
                                  properties that lode can rewrite in place, as the note writes it
                                  (`2.50`), left out when there is none
  lode read-note [ROOT] PATH      the note's whole text as it is on disk, as `text`, with its
                                  `path`, its `title` and `eol`, the ending its new lines get
      --was SHOWN                  and, when that isn't SHOWN, what an editor held, `follow`,
                                   where its caret goes: `moved`, each line of the words of an
                                   item both texts have, `{was, now}` from 0, and `ends`, in
                                   UTF-16 units, where an item's words end before the fields it
                                   holds or the block id that end a line of them; each line
                                   ending counts as one. `moved` goes by an item's words or
                                   block id, so it takes a new task with the exact words a
                                   reworded one had for that one. It leaves out items with the
                                   same words under one parent in either text, what is nested in
                                   them, items whose words are on more or fewer lines than
                                   before, and lines below an item's words: a line diff places
                                   those
  lode save-note [ROOT] PATH --text TEXT --was SHOWN
                                  write TEXT as the note's whole text; refused as `changed` when
                                  the note no longer holds SHOWN, the text read before the change;
                                  with `kept`, PATH may hold TEXT, and what another program wrote
                                  there meanwhile is in that file
  lode create-note [ROOT] PATH    a new empty note, with the folders it is in and `.md` added when
                                  missing; refused as `exists` when something is at PATH
      --text TEXT                  holding TEXT instead
  lode rename-note [ROOT] PATH TO
                                  take the note at PATH to TO, a path from the mine's root, with
                                  the folders it is in and `.md` added when missing; links to it
                                  stay as written; refused as `exists` when something is at TO
  lode delete-note [ROOT] PATH    remove the note; links to it stay as written
  lode edit-frontmatter [ROOT] PATH CHANGE
                                  make one CHANGE to the note's frontmatter, made when there is
                                  none, every other line kept as it is; refused when lode can't
                                  make it without losing something there
      --add-tag TAG                put TAG in `tags`
      --remove-tag TAG             take TAG out of `tags`; one in the note's text stays
      --add KEY VALUE              add the property KEY with the text VALUE; refused when the
                                   note has it
      --set KEY VALUE              give the property KEY the value VALUE, added when the note
                                   hasn't it: text, or a number, true or false over another;
                                   refused over a list or anything else one line can't hold,
                                   and over a number lode can't rewrite in place, even when
                                   VALUE is the number it already holds
      --remove KEY                 take out the property KEY
      --rev REV                    refused as `changed` when the note's `rev` isn't REV any more
  lode add-image [ROOT] PATH --mime MIME
                                  put the image on stdin, 16 MB at most, in the folder of the
                                  note at PATH, never over a file that is there: prints its
                                  `path` and the `embed` that shows it in the note, which is
                                  left as it is. MIME is its type (image/png); when it is \"\",
                                  NAME's extension says
      --name NAME                  called NAME instead of `image`, with -2, -3 and so on after
                                   it when any file in the mine is called that
  lode render [ROOT] PATH         one note as HTML for reading
  lode summary [ROOT]             the mine's root, what lode `reads` of it as a sentence, counts,
                                  tags, folders, the folders left out and why, today's inbox
                                  note, or what lode refuses while it can't follow a setting,
                                  and in `inbox_label` what the inbox is called where a task
                                  can go
  lode settings [ROOT]            the mine's `inbox` and `date` as its .lode.toml sets them (null
                                  when left out), lode's `defaults` for them, `refusing` (each
                                  `{key, why}` lode can't follow), and the file
      --save SETTINGS --was SHOWN  instead, write SETTINGS ({\"inbox\": ..., \"date\": ...}) to
                                   .lode.toml, keeping every other line, and print them read
                                   back; nothing is written while lode can't follow them, or when
                                   the file no longer says SHOWN, what was read before the change
  lode settings --preview SETTINGS
                                  what SETTINGS would make of today if saved, reading no mine:
                                  the inbox note's `path`, or `refused` (each `{key, why}` lode
                                  can't follow), and whether it is `daily` either way
  lode search [ROOT] TEXT         lines of notes that hold TEXT, case and accents aside
  lode places [ROOT] REQUEST      where a task can go, as the app's place picker lists them:
                                  REQUEST's `inbox` note, then its `near` note, then every
                                  note, folder by folder with the top level first, each
                                  followed by its sections; only those holding each of its
                                  `words`, case and accents aside, at most its `limit`, with
                                  `more` when there are others
  lode query [ROOT] [QUERY]       items matching a Query, as JSON; a DAY is YYYY-MM-DD. A query
                                  with an end of a date range that isn't a day is refused: lode
                                  prints each such end, as {field, end, text, why}, and exits 2
      --tasks  --open  --tag T  --path P  --text T  --limit N
      --date FIELD:AFTER..BEFORE   a date in FIELD from AFTER to BEFORE, both in; leave either
                                   out for no bound, or give FIELD:DAY for one day. FIELD `day`
                                   is the day a task is planned for: scheduled, else due
      --missing FIELD              an item with no date in FIELD matches --date FIELD too
      --on DAY                     tasks planned for DAY, as --date day:DAY
      --due-before DAY  --due-after DAY  --done-before DAY  --done-after DAY
      --state STATUS               tasks whose status is todo, doing, done or cancelled
      --started DAY                tasks that have started by DAY: by their start date and an
                                   open parent's, but no later than their own due or scheduled
                                   day (docs/mine.md)
      --problems                   tasks with a field lode can't trust: a value it can't read, or
                                   a name written twice. Each is in the task's `problems`, and lode
                                   changes the task's status and fields only to set or remove it
      --text-output                one line per item, for people
  lode agenda [ROOT] [QUERY]      the open tasks a query finds (all when left out), as the
                                  agenda groups them as of today: overdue, today, unplanned (in
                                  the inbox `unplanned_after` days with no date), the next 7 days,
                                  later, undated, each in its order, with the tasks that
                                  start after today and the counts; takes the query's flags, and
                                  with --limit N keeps the first N in that order, counting all
  lode when [ROOT] WHEN           what saving a When (a task's days, times and repeat, as an
                                  item's `when` holds them) writes to a new task, without writing:
                                  the When with its rule worded, each field that changes and the
                                  fields as the line will hold them; one that saving would refuse
                                  prints its refusal and exits with 2
      --item ID                    what it writes to that task instead
  lode starts-under [ROOT] ITEM_ID WHEN
                                  the day a new task with WHEN's days, added under the item
                                  ITEM_ID, waits until for it and the tasks above it, as
                                  --started counts it; null when it doesn't wait past its own
                                  start
  lode add [ROOT] TEXT            a new task at the end of today's inbox note
      --to PATH                    at the end of the note at PATH instead, made when missing
      --under ID                   last in that heading's section, or nested under that item
  lode create [ROOT] CREATE       a new task where a CreateRequest puts it, with its `changes`
  lode edit [ROOT] EDIT           changes to one item (an EditRequest), made in order and saved
                                  as one write with one undo, or none when one is refused:
                                  toggle, set-status, set-field, set-text; or one delete
                                  or move alone
  lode toggle [ROOT] ITEM_ID      tick or untick a task as it is now
  lode cancel [ROOT] ITEM_ID      cancel a task as it is now
  lode delete [ROOT] ITEM_ID      take out an item and everything nested under it
  lode undo [ROOT] UNDO           put back the files an edit, save-note, create-note, rename-note,
                                  delete-note or edit-frontmatter wrote or removed (its result's
                                  `undo`)
  lode repeat RULE                the next days a task repeating by RULE (`every week on Monday`)
                                  is on, as ticking it would write them, as `next`, each
                                  {day, time}, `time` left out without --times, and `ends`
                                  when none follows them; a rule lode can't follow prints
                                  its refusal and exits with 2
      --times \"09:00, 21:00\"       at these times of day
      --from YYYY-MM-DD            the day the task is on now, today when left out
      --until YYYY-MM-DD           the last day it comes back
      -n N                         how many, 5 when left out
  lode day TEXT                   TEXT as a day, read as lode reads every day it is given:
                                  YYYY-MM-DD, a day the calendar has (2026-02-30 isn't one)
  lode marks                      where the note's text on stdin holds what lode reads as other
                                  than words, for an editor to mark, reading no mine: each
                                  `{from, to, kind}`, in UTF-16 units, `kind` one of heading,
                                  code, link, tag, field (one a task holds), marker (a
                                  task's checkbox) and ignored (math, HTML or the
                                  frontmatter); a wikilink's has `target_end` too, where its
                                  target ends, unless the link has a line break in it, its
                                  target a bracket, or what is after the target brackets
                                  that don't pair up before the `]]`
  lode watch [ROOT]               one JSON line per change, until stopped
  lode history [ROOT]             what happened to the notes: each day's counts, and when each
                                  note was first seen, last changed and last opened in lode
      --backfill                   instead, write what the git history says happened to each
                                   note to .lode/history/git.jsonl; prints how many commits and
                                   moments
      --opened PATH                instead, log that the note at PATH was opened

A mine's .lode.toml holds format = 1 and may set the inbox: `inbox = \"Inbox.md\"`, or
`\"Journal/{date}.md\"` for a note a day; Inbox.md when unset. `date = \"DD.MM.YYYY\"` says how
{date} is written, YYYY-MM-DD when unset. While lode can't follow `inbox` or `date`, each command
says why on stderr, and lode refuses new tasks in the inbox. A folder with its own .lode.toml
or .obsidian/ is left out of the mine around it, and `lode summary` lists it in `left_out` and
says why in `left_out_why`.
Commands that change notes, `watch` and `history` log what happened in `.lode/history/`.
Errors go to stderr with exit code 1. A refused edit, query or find, or a note lode won't
read, save, create, rename, change or delete, or an image it won't add, prints its JSON and exits with
2. A refused edit's `fixes`, when lode has any, are the changes that get past it.
LODE_TODAY=YYYY-MM-DD makes lode take that day as today; empty, it is as if unset. Set to
anything else, the commands that use today fail (summary, agenda, edit, toggle, cancel,
delete, add, create, repeat without --from, and settings --preview) and the others, help among
them, still work.
";

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match run(&args) {
        Ok(code) => code,
        Err(e) if broken_pipe(&e) => ExitCode::SUCCESS,
        Err(e) => {
            say_err(&format!("{e:#}"));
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
    let today = || Day::today().map_err(|e| anyhow!(e));
    match command.as_str() {
        "help" => usage(),
        "init" => {
            let (folder, _) = split(words, 0)?;
            let made = mine::init(&folder).map_err(|why| anyhow!(why))?;
            print(&json!({ "mine": made }))
        }
        "find" => match mine::find(&split(words, 0)?.0) {
            Ok(root) => print(&json!({ "mine": root })),
            Err(unopened) => print(&unopened).map(|_| ExitCode::from(2)),
        },
        "import" => {
            no_flags(words)?;
            let [vault, mine] = words else {
                bail!("lode import takes VAULT and MINE; see `lode help`");
            };
            let imported =
                import::import(Path::new(vault), Path::new(mine)).map_err(|why| anyhow!(why))?;
            print(&imported)
        }
        "notes" => {
            let (words, search) = asking(words, "--search", "WORDS")?;
            let (words, links) = having(&words, "--links");
            print(&open(&split(&words, 0)?.0)?.note_rows(&search, links))
        }
        "tags" => {
            let (words, prefix) = asking(words, "--prefix", "TEXT")?;
            print(&open(&split(&words, 0)?.0)?.tags_matching(&prefix))
        }
        "links" => links(words),
        "note" => {
            let (root, rest) = split(words, 1)?;
            note(&root, &RelPath::new(rest[0].as_str())?)
        }
        "read-note" => read_note(words),
        "save-note" => save_note(words),
        "create-note" => create_note(words),
        "rename-note" => {
            let (root, rest) = split(words, 2)?;
            edited(recorded(&root, |ws| {
                ws.rename_note(&RelPath::new(rest[0].as_str())?, &rest[1])
            })?)
        }
        "delete-note" => {
            let (root, rest) = split(words, 1)?;
            edited(recorded(&root, |ws| {
                ws.delete_note(&RelPath::new(rest[0].as_str())?)
            })?)
        }
        "edit-frontmatter" => edit_frontmatter(words),
        "add-image" => add_image(words),
        "render" => {
            let (root, rest) = split(words, 1)?;
            let path = RelPath::new(rest[0].as_str())?;
            let page = render::note(&open(&root)?, &path)
                .with_context(|| format!("no note {path} in the workspace"))?;
            print(&page)
        }
        "summary" => print(&open(&split(words, 0)?.0)?.summary(today()?)),
        "settings" => settings_of(words, today),
        "search" => {
            let (root, rest) = split(words, 1)?;
            print(&open(&root)?.search(&rest[0]))
        }
        "places" => {
            let (root, rest) = split(words, 1)?;
            let req: PlacesRequest =
                serde_json::from_str(&rest[0]).context("REQUEST isn't a PlacesRequest")?;
            print(&places::places(&open(&root)?, &req))
        }
        "query" => query_items(words),
        "agenda" => agenda_items(words, today()?),
        "when" => when_writes(words),
        "starts-under" => starts_under(words),
        "edit" => {
            let (root, rest) = split(words, 1)?;
            let req: EditRequest = serde_json::from_str(&rest[0]).with_context(|| {
                let unlisted = serde_json::from_str::<serde_json::Value>(&rest[0])
                    .is_ok_and(|v| !v["changes"].is_array());
                if unlisted {
                    "EDIT isn't an EditRequest; its `changes` are a list, even of one"
                } else {
                    "EDIT isn't an EditRequest"
                }
            })?;
            let today = today()?;
            edited(recorded(&root, |ws| edit::apply(ws, &req, today))?)
        }
        "toggle" | "cancel" | "delete" => {
            let (root, rest) = split(words, 1)?;
            let change = match command.as_str() {
                "toggle" => Change::Toggle,
                "cancel" => Change::SetStatus {
                    state: Status::Cancelled,
                },
                _ => Change::Delete,
            };
            by_id(&root, ItemId(rest[0].clone()), change, today()?)
        }
        "add" => add(words, today()?),
        "create" => {
            let (root, rest) = split(words, 1)?;
            let req: CreateRequest =
                serde_json::from_str(&rest[0]).context("CREATE isn't a create request")?;
            let today = today()?;
            edited(recorded(&root, |ws| edit::create(ws, &req, today))?)
        }
        "undo" => {
            let (root, rest) = split(words, 1)?;
            let undo: Undo = serde_json::from_str(&rest[0])
                .context("UNDO isn't an undo, the `undo` of an edit's result")?;
            match recorded(&root, |ws| edit::undo(ws, &undo))? {
                Ok(()) => {
                    let paths: Vec<&RelPath> = undo.files.iter().map(|f| &f.path).collect();
                    print(&json!({ "undone": paths }))
                }
                Err(refused) => print(&refused).map(|_| ExitCode::from(2)),
            }
        }
        "watch" => watch(&split(words, 0)?.0),
        "history" => history_of(words),
        "repeat" => repeat(words, today),
        "day" => {
            no_flags(words)?;
            let [text] = words else {
                bail!("lode day takes TEXT; see `lode help`");
            };
            print(&Day::parse(text).map_err(|why| anyhow!(why))?)
        }
        "marks" => {
            ensure!(
                words.is_empty(),
                "lode marks takes only the note's text on stdin; see `lode help`"
            );
            let text = io::read_to_string(io::stdin()).context("can't read the text on stdin")?;
            print(&lode_engine::marks(&text))
        }
        other => bail!("no command {other:?}; see `lode help`"),
    }
}

fn usage() -> Result<ExitCode> {
    write!(io::stdout().lock(), "{USAGE}")?;
    Ok(ExitCode::SUCCESS)
}

/// Refused when `words`, a command that takes no flags, holds one.
fn no_flags(words: &[String]) -> Result<()> {
    match words.iter().find(|w| w.starts_with("--")) {
        Some(flag) => bail!("unknown flag {flag}; see `lode help`"),
        None => Ok(()),
    }
}

/// The root as typed and the command's own words: the root is the first word when there is one
/// more word than the command takes, else `.`. The engine says why when it opens nothing there,
/// in the words the app shows, so the CLI adds none of its own.
fn split(words: &[String], takes: usize) -> Result<(PathBuf, &[String])> {
    no_flags(words)?;
    match words.split_first() {
        Some((root, rest)) if words.len() == takes + 1 => Ok((PathBuf::from(root), rest)),
        _ if words.len() == takes => Ok((PathBuf::from("."), words)),
        _ => bail!("wrong number of arguments; see `lode help`"),
    }
}

/// The mine `folder` is in, read. While lode can't follow a setting, stderr says what it refuses
/// and why.
fn open(folder: &Path) -> Result<Workspace> {
    let ws = Workspace::open(&mine::find(folder)?)?;
    if let Some(refusing) = ws.settings().refusing() {
        say_err(refusing);
    }
    Ok(ws)
}

/// `run` on the workspace, logging what happened to its notes: what changed since lode last saw
/// it, and what `run` changes. Says on stderr when that isn't being kept in the history: the
/// change itself went through, so the exit code stays the change's.
fn recorded<T>(root: &Path, run: impl FnOnce(&mut Workspace) -> T) -> Result<T> {
    let mut ws = open(root)?;
    history::start(&mut ws);
    let done = run(&mut ws);
    kept(&ws, &mut None);
    Ok(done)
}

/// Says on stderr why what happens isn't kept in the history, when that isn't what was `said`
/// last.
fn kept(ws: &Workspace, said: &mut Option<String>) {
    let why = history::unkept(ws);
    if why != said.as_deref() {
        if let Some(why) = why {
            say_err(why);
        }
        *said = why.map(str::to_owned);
    }
}

/// `args` without `flag`, and the `what` given after it: empty when it isn't there.
fn asking(args: &[String], flag: &str, what: &str) -> Result<(Vec<String>, String)> {
    let mut words = Vec::new();
    let mut asked = String::new();
    let mut args = args.iter();
    while let Some(arg) = args.next() {
        if arg == flag {
            let given = args.next();
            asked = given
                .with_context(|| format!("{flag} needs the {what}"))?
                .clone();
        } else {
            words.push(arg.clone());
        }
    }
    Ok((words, asked))
}

/// `args` without `flag`, and whether it is there.
fn having(args: &[String], flag: &str) -> (Vec<String>, bool) {
    let words: Vec<String> = args.iter().filter(|a| *a != flag).cloned().collect();
    let there = words.len() < args.len();
    (words, there)
}

/// `[ROOT] [--ambiguous]`: each note's links as the files they lead to, or instead the links that
/// lead to none because two or more files have the name they give.
fn links(args: &[String]) -> Result<ExitCode> {
    let (words, ambiguous) = having(args, "--ambiguous");
    let ws = open(&split(&words, 0)?.0)?;
    if ambiguous {
        print(&in_notes(ws.ambiguous()))
    } else {
        print(&ws.links())
    }
}

fn note(root: &Path, path: &RelPath) -> Result<ExitCode> {
    let ws = open(root)?;
    let note = ws
        .note(path)
        .with_context(|| format!("no note {path} in the workspace"))?;
    let mut page = json!({
        "note": note,
        "frontmatter_tags": ws.frontmatter_tags(path),
        "backlinks": in_notes(ws.backlinks(path)),
        "linked": ws.linked_from(path),
    });
    let numbers = ws.number_texts(path);
    if !numbers.is_empty() {
        page["number_texts"] = json!(numbers);
    }
    print(&page)
}

/// Each link as `{"from": PATH, "link": LINK}`, with the note it is in.
fn in_notes(links: Vec<(RelPath, Link)>) -> Value {
    let links = (links.into_iter()).map(|(from, link)| json!({ "from": from, "link": link }));
    Value::Array(links.collect())
}

/// `[ROOT] [QUERY] [FLAGS]`: each flag sets its conditions over the QUERY's and the flags'
/// before it, a date range's ends one by one.
fn query_items(args: &[String]) -> Result<ExitCode> {
    let (root, q, text_output) = parsed_query(args)?;
    let items = match query::run(&open(&root)?, &q) {
        Ok(items) => items,
        Err(refused) => return print(&refused).map(|_| ExitCode::from(2)),
    };
    if !text_output {
        return print(&items);
    }
    let mut out = io::stdout().lock();
    for item in &items {
        writeln!(out, "{}", line(item))?;
    }
    Ok(ExitCode::SUCCESS)
}

/// The open tasks a query finds, in the agenda's groups as of `today`.
fn agenda_items(args: &[String], today: Day) -> Result<ExitCode> {
    let (root, q, text_output) = parsed_query(args)?;
    let agenda = match agenda::agenda(&open(&root)?, &q, today) {
        Ok(agenda) => agenda,
        Err(refused) => return print(&refused).map(|_| ExitCode::from(2)),
    };
    for problem in &agenda.problems {
        say_err(problem);
    }
    if !text_output {
        return print(&agenda);
    }
    let mut out = io::stdout().lock();
    for grouped in agenda.groups.iter().filter(|g| !g.items.is_empty()) {
        writeln!(out, "{:?}", grouped.group)?;
        for item in &grouped.items {
            let waits = agenda.waiting.iter().any(|w| w.id == item.id);
            writeln!(
                out,
                "  {}{}",
                line(item),
                if waits { "  (not started)" } else { "" }
            )?;
        }
    }
    Ok(ExitCode::SUCCESS)
}

/// `[ROOT] [--item ID] WHEN`: what saving the When writes, to that task or to a new one.
fn when_writes(args: &[String]) -> Result<ExitCode> {
    let mut words = Vec::new();
    let mut item = None;
    let mut args = args.iter();
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--item" => item = Some(ItemId(args.next().context("--item needs an id")?.clone())),
            _ => words.push(arg.clone()),
        }
    }
    let (root, rest) = split(&words, 1)?;
    let now: when::When = serde_json::from_str(&rest[0]).context("WHEN isn't a When")?;
    let ws = open(&root)?;
    let found = match &item {
        Some(id) => ws.item(id).map(Some).ok_or_else(|| EditError::NotFound {
            what: format!("item {}", id.0),
        }),
        None => Ok(None),
    };
    match found.and_then(|item| when::writes(item, now)) {
        Ok(writes) => print(&writes),
        Err(refused) => print(&refused).map(|_| ExitCode::from(2)),
    }
}

/// `[ROOT] ITEM_ID WHEN`: the day a new task with the When's days, added under the item, waits
/// until for the tasks above it.
fn starts_under(args: &[String]) -> Result<ExitCode> {
    let (root, rest) = split(args, 2)?;
    let new: when::When = serde_json::from_str(&rest[1]).context("WHEN isn't a When")?;
    let ws = open(&root)?;
    let id = ItemId(rest[0].clone());
    match ws
        .item(&id)
        .and_then(|item| Some((ws.note(&item.path)?, item)))
    {
        Some((note, item)) => print(&query::starts_under(note, item, &new)),
        None => print(&EditError::NotFound {
            what: format!("item {}", id.0),
        })
        .map(|_| ExitCode::from(2)),
    }
}

/// The workspace, the Query and `--text-output` that a query's words give.
fn parsed_query(args: &[String]) -> Result<(PathBuf, Query, bool)> {
    let mut words = Vec::new();
    let mut flags = json!({});
    let mut text_output = false;
    let mut args = args.iter();
    while let Some(arg) = args.next() {
        let mut value = || args.next().with_context(|| format!("{arg} needs a value"));
        let range = |field: &str, ends: Value| json!({ "dates": { field: ends } });
        let set = match arg.as_str() {
            "--text-output" => {
                text_output = true;
                continue;
            }
            "--tasks" => json!({ "kind": ItemKind::Task }),
            "--open" => json!({ "done": false }),
            "--tag" => json!({ "tag": value()? }),
            "--path" => json!({ "path": value()? }),
            "--text" => json!({ "text": value()? }),
            "--date" => {
                let spec = value()?;
                let (field, days) = spec
                    .split_once(':')
                    .filter(|(field, _)| !field.is_empty())
                    .with_context(|| format!("--date {spec}: give FIELD:AFTER..BEFORE"))?;
                let (after, before) = days.split_once("..").unwrap_or((days, days));
                let end = |day: &str| (!day.is_empty()).then(|| day.to_string());
                range(field, json!({ "after": end(after), "before": end(before) }))
            }
            "--missing" => range(value()?, json!({ "missing": true })),
            "--on" => {
                let day = value()?;
                range("day", json!({ "after": day, "before": day }))
            }
            "--due-before" => range(fields::DUE, json!({ "before": value()? })),
            "--due-after" => range(fields::DUE, json!({ "after": value()? })),
            "--done-before" => range(fields::DONE, json!({ "before": value()? })),
            "--done-after" => range(fields::DONE, json!({ "after": value()? })),
            "--state" => json!({ "state": value()? }),
            "--started" => json!({ "started": value()? }),
            "--problems" => json!({ "problems": true }),
            "--limit" => {
                let n = value()?;
                json!({ "limit": n.parse::<usize>().with_context(|| format!("--limit {n}"))? })
            }
            _ => {
                words.push(arg.clone());
                continue;
            }
        };
        merge(&mut flags, set);
    }
    let given = words.last().is_some_and(|w| w.starts_with('{'));
    let (root, rest) = split(&words, usize::from(given))?;
    let query: Map<String, Value> = match rest.first() {
        Some(json) => serde_json::from_str(json).context("QUERY isn't a JSON object")?,
        None => Map::new(),
    };
    let mut query = Value::Object(query);
    merge(&mut query, flags);
    let q: Query = serde_json::from_value(query).context("not a query")?;
    Ok((root, q, text_output))
}

/// `over` set into `base`: an object key by key, anything else whole.
fn merge(base: &mut Value, over: Value) {
    match (base, over) {
        (Value::Object(base), Value::Object(over)) => {
            for (key, value) in over {
                merge(base.entry(key).or_insert(Value::Null), value);
            }
        }
        (base, over) => *base = over,
    }
}

/// `path:line  [status] text  due DATE  (fix WORD: WHY)`, the line counted from 1 as editors do,
/// with nothing a terminal would act on (`shown`).
fn line(item: &Item) -> String {
    let mark = match item.kind {
        ItemKind::Task => format!("[{}] ", item.status.unwrap_or(' ')),
        ItemKind::Heading => format!("{} ", "#".repeat(item.level.unwrap_or(1).into())),
        ItemKind::ListItem => "- ".into(),
    };
    let due = item
        .fields
        .get(fields::DUE)
        .map(|d| format!("  due {d}"))
        .unwrap_or_default();
    let problems: String = (item.problems.iter())
        .map(|p| format!("  (fix {}: {})", p.word, p.why))
        .collect();
    shown(&format!(
        "{}:{}  {mark}{}{due}{problems}",
        item.path,
        item.line + 1,
        item.text
    ))
}

/// The change to the item with this id, as it is now.
fn by_id(root: &Path, id: ItemId, change: Change, today: Day) -> Result<ExitCode> {
    edited(recorded(root, |ws| {
        let Some(item) = ws.item(&id) else {
            return Err(EditError::NotFound {
                what: format!("item {}", id.0),
            });
        };
        let req = EditRequest {
            path: item.path.clone(),
            item: id,
            rev: item.rev.clone(),
            changes: vec![change],
        };
        edit::apply(ws, &req, today)
    })?)
}

/// `[ROOT] TEXT [--to PATH] [--under ID]`: `--under` a heading is last in its section, under
/// any other item last among those nested under it.
fn add(args: &[String], today: Day) -> Result<ExitCode> {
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
    edited(recorded(&root, |ws| {
        let place = match (to, under) {
            (to, Some(id)) => {
                let notes = ws
                    .notes()
                    .filter(|n| to.as_ref().is_none_or(|to| &n.path == to));
                let Some(item) = notes.flat_map(|n| &n.items).find(|i| i.id == id) else {
                    return Err(EditError::NotFound {
                        what: format!("item {}", id.0),
                    });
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
            changes: Vec::new(),
        };
        edit::create(ws, &req, today)
    })?)
}

/// `[ROOT] PATH [--was SHOWN]`: the note's whole text, and where a caret in SHOWN goes in it.
fn read_note(args: &[String]) -> Result<ExitCode> {
    let mut words = Vec::new();
    let mut was = None;
    let mut args = args.iter();
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--was" => was = Some(args.next().context("--was needs a value")?),
            _ => words.push(arg.clone()),
        }
    }
    let (root, rest) = split(&words, 1)?;
    let ws = open(&root)?;
    let path = RelPath::new(rest[0].as_str()).map_err(EditError::from);
    edited(path.and_then(|path| match was {
        Some(was) => ws.reread_note(&path, was),
        None => ws.read_note(&path),
    }))
}

/// `[ROOT] PATH --text TEXT --was SHOWN`: TEXT as the note's whole text, when it still holds SHOWN.
fn save_note(args: &[String]) -> Result<ExitCode> {
    let mut words = Vec::new();
    let (mut text, mut was) = (None, None);
    let mut args = args.iter();
    while let Some(arg) = args.next() {
        let mut value = || args.next().with_context(|| format!("{arg} needs a value"));
        match arg.as_str() {
            "--text" => text = Some(value()?),
            "--was" => was = Some(value()?),
            _ => words.push(arg.clone()),
        }
    }
    let (root, rest) = split(&words, 1)?;
    let (Some(text), Some(was)) = (text, was) else {
        bail!("lode save-note takes --text and --was; see `lode help`");
    };
    edited(recorded(&root, |ws| {
        ws.save_note(&RelPath::new(rest[0].as_str())?, was, text)
    })?)
}

/// `[ROOT] PATH [--text TEXT]`: a new note, empty without `--text`.
fn create_note(args: &[String]) -> Result<ExitCode> {
    let mut words = Vec::new();
    let mut text = "";
    let mut args = args.iter();
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--text" => text = args.next().context("--text needs a value")?,
            _ => words.push(arg.clone()),
        }
    }
    let (root, rest) = split(&words, 1)?;
    edited(recorded(&root, |ws| ws.create_note(&rest[0], text))?)
}

/// `[ROOT] PATH CHANGE [--rev REV]`: one change to the note's frontmatter.
fn edit_frontmatter(args: &[String]) -> Result<ExitCode> {
    let mut words = Vec::new();
    let (mut changes, mut rev) = (Vec::new(), None);
    let mut args = args.iter();
    while let Some(arg) = args.next() {
        let mut value = || {
            let value = args.next().with_context(|| format!("{arg} needs a value"));
            value.cloned()
        };
        match arg.as_str() {
            "--rev" => rev = Some(Rev(value()?)),
            "--add-tag" => changes.push(PropChange::AddTag { tag: value()? }),
            "--remove-tag" => changes.push(PropChange::RemoveTag { tag: value()? }),
            "--add" => changes.push(PropChange::AddProperty {
                key: value()?,
                value: value()?,
            }),
            "--set" => changes.push(PropChange::SetProperty {
                key: value()?,
                value: value()?,
            }),
            "--remove" => changes.push(PropChange::RemoveProperty { key: value()? }),
            _ => words.push(arg.clone()),
        }
    }
    let (root, rest) = split(&words, 1)?;
    let [change] = changes.as_slice() else {
        bail!(
            "lode edit-frontmatter takes one of --add-tag, --remove-tag, --add, --set and --remove; see `lode help`"
        );
    };
    edited(recorded(&root, |ws| {
        ws.edit_frontmatter(&RelPath::new(rest[0].as_str())?, rev.as_ref(), change)
    })?)
}

/// `[ROOT] PATH --mime MIME [--name NAME]`: the image on stdin, put beside the note at PATH.
fn add_image(args: &[String]) -> Result<ExitCode> {
    let mut words = Vec::new();
    let (mut mime, mut name) = (None, None);
    let mut args = args.iter();
    while let Some(arg) = args.next() {
        let mut value = || args.next().with_context(|| format!("{arg} needs a value"));
        match arg.as_str() {
            "--mime" => mime = Some(value()?),
            "--name" => name = Some(value()?.as_str()),
            _ => words.push(arg.clone()),
        }
    }
    let (root, rest) = split(&words, 1)?;
    let mime = mime.context("lode add-image takes --mime; see `lode help`")?;
    // One byte over the limit is enough for the engine to refuse it.
    let mut bytes = Vec::new();
    (io::stdin().lock().take(render::IMAGE_LIMIT as u64 + 1))
        .read_to_end(&mut bytes)
        .context("can't read the image on stdin")?;
    edited(recorded(&root, |ws| {
        ws.create_image(&RelPath::new(rest[0].as_str())?, name, mime, &bytes)
    })?)
}

/// `[ROOT] [--backfill | --opened PATH]`: the history read back, or one of the two instead.
fn history_of(args: &[String]) -> Result<ExitCode> {
    let mut words = Vec::new();
    let (mut backfill, mut opened) = (false, None);
    let mut args = args.iter();
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--backfill" => backfill = true,
            "--opened" => {
                let path = args.next().context("--opened needs the note's PATH")?;
                opened = Some(RelPath::new(path.as_str())?);
            }
            _ => words.push(arg.clone()),
        }
    }
    let root = split(&words, 0)?.0;
    match (backfill, opened) {
        (true, Some(_)) => bail!("--backfill and --opened are two commands; give one"),
        (true, None) => print(&backfill::run(&mine::find(&root)?)?),
        (false, Some(path)) => {
            let logged = recorded(&root, |ws| {
                history::opened(ws, &path).map(|()| history::unkept(ws).is_none())
            })?;
            // Logging is the command's whole job: when nothing was, why is already on stderr.
            if !logged.map_err(|e| anyhow!(e))? {
                return Ok(ExitCode::FAILURE);
            }
            print(&json!({ "opened": path }))
        }
        (false, None) => print(&recorded(&root, |ws| history::activity(ws))?),
    }
}

/// `[ROOT] [--save SETTINGS --was SHOWN]`, or `--preview SETTINGS` alone: the mine's settings,
/// saved first with `--save`, or what SETTINGS would make of `today`. Today is read only then.
fn settings_of(args: &[String], today: impl Fn() -> Result<Day>) -> Result<ExitCode> {
    let mut words = Vec::new();
    let (mut preview, mut save, mut was) = (None, None, None);
    let mut args = args.iter();
    while let Some(arg) = args.next() {
        let mut value = || -> Result<MineSettings> {
            let given = args
                .next()
                .with_context(|| format!("{arg} needs SETTINGS"))?;
            serde_json::from_str(given).with_context(|| {
                format!("{arg} {given}: SETTINGS are {{\"inbox\": ..., \"date\": ...}}")
            })
        };
        match arg.as_str() {
            "--preview" => preview = Some(value()?),
            "--save" => save = Some(value()?),
            "--was" => was = Some(value()?),
            _ => words.push(arg.clone()),
        }
    }
    match (preview, save, was) {
        (Some(settings), None, None) => {
            ensure!(
                words.is_empty(),
                "--preview reads no mine, so it takes no ROOT"
            );
            print(&settings::preview(&settings, today()?))
        }
        (None, Some(next), Some(was)) => {
            let mut ws = open(&split(&words, 0)?.0)?;
            ws.save_settings(&was, next).map_err(|why| anyhow!(why))?;
            print(&ws.settings_view())
        }
        (None, None, None) => print(&open(&split(&words, 0)?.0)?.settings_view()),
        _ => bail!("lode settings takes --preview alone, or --save with --was; see `lode help`"),
    }
}

/// `RULE [--times T] [--from DAY] [--until DAY] [-n N]`: the rule's words may come unquoted.
/// Without `--from`, the task is on `today`, which is read only then.
fn repeat(args: &[String], today: impl Fn() -> Result<Day>) -> Result<ExitCode> {
    let mut rule = Vec::new();
    let (mut times, mut from, mut until, mut count) = (Vec::new(), None, None, 5);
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
            "--from" => from = Some(Day::parse(value()?).map_err(|e| anyhow!("--from {e}"))?),
            "--until" => until = Some(Day::parse(value()?).map_err(|e| anyhow!("--until {e}"))?),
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
    let from = match from {
        Some(day) => day,
        None => today()?,
    };
    match recur::preview(&rule.join(" "), &times, from, until, count) {
        Ok(preview) => print(&preview),
        Err(why) => print(&EditError::refused(why)).map(|_| ExitCode::from(2)),
    }
}

/// The result on stdout either way, so a script reads one JSON document and branches on the
/// exit code.
fn edited<T: Serialize>(result: Result<T, EditError>) -> Result<ExitCode> {
    match result {
        Ok(done) => print(&done),
        Err(refused) => print(&refused).map(|_| ExitCode::from(2)),
    }
}

/// Starts watching before reading, so no change made during the scan is missed. Ends with why
/// when the mine stops opening, as after its `.lode.toml` loses `format = 1`.
fn watch(folder: &Path) -> Result<ExitCode> {
    let root = mine::find(folder)?;
    let (_watcher, news) = Watcher::new(&root).context("can't watch the workspace")?;
    let mut ws = open(&root)?;
    history::start(&mut ws);
    let mut said = None;
    kept(&ws, &mut said);
    let mut out = io::stdout().lock();
    while let Ok(first) = news.recv() {
        let burst: Vec<_> = std::iter::once(first).chain(news.try_iter()).collect();
        for event in ws.heard(burst)? {
            say_json(&mut out, &event, JsonStyle::Compact)?;
            out.flush()?;
        }
        kept(&ws, &mut said);
    }
    bail!("the watcher stopped")
}

/// One JSON document: indented for a person at a terminal, on one line for a program, each
/// object's keys in order either way.
fn print<T: Serialize + ?Sized>(value: &T) -> Result<ExitCode> {
    let out = io::stdout();
    let style = if out.is_terminal() {
        JsonStyle::Pretty
    } else {
        JsonStyle::Sorted
    };
    say_json(&mut out.lock(), value, style)?;
    Ok(ExitCode::SUCCESS)
}

enum JsonStyle {
    Pretty,
    Sorted,
    Compact,
}

/// Serializes and writes one JSON document and its line end: the sole place in the CLI that
/// turns values into JSON (`scripts/check-cli-output.sh`), so none leaves with a character a
/// terminal would act on.
fn say_json<T: Serialize + ?Sized>(
    out: &mut impl Write,
    value: &T,
    style: JsonStyle,
) -> Result<()> {
    let json = match style {
        JsonStyle::Pretty => {
            // Through a `Value`, which orders the keys: a person reading doesn't wait on the copy.
            serde_json::to_string_pretty(&serde_json::to_value(value)?)?
        }
        JsonStyle::Sorted => String::from_utf8(sorted::to_vec(value)?)?,
        JsonStyle::Compact => serde_json::to_string(value)?,
    };
    writeln!(out, "{}", shown_json(&json))?;
    Ok(())
}

/// Says `text` on stderr: the one way a message leaves the CLI (`scripts/check-cli-output.sh`).
fn say_err(text: &str) {
    eprintln!("lode: {}", shown(text));
}

/// A reader that stops early (`lode query | head`) is not an error.
fn broken_pipe(e: &anyhow::Error) -> bool {
    e.chain()
        .filter_map(|cause| cause.downcast_ref::<io::Error>())
        .any(|io| io.kind() == io::ErrorKind::BrokenPipe)
}
