// The app's commands (crates/app/src/main.rs), each by name. Payloads are lode-engine's types
// as JSON: crates/engine/src/model.rs. Tauri is reached through its global (`withGlobalTauri`),
// read at call time so importing this module never needs it.

const invoke = (cmd, args) => window.__TAURI__.core.invoke(cmd, args);
const listen = (event, handler) => window.__TAURI__.event.listen(event, handler);

export const startup = () => invoke("startup");
/** Rejects with why no mine opens at `path`: an `Unopened` (mine.rs: `{ unopened, why }`), or words. */
export const openWorkspace = (path) => invoke("open_workspace", { path });
export const createMine = (path) => invoke("create_mine", { path });
export const pickFolder = (title = null, start = null) => invoke("pick_folder", { title, start });
export const appSettings = () => invoke("app_settings");
export const saveAppSettings = (settings) => invoke("save_app_settings", { settings });
export const mineSettings = () => invoke("mine_settings");
/** What `inbox` and `date` would make of `today` if saved (settings.rs `Preview`): `{ path, daily }`, or `{ daily, why }`. */
export const previewMineSettings = (inbox, date, today) => invoke("preview_mine_settings", { inbox, date, today });
/** `was`: the `inbox` and `date` the person was shown, so a change another program made since is refused. */
export const saveMineSettings = (was, settings) => invoke("save_mine_settings", { was, settings });
export const openMineConfig = () => invoke("open_mine_config");
export const summary = () => invoke("summary");
/** The notes list, or the notes `search` finds (model.rs `NoteRow`); each has its `link` only when `links` asks for it. */
export const notes = (search, links = false) => invoke("notes", { search: search || null, links });
/** The mine's tags that start with `prefix`, or all of them, each `{ tag, notes }`, and `exact` on the one `prefix` is in full (model.rs `TagCount`). */
export const tags = (prefix) => invoke("tags", { prefix: prefix || null });
export const links = () => invoke("links");
export const ambiguous = () => invoke("ambiguous");
export const search = (text) => invoke("search", { text });
/** Where a task can go, as places.rs lists them for a `PlacesRequest` (model.rs): `{ places, more }`. */
export const places = (request) => invoke("places", { request });
export const note = (path) => invoke("note", { path });
/** The note's whole text as it is on disk: `{ path, title, text, eol }`, `eol` the ending its new lines get; and, given the text an editor held as `was` when the note has another now, `follow`, where its caret goes (model.rs `Follow`). */
export const readNote = (path, was = null) => invoke("read_note", { path, was });
/** Writes `text` over the note while it still holds `expected`: `{ path, undo }`, or rejects with an `EditError` (model.rs). */
export const saveNote = (path, expected, text) => invoke("save_note", { path, expected, text });
/** Makes an empty note at `path` as typed, `.md` added when missing, and never over a file that is there: `{ path, undo }`, or rejects with an `EditError`. */
export const createNote = (path) => invoke("create_note", { path });
/** Takes the note at `from` to the path `to`, as typed, `.md` added when missing: `{ path, undo }`, `undo.files` empty when it was there already, or rejects with an `EditError`. */
export const renameNote = (from, to) => invoke("rename_note", { from, to });
/** Removes the note at `path`: `{ path, undo }`, or rejects with an `EditError`. */
export const deleteNote = (path) => invoke("delete_note", { path });
/** Makes `change` (model.rs `PropChange`) to the note's frontmatter while the note is still at `rev`: `{ path, undo, name }`, `name` the tag or property as the note has it and `undo.files` empty when it said so already (model.rs `FrontmatterSaved`), or rejects with an `EditError`. */
export const editFrontmatter = (path, rev, change) => invoke("edit_frontmatter", { path, rev, change });
/** Puts an image, `data` in base64, in the folder of `note`: `{ path, embed }`, `embed` what shows it there (model.rs `ImageSaved`), or rejects with an `EditError`. */
export const addImage = (note, name, mime, data) => invoke("add_image", { note, name, mime, data });
/** `addImage` for the file at the path `file`, dropped on the window; null when it is a folder. */
export const addImageFile = (note, file) => invoke("add_image_file", { note, file });
/** The day a new task with the days of `when`, added under the task `item`, waits until for the tasks above it (query.rs `starts_under`), or null. */
export const startsUnder = (path, item, when) => invoke("starts_under", { path, item, when });
export const render = (path) => invoke("render", { path });
export const image = (path) => invoke("image", { path });
export const query = (q) => invoke("query", { q });
export const whenWrites = (item, when) => invoke("when_writes", { item, when });
export const agenda = (q, today) => invoke("agenda", { q, today });
export const edit = (req) => invoke("edit", { req });
export const create = (req) => invoke("create", { req });
export const undo = (undo) => invoke("undo", { undo });
export const previewRepeat = (rule, times, from, until, count) => invoke("preview_repeat", { rule, times, from, until, count });
/** `text` as a day, read as the engine reads every day it is given (model.rs `Day::parse`); rejects with why it isn't one. */
export const readDay = (text) => invoke("read_day", { text });
/** What an editor marks in a note's text (model.rs `Mark`): each `{ from, to, kind }`, and a wikilink's `target_end`, its places as JavaScript counts them. */
export const marks = (text) => invoke("marks", { text });
export const openInObsidian = (path) => invoke("open_in_obsidian", { path });
export const openInEditor = (path) => invoke("open_in_editor", { path });
export const openUrl = (url) => invoke("open_url", { url });
export const history = () => invoke("history");
export const opened = (path) => invoke("opened", { path });
export const historyBackfill = () => invoke("history_backfill");

/** Calls `handler` whenever another program changes the workspace. */
export const onChanged = (handler) => listen("workspace-changed", handler);

/** Calls `handler` with why, an `Unopened` as `payload` (mine.rs: `{ unopened, why }`), when the open workspace stops opening and is closed. */
export const onClosed = (handler) => listen("workspace-closed", handler);

/** Calls `handler` when the window is asked to close; it closes unless `handler` calls the event's `preventDefault()`. */
export const onCloseRequested = (handler) => window.__TAURI__?.window?.getCurrentWindow?.().onCloseRequested(handler);

/** Closes the window without asking. */
export const destroyWindow = async () => window.__TAURI__?.window?.getCurrentWindow?.().destroy();

/** Files dragged over the window: `enter`, `leave`, and `drop` with their paths. */
export function onDrag({ enter, leave, drop }) {
  listen("tauri://drag-enter", enter);
  listen("tauri://drag-leave", leave);
  listen("tauri://drag-drop", (e) => drop(e.payload.paths ?? []));
}

/** What went wrong, in words, from a rejected command. */
export function problem(error) {
  if (typeof error === "string") return error;
  return error?.why ?? error?.what ?? error?.message ?? String(error);
}
