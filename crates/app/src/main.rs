//! lode's desktop app: one window onto one workspace. Every read and write goes through the
//! engine; the UI in `ui/` calls the commands below.

mod editor;
mod live;
mod prefs;

use base64::prelude::{BASE64_STANDARD, Engine as _};
use live::{Live, Opened, folder_name, title};
use lode_engine::agenda::Agenda;
use lode_engine::settings::MineSettings;
use lode_engine::when::{When, Writes};
use lode_engine::{
    Activity, CreateRequest, Day, EditError, EditRequest, EditResult, Hit, InboxNote, Item, ItemId,
    Link, Note, Query, RelPath, Rendered, Slot, Summary, Undo, Workspace, backfill, history, mine,
    search_key,
};
use percent_encoding::{AsciiSet, NON_ALPHANUMERIC, utf8_percent_encode};
use prefs::{AppSettings, AppSettingsView};
use serde::Serialize;
use std::collections::BTreeMap;
use std::fs::File;
use std::io::{self, ErrorKind, Read};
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
            links,
            ambiguous,
            search,
            note,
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
    named.or_else(|| last_opened(&app))
}

/// Opens the mine the folder `path` is in, or says why lode opens nothing there.
#[tauri::command]
async fn open_workspace(
    app: AppHandle,
    live: State<'_, Live>,
    path: String,
) -> Result<Opened, String> {
    let root = mine::find(&folder(&app, &path)?).map_err(|e| e.to_string())?;
    open_root(&app, &live, &root)
}

/// Creates a new mine at `path` (creating any missing folders, or initializing an existing plain
/// folder) and opens it. Refuses if `path` is inside an existing mine or Obsidian vault.
#[tauri::command]
async fn create_mine(
    app: AppHandle,
    live: State<'_, Live>,
    path: String,
) -> Result<Opened, String> {
    let target = prefs::expand_tilde(&app, &path)?;
    let root = mine::init(&target)?;
    open_root(&app, &live, &root)
}

fn open_root(app: &AppHandle, live: &State<'_, Live>, root: &Path) -> Result<Opened, String> {
    let mut opened = live.open(app, root)?;
    opened.unremembered = remember(app, root).err();
    // The recent mines list is a convenience, so failing to record one doesn't stop the mine
    // opening. An unreadable settings file, the failure a person can do something about, is said
    // where they'd fix it: the Settings panel shows why (`AppSettingsView::unreadable`).
    let _ = prefs::record_recent(app, root);
    title(app, Some(&opened.name));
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
async fn app_settings(app: AppHandle) -> Result<AppSettingsView, String> {
    prefs::load(&app)
}

#[tauri::command]
async fn save_app_settings(
    app: AppHandle,
    settings: AppSettings,
) -> Result<AppSettingsView, String> {
    prefs::save(&app, settings)
}

/// The open mine's `.lode.toml` settings, together with what today's inbox resolves to (or why
/// lode refuses it) and the file's path on disk.
#[derive(Serialize)]
struct MineSettingsView {
    inbox: Option<String>,
    date: Option<String>,
    resolved_inbox: Option<InboxNote>,
    refusing: Option<String>,
    file_path: String,
}

fn read_mine_settings(app: &AppHandle, ws: &Workspace) -> Result<MineSettingsView, String> {
    let today = Day::today()?;
    let raw = ws.settings().raw();
    let resolved_inbox = ws.settings().inbox_on(today).ok();
    Ok(MineSettingsView {
        inbox: raw.inbox.clone(),
        date: raw.date.clone(),
        resolved_inbox,
        refusing: ws.settings().refusing().map(str::to_owned),
        file_path: prefs::tilde(app, &ws.root().join(mine::LODE_TOML)),
    })
}

#[tauri::command]
async fn mine_settings(app: AppHandle, live: State<'_, Live>) -> Result<MineSettingsView, String> {
    live.with(|ws| read_mine_settings(&app, ws))?
}

#[tauri::command]
async fn preview_mine_settings(
    inbox: Option<String>,
    date: Option<String>,
    today: Day,
) -> Result<InboxNote, String> {
    lode_engine::settings::preview(inbox.as_deref(), date.as_deref(), today)
}

#[tauri::command]
async fn save_mine_settings(
    app: AppHandle,
    live: State<'_, Live>,
    was: MineSettings,
    settings: MineSettings,
) -> Result<MineSettingsView, String> {
    live.with(|ws| {
        ws.save_settings(&was, settings)?;
        read_mine_settings(&app, ws)
    })?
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

/// One line of the notes list.
#[derive(Serialize)]
struct NoteRow {
    path: RelPath,
    title: String,
    folder: Option<String>,
    tags: Vec<String>,
    /// Tasks not done yet.
    open: usize,
}

/// Every note, or those whose path and tags hold each word of `search`, folded.
#[tauri::command]
async fn notes(live: State<'_, Live>, search: Option<String>) -> Result<Vec<NoteRow>, String> {
    let words = search_key(search.as_deref().unwrap_or_default());
    let words: Vec<&str> = words.split_whitespace().collect();
    live.with(|ws| note_rows(ws, &words))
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

#[derive(Serialize)]
struct NotePage {
    note: Note,
    /// The note each link to this one is in, and the link.
    backlinks: Vec<(RelPath, Link)>,
}

/// `None` when there's no note at `path`, or not any more.
#[tauri::command]
async fn note(live: State<'_, Live>, path: RelPath) -> Result<Option<NotePage>, String> {
    live.with(|ws| note_page(ws, &path))
}

/// The note at `path` as a page to read; `None` when there's no note there, or not any more.
#[tauri::command]
async fn render(live: State<'_, Live>, path: RelPath) -> Result<Option<Rendered>, String> {
    live.with(|ws| lode_engine::render::note(ws, &path))
}

/// The biggest image a page shows: each goes to the page whole, as a `data:` URL.
const IMAGE_LIMIT: u64 = 16 << 20;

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

/// The bytes of a plain file, not a symlink, of at most `IMAGE_LIMIT`.
fn read_image(file: &Path) -> io::Result<Vec<u8>> {
    if !std::fs::symlink_metadata(file)?.is_file() {
        return Err(io::Error::other("it isn't a plain file"));
    }
    let mut bytes = Vec::new();
    let mut limited = File::open(file)?.take(IMAGE_LIMIT + 1);
    limited.read_to_end(&mut bytes)?;
    if bytes.len() as u64 > IMAGE_LIMIT {
        let most = IMAGE_LIMIT >> 20;
        return Err(io::Error::other(format!("it's over {most} MB")));
    }
    Ok(bytes)
}

#[tauri::command]
async fn query(live: State<'_, Live>, q: Query) -> Result<Vec<Item>, String> {
    live.with(|ws| lode_engine::query::run(ws, &q))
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
async fn agenda(live: State<'_, Live>, q: Query, today: Day) -> Result<Agenda, String> {
    live.with(|ws| lode_engine::agenda::agenda(ws, &q, today))
}

#[tauri::command]
async fn edit(live: State<'_, Live>, req: EditRequest) -> Result<EditResult, EditError> {
    let today = Day::today().map_err(|why| EditError::Refused { why })?;
    live.with(|ws| lode_engine::edit::apply(ws, &req, today))
        .unwrap_or_else(|why| Err(EditError::Io { why }))
}

#[tauri::command]
async fn create(live: State<'_, Live>, req: CreateRequest) -> Result<EditResult, EditError> {
    let today = Day::today().map_err(|why| EditError::Refused { why })?;
    live.with(|ws| lode_engine::edit::create(ws, &req, today))
        .unwrap_or_else(|why| Err(EditError::Io { why }))
}

/// Puts back what an earlier `edit` or `create` wrote, from its `EditResult::undo`.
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
/// after `from`; `Err` says why lode can't follow the rule.
#[tauri::command]
async fn preview_repeat(
    rule: String,
    times: Vec<Slot>,
    from: Day,
    count: usize,
) -> Result<Vec<String>, String> {
    lode_engine::recur::preview(&rule, &times, from, count)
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

fn note_rows(ws: &Workspace, words: &[&str]) -> Vec<NoteRow> {
    ws.notes()
        .filter(|note| {
            let key = search_key(&format!("{}\n{}", note.path, note.tags.join("\n")));
            words.iter().all(|word| key.contains(word))
        })
        .map(|note| NoteRow {
            path: note.path.clone(),
            title: note.title.clone(),
            folder: note.path.parent().map(str::to_owned),
            tags: note.tags.clone(),
            open: note
                .items
                .iter()
                .filter(|item| item.done == Some(false))
                .count(),
        })
        .collect()
}

fn note_page(ws: &Workspace, path: &RelPath) -> Option<NotePage> {
    let note = ws.note(path)?.clone();
    Some(NotePage {
        note,
        backlinks: ws.backlinks(path),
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

/// The folder a person named, absolute: `~` is their home, a relative path is from where the
/// app started.
fn folder(app: &AppHandle, typed: &str) -> Result<PathBuf, String> {
    let typed = typed.trim();
    let path = prefs::expand_tilde(app, typed)?;
    let path = std::fs::canonicalize(path).map_err(|e| match e.kind() {
        ErrorKind::NotFound => format!("There's no folder at {typed}."),
        _ => format!("Can't open {typed}: {e}."),
    })?;
    if path.is_dir() {
        Ok(path)
    } else {
        Err(format!(
            "{typed} is a file. Pick the folder your notes are in."
        ))
    }
}

fn last_opened_file(app: &AppHandle) -> Result<PathBuf, String> {
    let dir = app
        .path()
        .app_config_dir()
        .map_err(|e| format!("lode has no settings folder: {e}"))?;
    Ok(dir.join("last-workspace"))
}

/// The folder opened last, when lode can tell. When it can't, the first-run screen asks for a
/// folder, which is what the person sees either way, so the reason isn't kept.
fn last_opened(app: &AppHandle) -> Option<String> {
    let path = std::fs::read_to_string(last_opened_file(app).ok()?).ok()?;
    (!path.is_empty()).then_some(path)
}

/// The app's own settings file, not a workspace file, so a plain write is right here. `Err` says
/// why the next start (and the amane bar, which reads the file) won't know this folder.
fn remember(app: &AppHandle, root: &Path) -> Result<(), String> {
    let file = last_opened_file(app)?;
    let wrote = file
        .parent()
        .map_or(Ok(()), std::fs::create_dir_all)
        .and_then(|()| std::fs::write(&file, root.to_string_lossy().as_bytes()));
    wrote.map_err(|e| {
        format!(
            "Couldn't save {} as the folder to open next time ({}): {e}",
            root.display(),
            file.display()
        )
    })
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
