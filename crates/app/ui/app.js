// The window: the state the views draw from, read again from the engine whenever it may have
// changed; the view on screen and the row picked in it; opening a folder; the keys, a view's own
// (its `keys`) before the window's.

import { ACTIONS, act, settleRewrite } from "./actions.js";
import * as api from "./api.js";
import { dialogOpen } from "./dialogs.js";
import { combo, dismissNotices, dismissWarnings, emptyState, h, icon, mono, plural, toast } from "./dom.js";
import { failed, tally, titleOf, today } from "./items.js";
import * as agenda from "./views/agenda.js";
import * as day from "./views/day.js";
import * as notes from "./views/notes.js";
import * as query from "./views/query.js";

const VIEWS = { agenda, day, notes, query };
const $ = (id) => document.getElementById(id);

/** Every open task: what the agenda and the sidebar show, and where the Query view starts. */
export const FIRST_QUERY = { kind: "task", done: false };

/** Every cancelled task: each stays in its note, out of the open lists, and is found here. */
export const CANCELLED = { kind: "task", state: "cancelled" };

const START = () => ({
  view: "agenda",
  back: null,
  sections: new Map(),
  started: [],
  showUnstarted: false,
  date: null,
  day: null,
  search: "",
  list: [],
  matches: [],
  hits: [],
  page: null,
  inNote: false,
  q: { ...FIRST_QUERY },
  found: [],
  sort: { key: "due", dir: 1 },
  allRows: false,
  sel: {},
  undo: null,
  rewrite: null,
  flash: null,
});

/**
 * What the views draw: the open workspace (`Opened`, live.rs), its `Summary`, its open tasks and
 * those of them that have `started`, read on every refresh, and the rest, each view's own: the
 * Day view's `date` (null: today) and the `day` it read.
 */
export const S = { ws: null, summary: null, open: [], ...START() };

let reading = null;
let again = false;
let heldUntil = 0;

/** Keeps the view from being drawn again for `ms`, while a row animates out. */
export function hold(ms) {
  heldUntil = Math.max(heldUntil, Date.now() + ms);
}

const sleep = (ms) => new Promise((done) => setTimeout(done, ms));

/** Reads what the view shows from the engine and draws it. Calls meanwhile make one more pass. */
export function refresh() {
  if (!S.ws) return Promise.resolve();
  again = true;
  reading ??= (async () => {
    try {
      while (again) {
        again = false;
        await load();
        if (again) continue;
        await sleep(heldUntil - Date.now());
        if (!again) render();
      }
    } catch (error) {
      failed(error);
    } finally {
      reading = null;
    }
  })();
  return reading;
}

async function load() {
  const [summary, open, started] = await Promise.all([
    api.summary(),
    api.query(FIRST_QUERY),
    api.query({ ...FIRST_QUERY, started: today() }),
    VIEWS[S.view].load(),
  ]);
  S.summary = summary;
  S.open = open;
  S.started = started;
}

const SCROLLERS = ".scroll, .nrows, .note";
/** As long as the flash animation in style.css. */
const FLASH_MS = 1200;

/** Marks the row of `key` for a moment, across the redraws in between. */
export function flash(key) {
  S.flash = { key, at: performance.now() };
}

/** Draws the view from `S`, keeping the field typed in and where each list was scrolled to. */
export function render() {
  if (!S.summary) return;
  shell();
  const main = $("main");
  const typing = main.contains(document.activeElement) ? document.activeElement : null;
  const caret = typing?.id ? [typing.id, typing.selectionStart, typing.selectionEnd] : null;
  const scrolled = main.dataset.view === S.view ? [...main.querySelectorAll(SCROLLERS)].map((el) => el.scrollTop) : [];
  if (main.dataset.view && main.dataset.view !== S.view) dismissNotices();
  main.dataset.view = S.view;
  main.replaceChildren();
  VIEWS[S.view].draw(main);
  main.querySelectorAll(SCROLLERS).forEach((el, i) => (el.scrollTop = scrolled[i] ?? 0));
  const field = caret && $(caret[0]);
  if (field) {
    field.focus();
    if (caret[1] != null) field.setSelectionRange(caret[1], caret[2]);
  }
  paintSel();
  const since = performance.now() - (S.flash?.at ?? -Infinity);
  const row = since < FLASH_MS && rowOf(S.flash.key);
  if (row) {
    row.style.setProperty("animation-delay", `${-since}ms`);
    row.classList.add("flash");
  }
  if (S.rewrite && !$("rewrite")) settleRewrite();
}

function shell() {
  const { ws, summary } = S;
  $("ws-name").textContent = ws.name;
  $("ws-path").textContent = ws.root;
  $("ws").title = `${ws.root}\nOpen another folder`;
  for (const button of document.querySelectorAll("#nav button"))
    button.setAttribute("aria-current", button.dataset.view === S.view ? "page" : "false");
  const { overdue: late, today: due } = tally(S.open);
  const badge = document.querySelector('[data-count="agenda"]');
  badge.textContent = late + due ? String(late + due) : "";
  badge.classList.toggle("alert", late > 0);
  badge.title = `${late} overdue, ${due} today`;
  document.querySelector('[data-count="notes"]').textContent = summary.notes ? summary.notes.toLocaleString() : "";
  document.querySelector("#watch .dot").classList.toggle("off", Boolean(ws.unwatched));
  $("watch").title = ws.unwatched ?? "";
  $("watch-text").textContent = ws.unwatched
    ? "Not watching for changes"
    : summary.notes
      ? `Watching · ${plural(summary.notes, "note")}, ${plural(summary.tasks, "task")}`
      : "Watching · no notes";
}

/**
 * The rows the keys move through in each part of the window, in order. Each has its own `key`; a
 * row of a task also names it as `item`, which several rows can share (a task's times in Day).
 */
const ZONES = {
  agenda: "#main .agenda .row",
  day: "#main .dayview :is(.block, .row)",
  notes: "#nrows .nrow",
  task: "#note .page li[data-key]",
  query: "#main .results tbody tr",
};

const zone = () => (S.view !== "notes" ? S.view : S.inNote ? "task" : "notes");
const rowsIn = (name) => [...document.querySelectorAll(ZONES[name])];
export const picked = () => document.querySelector(`${ZONES[zone()]}.selected`);

/** The row of the task `id`: the picked one when it is that task's, else the first. */
export function rowOf(id) {
  const mine = picked();
  return mine?.dataset.item === id ? mine : document.querySelector(`#main [data-key][data-item="${CSS.escape(id)}"]`);
}

/** Keeps a zone's pick on its row among `keys`, or when that row is gone, on the row now in its place. */
export function keep(name, keys) {
  const was = S.sel[name];
  const found = keys.indexOf(was?.key);
  const at = found >= 0 ? found : Math.max(0, Math.min(was?.at ?? 0, keys.length - 1));
  S.sel[name] = { key: keys[at], at };
}

/** Moves each zone's pick from `from` to `to`, when a change gave its item a new id. */
export function renamed(from, to) {
  for (const sel of Object.values(S.sel)) if (sel?.key === from) sel.key = to;
}

/** Marks the picked row of each zone on screen; in Notes, the note's tasks only once stepped into. */
export function paintSel() {
  $("notes")?.classList.toggle("has-note", S.inNote);
  for (const name of Object.keys(ZONES)) {
    const rows = rowsIn(name);
    const keys = rows.map((row) => row.dataset.key);
    if (!keys.length) continue;
    keep(name, keys);
    const shown = name !== "task" || S.inNote;
    for (const row of rows) row.classList.toggle("selected", shown && row.dataset.key === S.sel[name].key);
  }
}

function pick(name, key) {
  const moved = S.sel[name]?.key !== key;
  S.sel[name] = { key };
  paintSel();
  if (name === "notes" && moved) notes.showPage();
}

/** Where the list and the note can't stand side by side, picking a note shows it instead. */
const narrow = matchMedia("(max-width: 720px)");

/** Picks the row clicked. */
export function select(row) {
  const name = Object.keys(ZONES).find((z) => row.matches(ZONES[z]));
  if (!name) return;
  if (name === "task") S.inNote = true;
  if (name === "notes") S.inNote = narrow.matches;
  pick(name, row.dataset.key);
}

function move(by) {
  const name = zone();
  const rows = rowsIn(name);
  const at = rows.findIndex((row) => row.classList.contains("selected"));
  const row = rows[Math.max(0, Math.min(rows.length - 1, at + by))];
  if (!row) return;
  pick(name, row.dataset.key);
  row.scrollIntoView({ block: "nearest" });
}

export function go(view) {
  S.view = view;
  S.back = null;
  S.inNote = false;
  return refresh();
}

export const back = () => go(S.back);

/** Shows the note in Notes, with a way back to the view it was opened from. */
export function openNote(path) {
  if (S.view !== "notes") S.back = S.view;
  S.view = "notes";
  S.inNote = false;
  if (!notes.rows().some((row) => row.key === path)) S.search = "";
  S.sel.notes = { key: path };
  return refresh().then(() => picked()?.scrollIntoView({ block: "nearest" }));
}

/** Opens a file a link leads to: a note in Notes, anything else with the system's app for it. */
export async function openPath(path) {
  if (await api.note(path).catch(() => null)) return openNote(path);
  api.openInEditor(path).catch(failed);
}

/** The items the query `q` finds, in Query. */
export function showQuery(q) {
  S.q = { ...q };
  S.allRows = false;
  S.sel.query = undefined;
  return go("query");
}

/** Every task with the tag, in Query. */
export const queryTag = (tag) => showQuery({ kind: "task", tag });

const OUTSIDE = { obsidian: [api.openInObsidian, "Obsidian"], editor: [api.openInEditor, "your editor"] };

/** Opens the note on screen, or the picked row's, in Obsidian or the editor. */
export function external(where) {
  const path = S.view === "notes" ? S.page?.note.path : picked()?.dataset.path;
  if (!path) return;
  const [open, app] = OUTSIDE[where];
  const opening = () => toast({ glyph: "out", title: `Opening “${titleOf(path)}” in ${app}`, detail: mono(path), timeout: 3500 });
  open(path).then(opening, failed);
}

export const emptyWorkspace = () =>
  emptyState(
    "inbox",
    "No notes in this folder yet",
    `lode reads every .md file in ${S.ws.root} and its subfolders (hidden folders like .obsidian are skipped). Write a note in Obsidian or any editor and it shows up here at once.`,
    h("button", { class: "btn", type: "button", onclick: () => askForFolder(S.ws.root) }, icon("folder", "sm"), "Choose another folder"),
  );

function askForFolder(path = "", why = "") {
  $("firstrun").hidden = false;
  $("fr-cancel").hidden = !S.ws;
  $("fr-err").replaceChildren(...(why ? [icon("alert", "sm"), why] : []));
  const input = $("fr-path");
  input.value = path;
  input.setAttribute("aria-invalid", String(Boolean(why)));
  input.focus();
  input.select();
}

const closeFirstRun = () => ($("firstrun").hidden = true);

async function openFolder(path) {
  try {
    const ws = await api.openWorkspace(path);
    Object.assign(S, START(), { ws });
    closeFirstRun();
    dismissWarnings();
    $("app").hidden = false;
    await refresh();
  } catch (error) {
    askForFolder(path, api.problem(error));
  }
}

function enter() {
  if (S.view !== "notes") {
    const path = picked()?.dataset.path;
    if (path) openNote(path);
  } else if (!S.inNote && S.page && (rowsIn("task").length || narrow.matches)) {
    S.inNote = true;
    S.sel.task = undefined;
    paintSel();
    picked()?.scrollIntoView({ block: "nearest" });
  }
}

function escape() {
  dismissWarnings();
  if (S.view !== "notes") return;
  if (S.inNote) {
    S.inNote = false;
    paintSel();
  } else if (S.back) back();
}

function find() {
  if (S.view === "query") return $("q-text")?.focus();
  go("notes").then(() => $("search")?.focus());
}

let gTimer = 0;

/** After `g`, the next key picks a view. */
function gPending(on) {
  clearTimeout(gTimer);
  $("gpending").hidden = !on;
  if (on) gTimer = setTimeout(gPending, 1500, false);
}

const KEYS = {
  g: () => gPending(true),
  "?": () => ($("keys").hidden = false),
  "/": find,
  j: () => move(1),
  ArrowDown: () => move(1),
  k: () => move(-1),
  ArrowUp: () => move(-1),
  o: () => external("obsidian"),
  e: () => external("editor"),
  Enter: enter,
  Escape: escape,
  ...Object.fromEntries(Object.entries(ACTIONS).flatMap(([name, action]) => action.keys.map((key) => [key, () => act(name)]))),
};

/** A key as `KEYS` names it: `Alt+` first, and `Shift+` too when the key isn't a character. */
const keyName = (e) => `${e.altKey ? "Alt+" : ""}${e.shiftKey && e.key.length > 1 ? "Shift+" : ""}${e.key}`;

function onKey(e) {
  if (e.ctrlKey || e.metaKey || dialogOpen()) return;
  if (!$("keys").hidden) {
    if (e.key === "Escape" || e.key === "?") {
      e.preventDefault();
      $("keys").hidden = true;
    }
    return;
  }
  if (!$("firstrun").hidden) {
    if (e.key === "Escape" && S.ws) closeFirstRun();
    return;
  }
  if (e.target.matches("input, select, textarea")) return inField(e);
  if (!$("gpending").hidden) {
    gPending(false);
    const view = { a: "agenda", d: "day", n: "notes", q: "query" }[e.key];
    if (view) {
      e.preventDefault();
      go(view);
    }
    return;
  }
  if ((e.key === " " || e.key === "Enter") && e.target.closest("button")) return;
  const run = VIEWS[S.view].keys?.[keyName(e)] ?? KEYS[keyName(e)];
  if (run) {
    e.preventDefault();
    run();
  }
}

/** In a field, keys type; Escape clears the search, then leaves. */
function inField(e) {
  const field = e.target;
  if (e.key === "Escape") {
    e.preventDefault();
    if (field.id === "search" && field.value) {
      field.value = "";
      S.search = "";
      refresh();
    } else field.blur();
  } else if (field.id === "search" && (e.key === "Enter" || e.key === "ArrowDown")) {
    e.preventDefault();
    field.blur();
    if (e.key === "Enter") enter();
  }
}

async function start() {
  document.addEventListener("keydown", onKey);
  window.addEventListener("focus", () => refresh());
  api.onChanged(() => refresh());
  api.onDrag({
    enter: () => ($("drop").hidden = false),
    leave: () => ($("drop").hidden = true),
    drop(paths) {
      $("drop").hidden = true;
      if (paths.length === 1) openFolder(paths[0]);
      else toast({ kind: "warn", glyph: "alert", title: "Drop one folder at a time", timeout: 4000 });
    },
  });
  $("fr-form").addEventListener("submit", (e) => {
    e.preventDefault();
    const path = $("fr-path").value.trim();
    if (path) openFolder(path);
    else askForFolder("", "Type the path of the folder your notes are in.");
  });
  $("fr-cancel").addEventListener("click", closeFirstRun);
  $("ws").addEventListener("click", () => askForFolder(S.ws.root));
  for (const button of document.querySelectorAll("#nav button")) button.addEventListener("click", () => go(button.dataset.view));
  $("new-task").addEventListener("click", () => act("new"));
  $("task-keys").replaceChildren(...Object.values(ACTIONS).flatMap((action) => [h("dt", {}, combo(action.keys[0])), h("dd", { text: action.label })]));
  $("keys-open").addEventListener("click", () => ($("keys").hidden = false));
  $("keys-close").addEventListener("click", () => ($("keys").hidden = true));
  $("keys").addEventListener("click", (e) => {
    if (e.target === $("keys")) $("keys").hidden = true;
  });
  // A click on a button leaves the keys with the list, so Enter and Space don't press it again.
  $("app").addEventListener("mousedown", (e) => {
    if (e.target.closest("button")) e.preventDefault();
  });

  const path = await api.startup();
  if (!path) return askForFolder();
  $("app").hidden = false;
  $("main").replaceChildren(h("p", { class: "pick", text: `Opening ${path}…` }));
  await openFolder(path);
}

start().catch(failed);
