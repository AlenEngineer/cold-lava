//! lode's desktop app: one window onto one workspace. Every read and write goes through the
//! engine; the UI in `ui/` calls the commands below.

mod editor;
mod live;
mod prefs;

use base64::prelude::{BASE64_STANDARD, Engine as _};
use live::{Live, NotOpened, Opened, folder_name};
use lode_engine::agenda::Agenda;
use lode_engine::render::{IMAGE_LIMIT, over_limit};
use lode_engine::settings::{self, MineSettings, MineSettingsView, Preview};
use lode_engine::when::{When, Writes};
use lode_engine::{
    Activity, CreateRequest, Day, EditError, EditRequest, EditResult, FrontmatterSaved, Hit,
    ImageSaved, Item, ItemId, Link, LinkedFrom, Mark, Note, NoteRow, NoteSaved, NoteText, Places,
    PlacesRequest, PropChange, Query, RefusedDay, RelPath, Rendered, Rev, Slot, Summary, TagCount,
    Undo, Workspace, backfill, history, mine, places,
};
use percent_encoding::{AsciiSet, NON_ALPHANUMERIC, utf8_percent_encode};
use prefs::{AppSettings, AppSettingsView};
use serde::Serialize;
use std::collections::BTreeMap;
use std::fs::File;
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use tauri::{AppHandle, Manager, State};
use tauri_plugin_dialog::DialogExt;
use tauri_plugin_opener::OpenerExt;

fn main() {
    let started = tauri::Builder::default()
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_dialog::init())
        .manage(Live::default())
        .invoke_handler(tauri::generate_handler![
            startup,
            open_workspace,
            create_mine,
            pick_folder,
            app_settings,
            save_app_settings,
            mine_settings,
            preview_mine_settings,
            save_mine_settings,
            open_mine_config,
            summary,
            notes,
            tags,
            links,
            ambiguous,
            search,
            places,
            note,
            read_note,
            save_note,
            create_note,
            rename_note,
            delete_note,
            edit_frontmatter,
            add_image,
            add_image_file,
            starts_under,
            render,
            image,
            query,
            agenda,
            when_writes,
            edit,
            create,
            undo,
            history,
            history_backfill,
            opened,
            preview_repeat,
            read_day,
            marks,
            open_in_obsidian,
            open_in_editor,
            open_url,
        ])
        .run(tauri::generate_context!());
    if let Err(e) = started {
        eprintln!("lode couldn't start: {e}");
        std::process::exit(1);
    }
}

/// The folder to open first: the one named on the command line, else the last one opened.
#[tauri::command]
async fn startup(app: AppHandle) -> Option<String> {
    let named = std::env::args_os()
        .nth(1)
        .and_then(|arg| arg.into_string().ok());
    named.or_else(|| prefs::last_opened(&app))
}

/// Opens the mine the folder `path` is in, or says why lode opens nothing there, as the engine
/// refused it (`lode find`): `~` is the person's home, and a relative path is from where the app
/// started.
#[tauri::command]
async fn open_workspace(
    app: AppHandle,
    live: State<'_, Live>,
    path: String,
) -> Result<Opened, NotOpened> {
    let folder = prefs::expand_tilde(&app, &path)?;
    let root = mine::find(&folder)?;
    open_root(&app, &live, &root)
}

/// Creates a new mine at `path` (creating any missing folders, or initializing an existing plain
/// folder) and opens it. Refuses if `path` is inside an existing mine or Obsidian vault.
#[tauri::command]
async fn create_mine(
    app: AppHandle,
    live: State<'_, Live>,
    path: String,
) -> Result<Opened, NotOpened> {
    let target = prefs::expand_tilde(&app, &path)?;
    let root = mine::init(&target)?;
    open_root(&app, &live, &root)
}

fn open_root(app: &AppHandle, live: &State<'_, Live>, root: &Path) -> Result<Opened, NotOpened> {
    let mut opened = live.open(app, root)?;
    opened.unremembered = prefs::record_recent(app, root).err();
    Ok(opened)
}

/// Opens the native folder picker (XDG Desktop Portal on Linux), starting in `start` when it
/// exists, else the user's XDG Documents directory. Returns `None` if cancelled.
#[tauri::command]
async fn pick_folder(
    app: AppHandle,
    title: Option<String>,
    start: Option<String>,
) -> Result<Option<String>, String> {
    let initial = start
        .as_deref()
        .and_then(|s| prefs::expand_tilde(&app, s).ok())
        .filter(|p| p.is_dir())
        .or_else(|| app.path().document_dir().ok())
        .or_else(|| app.path().home_dir().ok());
    let app_for_dialog = app.clone();
    let chosen = tauri::async_runtime::spawn_blocking(move || {
        let mut builder = app_for_dialog.dialog().file();
        if let Some(t) = title {
            builder = builder.set_title(t);
        }
        if let Some(dir) = initial {
            builder = builder.set_directory(dir);
        }
        builder.blocking_pick_folder()
    })
    .await
    .map_err(|e| format!("Folder picker failed: {e}"))?;
    Ok(chosen
        .and_then(|fp| fp.into_path().ok())
        .map(|p| prefs::tilde(&app, &p)))
}

#[tauri::command]
async fn app_settings(app: AppHandle) -> AppSettingsView {
    prefs::load(&app)
}

#[tauri::command]
async fn save_app_settings(
    app: AppHandle,
    settings: AppSettings,
) -> Result<AppSettingsView, String> {
    prefs::save(&app, settings)
}

/// The open mine's `inbox` and `date` as Settings shows them (`lode settings`).
#[tauri::command]
async fn mine_settings(app: AppHandle, live: State<'_, Live>) -> Result<MineSettingsView, String> {
    live.with(|ws| shown(&app, ws.settings_view()))
}

/// What `inbox` and `date` would make of `today` if saved (`lode settings --preview`).
#[tauri::command]
async fn preview_mine_settings(inbox: Option<String>, date: Option<String>, today: Day) -> Preview {
    settings::preview(&MineSettings { inbox, date }, today)
}

/// Saves `settings` to the open mine's `.lode.toml` and reads them back (`lode settings --save`);
/// `was` is what the person was shown, so another program's change since is refused.
#[tauri::command]
async fn save_mine_settings(
    app: AppHandle,
    live: State<'_, Live>,
    was: MineSettings,
    settings: MineSettings,
) -> Result<MineSettingsView, String> {
    live.with(|ws| {
        ws.save_settings(&was, settings)?;
        Ok(shown(&app, ws.settings_view()))
    })?
}

/// `view` with its file shortened with `~`, as the app shows every path in the person's home.
fn shown(app: &AppHandle, mut view: MineSettingsView) -> MineSettingsView {
    view.file_path = prefs::tilde(app, &view.file_path).into();
    view
}

/// Opens the open mine's `.lode.toml` in the system's editor.
#[tauri::command]
async fn open_mine_config(app: AppHandle, live: State<'_, Live>) -> Result<(), String> {
    let file = live.with(|ws| ws.root().join(mine::LODE_TOML))?;
    open_file_in_editor(&app, &file)
}

#[tauri::command]
async fn summary(live: State<'_, Live>) -> Result<Summary, String> {
    live.with(|ws| Ok(ws.summary(Day::today()?)))?
}

/// The notes list: every note, or those whose path and tags hold each word of `search`; with
/// `links`, each with the target that links to it.
#[tauri::command]
async fn notes(
    live: State<'_, Live>,
    search: Option<String>,
    links: Option<bool>,
) -> Result<Vec<NoteRow>, String> {
    let search = search.as_deref().unwrap_or_default();
    live.with(|ws| ws.note_rows(search, links.unwrap_or_default()))
}

/// The mine's tags, or those that start with `prefix`, each with how many notes have it and whether
/// it is `prefix` in full.
#[tauri::command]
async fn tags(live: State<'_, Live>, prefix: Option<String>) -> Result<Vec<TagCount>, String> {
    live.with(|ws| ws.tags_matching(prefix.as_deref().unwrap_or_default()))
}

/// Each note's links, as the files they lead to, by note: the Map's lines.
#[tauri::command]
async fn links(live: State<'_, Live>) -> Result<BTreeMap<RelPath, Vec<RelPath>>, String> {
    live.with(|ws| {
        let links = ws.links().into_iter();
        let owned = links.map(|(note, to)| (note.clone(), to.into_iter().cloned().collect()));
        owned.collect()
    })
}

/// Every link that leads to no note because two or more have the name it gives, with the note it
/// is in: the Notes list's links to fix.
#[tauri::command]
async fn ambiguous(live: State<'_, Live>) -> Result<Vec<(RelPath, Link)>, String> {
    live.with(|ws| ws.ambiguous())
}

/// The lines of every note that hold `text`, folded.
#[tauri::command]
async fn search(live: State<'_, Live>, text: String) -> Result<Vec<Hit>, String> {
    live.with(|ws| ws.search(&text))
}

/// Where a task can go, as the place picker lists them (places.rs).
#[tauri::command]
async fn places(live: State<'_, Live>, request: PlacesRequest) -> Result<Places, String> {
    live.with(|ws| places::places(ws, &request))
}

#[derive(Serialize)]
struct NotePage {
    note: Note,
    /// Those of the note's tags its frontmatter lists, which `edit_frontmatter` can take out.
    frontmatter_tags: Vec<String>,
    /// Each number among its properties that lode can rewrite in place, as the note writes it
    /// (`Workspace::number_texts`); left out when there is none.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    number_texts: BTreeMap<String, String>,
    /// The note each link to this one is in, and the link.
    backlinks: Vec<(RelPath, Link)>,
    /// Those in other notes, counted: what a rename or a delete leaves as written.
    linked: LinkedFrom,
}

/// The day a new task with `when`'s days, added under the item `item` in the note at `path`,
/// waits until for the tasks above it (`query::starts_under`). `None` when it doesn't wait past
/// its own start, or when the item isn't there any more.
#[tauri::command]
async fn starts_under(
    live: State<'_, Live>,
    path: RelPath,
    item: ItemId,
    when: When,
) -> Result<Option<Day>, String> {
    live.with(|ws| {
        let note = ws.note(&path)?;
        let item = note.items.iter().find(|i| i.id == item)?;
        lode_engine::query::starts_under(note, item, &when)
    })
}

/// `None` when there's no note at `path`, or not any more.
#[tauri::command]
async fn note(live: State<'_, Live>, path: RelPath) -> Result<Option<NotePage>, String> {
    live.with(|ws| note_page(ws, &path))
}

/// The note's whole text as it is on disk, for the editor: `was` is the text it holds, if any.
#[tauri::command]
async fn read_note(
    live: State<'_, Live>,
    path: RelPath,
    was: Option<String>,
) -> Result<NoteText, EditError> {
    live.with(|ws| match &was {
        Some(was) => ws.reread_note(&path, was),
        None => ws.read_note(&path),
    })
    .unwrap_or_else(|why| Err(EditError::Io { why }))
}

/// Writes `text` as the note's whole text when it still holds `expected`, what `read_note` gave
/// or the last save wrote.
#[tauri::command]
async fn save_note(
    live: State<'_, Live>,
    path: RelPath,
    expected: String,
    text: String,
) -> Result<NoteSaved, EditError> {
    live.with(|ws| ws.save_note(&path, &expected, &text))
        .unwrap_or_else(|why| Err(EditError::Io { why }))
}

/// Makes an empty note. `path` is as the person typed it: the engine adds `.md`, or refuses it.
#[tauri::command]
async fn create_note(live: State<'_, Live>, path: String) -> Result<NoteSaved, EditError> {
    live.with(|ws| ws.create_note(&path, ""))
        .unwrap_or_else(|why| Err(EditError::Io { why }))
}

/// Takes the note at `from` to the path `to`, as the person typed it: the engine adds `.md`, or
/// refuses it.
#[tauri::command]
async fn rename_note(
    live: State<'_, Live>,
    from: RelPath,
    to: String,
) -> Result<NoteSaved, EditError> {
    live.with(|ws| ws.rename_note(&from, &to))
        .unwrap_or_else(|why| Err(EditError::Io { why }))
}

/// Removes the note at `path`.
#[tauri::command]
async fn delete_note(live: State<'_, Live>, path: RelPath) -> Result<NoteSaved, EditError> {
    live.with(|ws| ws.delete_note(&path))
        .unwrap_or_else(|why| Err(EditError::Io { why }))
}

/// Makes `change` to the frontmatter of the note at `path`, as long as the note is still at `rev`.
#[tauri::command]
async fn edit_frontmatter(
    live: State<'_, Live>,
    path: RelPath,
    rev: Option<Rev>,
    change: PropChange,
) -> Result<FrontmatterSaved, EditError> {
    live.with(|ws| ws.edit_frontmatter(&path, rev.as_ref(), &change))
        .unwrap_or_else(|why| Err(EditError::Io { why }))
}

/// Puts an image pasted in the page, `data` in base64, in the folder of `note`.
#[tauri::command]
async fn add_image(
    live: State<'_, Live>,
    note: RelPath,
    name: Option<String>,
    mime: String,
    data: String,
) -> Result<ImageSaved, EditError> {
    // Before it is decoded: base64 writes each 3 bytes as 4.
    if data.len() > IMAGE_LIMIT.div_ceil(3) * 4 {
        return Err(EditError::refused(over_limit()));
    }
    let bytes = BASE64_STANDARD.decode(data);
    let bytes = bytes.map_err(|e| EditError::refused(format!("the image isn't base64: {e}")))?;
    live.with(|ws| ws.create_image(&note, name.as_deref(), &mime, &bytes))
        .unwrap_or_else(|why| Err(EditError::Io { why }))
}

/// Puts a copy of the image `file`, dropped on the window, in the folder of `note`: the window
/// takes a drop before the page, which hears only its path. `None` when `file` is a folder.
#[tauri::command]
async fn add_image_file(
    live: State<'_, Live>,
    note: RelPath,
    file: PathBuf,
) -> Result<Option<ImageSaved>, EditError> {
    if file.is_dir() {
        return Ok(None);
    }
    let name = file.file_name().unwrap_or_default().to_string_lossy();
    let bytes = read_image(&file)
        .map_err(|e| EditError::refused(format!("can't read {}: {e}", file.display())))?;
    live.with(|ws| ws.create_image(&note, Some(&name), "", &bytes))
        .unwrap_or_else(|why| Err(EditError::Io { why }))
        .map(Some)
}

/// The note at `path` as a page to read; `None` when there's no note there, or not any more.
#[tauri::command]
async fn render(live: State<'_, Live>, path: RelPath) -> Result<Option<Rendered>, String> {
    live.with(|ws| lode_engine::render::note(ws, &path))
}

/// An image in the workspace as a `data:` URL, for a page's `<img data-path>`.
#[tauri::command]
async fn image(live: State<'_, Live>, path: RelPath) -> Result<String, String> {
    let mime = lode_engine::render::image_type(&path);
    let mime = mime.ok_or_else(|| format!("{path} isn't an image."))?;
    let file = live.with(|ws| {
        let listed = ws.files().any(|f| *f == path);
        listed.then(|| path.to_fs(ws.root()))
    })?;
    let file = file.ok_or_else(|| format!("There's no {path} in the workspace."))?;
    let bytes = read_image(&file).map_err(|e| format!("Can't show {path}: {e}."))?;
    let data = BASE64_STANDARD.encode(bytes);
    Ok(format!("data:{mime};base64,{data}"))
}

/// The bytes of a plain file, not a symlink; `FileTooLarge` when it is over `IMAGE_LIMIT`.
fn read_image(file: &Path) -> io::Result<Vec<u8>> {
    if !std::fs::symlink_metadata(file)?.is_file() {
        return Err(io::Error::other("it isn't a plain file"));
    }
    let mut bytes = Vec::new();
    let mut limited = File::open(file)?.take(IMAGE_LIMIT as u64 + 1);
    limited.read_to_end(&mut bytes)?;
    if bytes.len() > IMAGE_LIMIT {
        return Err(io::Error::new(io::ErrorKind::FileTooLarge, over_limit()));
    }
    Ok(bytes)
}

/// Why a query has no answer: the ends of its date ranges that aren't days, as the engine
/// refused it, or anything else, in words. The UI gets the refusal as a list and draws it at its
/// boxes, as `lode query` prints it.
#[derive(Serialize)]
#[serde(untagged)]
enum Unanswered {
    Refused(Vec<RefusedDay>),
    Failed(String),
}

impl From<String> for Unanswered {
    fn from(why: String) -> Unanswered {
        Unanswered::Failed(why)
    }
}

#[tauri::command]
async fn query(live: State<'_, Live>, q: Query) -> Result<Vec<Item>, Unanswered> {
    live.with(|ws| lode_engine::query::run(ws, &q))?
        .map_err(Unanswered::Refused)
}

/// What saving `when` writes to the task `item`, or to a new one; refused as saving it would be.
#[tauri::command]
async fn when_writes(
    live: State<'_, Live>,
    item: Option<ItemId>,
    when: When,
) -> Result<Writes, EditError> {
    live.with(|ws| {
        let found = match &item {
            Some(id) => Some(ws.item(id).ok_or_else(|| EditError::NotFound {
                what: "That task isn't there any more.".into(),
            })?),
            None => None,
        };
        lode_engine::when::writes(found, when)
    })
    .unwrap_or_else(|why| Err(EditError::Io { why }))
}

/// The open tasks `q` finds, in the agenda's groups as of `today`: the window's today, so the
/// groups and the dates beside them agree.
#[tauri::command]
async fn agenda(live: State<'_, Live>, q: Query, today: Day) -> Result<Agenda, Unanswered> {
    live.with(|ws| lode_engine::agenda::agenda(ws, &q, today))?
        .map_err(Unanswered::Refused)
}

#[tauri::command]
async fn edit(live: State<'_, Live>, req: EditRequest) -> Result<EditResult, EditError> {
    let today = Day::today().map_err(EditError::refused)?;
    live.with(|ws| lode_engine::edit::apply(ws, &req, today))
        .unwrap_or_else(|why| Err(EditError::Io { why }))
}

#[tauri::command]
async fn create(live: State<'_, Live>, req: CreateRequest) -> Result<EditResult, EditError> {
    let today = Day::today().map_err(EditError::refused)?;
    live.with(|ws| lode_engine::edit::create(ws, &req, today))
        .unwrap_or_else(|why| Err(EditError::Io { why }))
}

/// Puts back what an earlier `edit`, `create`, `save_note`, `create_note`, `rename_note`,
/// `delete_note` or `edit_frontmatter` wrote or removed, from its result's `undo`.
#[tauri::command]
async fn undo(live: State<'_, Live>, undo: Undo) -> Result<(), EditError> {
    live.with(|ws| lode_engine::edit::undo(ws, &undo))
        .unwrap_or_else(|why| Err(EditError::Io { why }))
}

/// What happened to the notes: each day's counts, and when each note was last changed and
/// opened.
#[tauri::command]
async fn history(live: State<'_, Live>) -> Result<Activity, String> {
    live.with(|ws| history::activity(ws))
}

/// Writes what the workspace's git history says happened to its notes, for `history` to read.
#[tauri::command]
async fn history_backfill(live: State<'_, Live>) -> Result<backfill::Backfilled, String> {
    let root = live.with(|ws| ws.root().to_path_buf())?;
    backfill::run(&root).map_err(|e| e.to_string())
}

/// The note at `path` was opened in the app.
#[tauri::command]
async fn opened(live: State<'_, Live>, path: RelPath) -> Result<(), String> {
    live.with(|ws| history::opened(ws, &path))?
}

/// The next `count` days, with their times, a task repeating by `rule` at `times` happens on
/// after `from`, up to `until`; `Err` says why lode can't follow the rule.
#[tauri::command]
async fn preview_repeat(
    rule: String,
    times: Vec<Slot>,
    from: Day,
    until: Option<Day>,
    count: usize,
) -> Result<lode_engine::recur::Preview, String> {
    lode_engine::recur::preview(&rule, &times, from, until, count)
}

/// `text` as a day, read as lode reads every day it is given (`Day::parse`); `Err` says why it
/// isn't one.
#[tauri::command]
async fn read_day(text: String) -> Result<Day, String> {
    Day::parse(&text)
}

/// What an editor marks in a note's `text`, which needn't be saved, or in any mine.
#[tauri::command]
async fn marks(text: String) -> Result<Vec<Mark>, String> {
    tauri::async_runtime::spawn_blocking(move || lode_engine::marks(&text))
        .await
        .map_err(|e| format!("Can't mark the note's text: {e}"))
}

#[tauri::command]
async fn open_in_obsidian(
    app: AppHandle,
    live: State<'_, Live>,
    path: RelPath,
) -> Result<(), String> {
    let vault = live.with(|ws| folder_name(ws.root()))?;
    app.opener()
        .open_url(obsidian_url(&vault, &path), None::<&str>)
        .map_err(|e| e.to_string())
}

/// Opens a link out of the workspace in the browser or the mail app. A note can hold a link of
/// any kind; only web and mail links are opened.
#[tauri::command]
async fn open_url(app: AppHandle, url: String) -> Result<(), String> {
    if !web_or_mail(&url) {
        return Err(format!("lode opens web and mail links only, not {url}"));
    }
    app.opener()
        .open_url(url, None::<&str>)
        .map_err(|e| e.to_string())
}

fn web_or_mail(url: &str) -> bool {
    let scheme = url.split_once(':').map(|(s, _)| s.to_ascii_lowercase());
    matches!(scheme.as_deref(), Some("http" | "https" | "mailto"))
}

/// Opens the file with whatever the system opens that kind of file with, in a terminal when
/// that app needs one.
#[tauri::command]
async fn open_in_editor(
    app: AppHandle,
    live: State<'_, Live>,
    path: RelPath,
) -> Result<(), String> {
    let file = live.with(|ws| path.to_fs(ws.root()))?;
    open_file_in_editor(&app, &file)
}

fn open_file_in_editor(app: &AppHandle, file: &Path) -> Result<(), String> {
    if let Some(mut command) = editor::terminal_command(file)? {
        let mut child = command.spawn().map_err(|e| e.to_string())?;
        std::thread::spawn(move || child.wait());
        return Ok(());
    }
    app.opener()
        .open_path(file.to_string_lossy(), None::<&str>)
        .map_err(|e| e.to_string())
}

fn note_page(ws: &Workspace, path: &RelPath) -> Option<NotePage> {
    let note = ws.note(path)?.clone();
    Some(NotePage {
        note,
        frontmatter_tags: ws.frontmatter_tags(path),
        number_texts: ws.number_texts(path),
        backlinks: ws.backlinks(path),
        linked: ws.linked_from(path),
    })
}

/// RFC 3986's unreserved characters stay; everything else is percent-encoded.
const COMPONENT: &AsciiSet = &NON_ALPHANUMERIC
    .remove(b'-')
    .remove(b'_')
    .remove(b'.')
    .remove(b'~');

fn obsidian_url(vault: &str, file: &RelPath) -> String {
    let vault = utf8_percent_encode(vault, COMPONENT);
    let file = utf8_percent_encode(file.as_str(), COMPONENT);
    format!("obsidian://open?vault={vault}&file={file}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn obsidian_opens_the_note_in_the_vault_named_after_the_folder() {
        let file = RelPath::new("Volcanoes/Kīlauea & co.md").unwrap();
        assert_eq!(
            obsidian_url("My notes", &file),
            "obsidian://open?vault=My%20notes&file=Volcanoes%2FK%C4%ABlauea%20%26%20co.md"
        );
    }

    #[test]
    fn a_note_opens_web_and_mail_links_only() {
        for url in ["https://a.org", "HTTP://a.org", "mailto:me@a.org"] {
            assert!(web_or_mail(url), "{url}");
        }
        for url in ["file:///etc", "obsidian://x", "javascript:x", "x"] {
            assert!(!web_or_mail(url), "{url}");
        }
    }
}
