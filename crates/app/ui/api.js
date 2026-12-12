// The app's commands (crates/app/src/main.rs), each by name. Payloads are lode-engine's types
// as JSON: crates/engine/src/model.rs.

const { invoke } = window.__TAURI__.core;
const { listen } = window.__TAURI__.event;

export const startup = () => invoke("startup");
export const openWorkspace = (path) => invoke("open_workspace", { path });
export const summary = () => invoke("summary");
export const notes = (search) => invoke("notes", { search: search || null });
export const links = () => invoke("links");
export const ambiguous = () => invoke("ambiguous");
export const search = (text) => invoke("search", { text });
export const note = (path) => invoke("note", { path });
export const render = (path) => invoke("render", { path });
export const image = (path) => invoke("image", { path });
export const query = (q) => invoke("query", { q });
export const whenWrites = (item, when) => invoke("when_writes", { item, when });
export const agenda = (q, today) => invoke("agenda", { q, today });
export const edit = (req) => invoke("edit", { req });
export const create = (req) => invoke("create", { req });
export const undo = (undo) => invoke("undo", { undo });
export const previewRepeat = (rule, times, from, count) => invoke("preview_repeat", { rule, times, from, count });
export const openInObsidian = (path) => invoke("open_in_obsidian", { path });
export const openInEditor = (path) => invoke("open_in_editor", { path });
export const openUrl = (url) => invoke("open_url", { url });
export const history = () => invoke("history");
export const opened = (path) => invoke("opened", { path });
export const historyBackfill = () => invoke("history_backfill");

/** Calls `handler` whenever another program changes the workspace. */
export const onChanged = (handler) => listen("workspace-changed", handler);

/** Calls `handler` with why, as `payload`, when the open workspace stops opening and is closed. */
export const onClosed = (handler) => listen("workspace-closed", handler);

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
