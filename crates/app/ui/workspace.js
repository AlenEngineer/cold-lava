// The open workspace as the UI knows it: what opening it said, and every note's line in the
// notes list, by path. Views read titles and statuses here instead of asking each time.

import * as api from "./api.js";

export const ws = {
  root: "",
  name: "",
  settings: { statuses: [] },
  unwatched: null,
  notes: new Map(),
};

/** Asks for everything on screen to be read again (`app.js` listens). */
export const reread = new EventTarget();
export const stale = () => reread.dispatchEvent(new Event("stale"));

export function opened(info) {
  Object.assign(ws, info, { notes: new Map() });
}

export async function loadNotes() {
  ws.notes = new Map((await api.notes()).map((row) => [row.path, row]));
}

export const isNote = (path) => ws.notes.has(path);
export const titleOf = (path) => ws.notes.get(path)?.title ?? path.split("/").pop();
export const statusOf = (symbol) => ws.settings.statuses.find((s) => s.symbol === symbol);
