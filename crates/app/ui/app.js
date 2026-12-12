// The window: the state the views draw from, read again from the engine whenever it may have
// changed; the view on screen and the row picked in it; opening a folder; the keys, a view's own
// (its `keys`) before the window's.

import { ACTIONS, act, noRedo, settleRewrite } from "./actions.js";
import * as api from "./api.js";
import { dialogOpen } from "./dialogs.js";
import { combo, dismissNotices, dismissWarnings, emptyState, h, icon, mono, plural, sentence, toast } from "./dom.js";
import { failed, tasksOf, titleOf, today } from "./items.js";
import * as agenda from "./views/agenda.js";
import * as day from "./views/day.js";
import * as history from "./views/history.js";
import * as map from "./views/map.js";
import * as notes from "./views/notes.js";
import * as query from "./views/query.js";

const VIEWS = { agenda, day, notes, query, history, map };
const $ = (id) => document.getElementById(id);

/** Every open task: what the agenda and the sidebar show, and where the Query view starts. */
export const FIRST_QUERY = { kind: "task", done: false };

/** Every cancelled task: each stays in its note, out of the open lists, and is found here. */
export const CANCELLED = { kind: "task", state: "cancelled" };

const START = () => ({
  view: "agenda",
  back: null,
  sections: new Map(),
  /** The open tasks in the agenda's groups (agenda.rs), and `open`, all of them in its order. */
  agenda: null,
  open: [],
  showUnstarted: false,
  date: null,
  day: null,
  search: "",
  list: [],
  matches: [],
  hits: [],
  /** Each link that leads to no file because two or more have its name (`Workspace::ambiguous`), as [note, link]. */
  ambiguous: [],
  page: null,
  inNote: false,
  q: { ...FIRST_QUERY },
  found: [],
  /** The open tasks among `found`, as an agenda: what Query counts by the agenda's groups. */
  foundAgenda: null,
  sort: { key: "due", dir: 1 },
  /** The long lists shown whole, by `someOf` key. */
  allRows: new Set(),
  sel: {},
  undos: [],
  past: [],
  future: [],
  rewrite: null,
  flash: null,
  history: null,
  histDay: null,
  quietAll: false,
  backfilled: false,
  graph: null,
  /** What lode refuses while it can't follow a setting, as the summary last said it, and the warnings saying so. */
  refusing: { said: "", warnings: [] },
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
      // A read cut short by the mine closing says nothing: the first-run screen says why.
      if (S.ws) failed(error);
    } finally {
      reading = null;
    }
  })();
  return reading;
}

async function load() {
  const [summary, agenda] = await Promise.all([api.summary(), api.agenda(FIRST_QUERY, today()), VIEWS[S.view].load()]);
  if (!S.ws) return;
  warn(summary.refusing ?? []);
  S.summary = summary;
  S.agenda = agenda;
  S.open = tasksOf(agenda);
}

/** Warns when lode starts refusing something because it can't follow a setting, and takes the warning back once it stops. */
function warn(refusing) {
  const said = refusing.join("\n");
  if (said === S.refusing.said) return;
  for (const warning of S.refusing.warnings) warning.remove();
  const warnings = refusing.map((why) => toast({ kind: "warn", glyph: "alert", title: "Can't follow a setting", detail: sentence(why) }));
  S.refusing = { said, warnings };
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
  const { overdue: late, today: due } = S.agenda.tally;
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
  history: "#main .history .qrow",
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

const ROWS = Object.values(ZONES).join(", ");

/**
 * Marks the picked row of each zone on screen; in Notes, the note's tasks only once stepped into.
 * The picked row of the zone the keys move in holds the focus, so assistive tech reads the row a
 * key acts on. A field, a dialog or another control keeps the focus it has.
 */
export function paintSel() {
  $("notes")?.classList.toggle("has-note", S.inNote);
  for (const name of Object.keys(ZONES)) {
    const rows = rowsIn(name);
    const keys = rows.map((row) => row.dataset.key);
    if (!keys.length) continue;
    keep(name, keys);
    const shown = name !== "task" || S.inNote;
    for (const row of rows) {
      const on = shown && row.dataset.key === S.sel[name].key;
      row.classList.toggle("selected", on);
      row.tabIndex = on ? 0 : -1;
    }
  }
  const mine = picked();
  const at = document.activeElement;
  const loose = !at || at === document.body || at.matches(ROWS);
  if (mine && loose && at !== mine && !dialogOpen() && $("keys").hidden && $("firstrun").hidden) mine.focus({ preventScroll: true });
}

function pick(name, key) {
  const moved = S.sel[name]?.key !== key;
  S.sel[name] = { key };
  paintSel();
  if (name === "notes" && moved) notes.showPage();
}

/** Where the list and the note can't stand side by side, picking a note shows it instead. */
const narrow = matchMedia("(max-width: 720px)");

/** Picks the row clicked. Where only the list or the note fits, showing a note is a step in the history. */
export function select(row) {
  const name = Object.keys(ZONES).find((z) => row.matches(ZONES[z]));
  if (!name) return;
  if (name === "notes" && narrow.matches)
    return navigate(() => {
      S.inNote = true;
      pick(name, row.dataset.key);
    });
  if (name === "task") S.inNote = true;
  if (name === "notes") S.inNote = false;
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

/** The history keeps this many places to go back to. */
const HISTORY = 100;

/** Where the window is: the view and what it shows, which a step through the history shows again. */
const here = () => ({
  view: S.view,
  back: S.back,
  search: S.search,
  inNote: S.inNote,
  sel: structuredClone(S.sel),
  q: structuredClone(S.q),
  date: S.date,
});

/**
 * What makes two places look different. Moving the pick through a list doesn't, and neither does
 * stepping into a note's tasks while the note is already in sight.
 */
function sight({ view, search, inNote, sel, q, date }) {
  if (view === "notes") return JSON.stringify([view, search, sel.notes?.key ?? null, narrow.matches && inNote]);
  return JSON.stringify([view, view === "query" ? q : null, view === "day" ? date : null]);
}

/** Makes `change` to what the window shows; when it shows another place, the one left goes on the history. */
function navigate(change) {
  const from = here();
  change();
  if (sight(from) === sight(here())) return;
  S.past.push(from);
  S.past.splice(0, S.past.length - HISTORY);
  S.future = [];
}

/** The place a step back (-1) or forward (1) shows: the nearest that looks different from this one. */
export function placeAt(by) {
  const now = sight(here());
  return (by < 0 ? S.past : S.future).findLast((place) => sight(place) !== now) ?? null;
}

/** Steps back (-1) or forward (1) through the places shown, each with the search and the pick it had. */
export function travel(by) {
  const place = placeAt(by);
  if (!place) return Promise.resolve();
  const [from, to] = by < 0 ? [S.past, S.future] : [S.future, S.past];
  to.push(here());
  while (from.pop() !== place);
  Object.assign(S, { view: place.view, back: place.back, search: place.search, inNote: place.inNote, date: place.date });
  S.sel = structuredClone(place.sel);
  S.q = structuredClone(place.q);
  return refresh().then(() => picked()?.scrollIntoView({ block: "nearest" }));
}

const VIEW_NAMES = { agenda: "Agenda", day: "Day", notes: "Notes", query: "Query", history: "History", map: "Map" };

/** A place as the way back to it names it. */
export function placeName(place) {
  if (place.view !== "notes") return VIEW_NAMES[place.view];
  const words = place.search.trim();
  if (words) return `the search “${words}”`;
  const path = place.sel.notes?.key;
  return path && (!narrow.matches || place.inNote) ? `“${titleOf(path)}”` : "Notes";
}

export function go(view) {
  navigate(() => {
    S.view = view;
    S.back = null;
    S.inNote = false;
  });
  return refresh();
}

export const back = () => go(S.back);

/**
 * Shows the note in Notes, with a way back to the view it was opened from. With `item`, that task
 * is picked among the note's.
 */
export function openNote(path, item = null) {
  navigate(() => {
    if (S.view !== "notes") S.back = S.view;
    S.view = "notes";
    S.inNote = Boolean(item);
    if (!notes.rows().some((row) => row.key === path)) S.search = "";
    S.sel.notes = { key: path };
    if (item) S.sel.task = { key: item };
  });
  return refresh().then(() => {
    if (item && !rowsIn("task").some((row) => row.dataset.key === item)) {
      S.inNote = narrow.matches;
      paintSel();
    }
    picked()?.scrollIntoView({ block: "nearest" });
  });
}

/** Opens a file a link leads to: a note in Notes, anything else with the system's app for it. */
export async function openPath(path) {
  const page = await api.note(path).catch(failed);
  if (page === undefined) return;
  if (page) return openNote(path);
  api.openInEditor(path).catch(failed);
}

/** The items the query `q` finds, in Query. */
export function showQuery(q) {
  navigate(() => {
    S.q = { ...q };
    S.allRows.delete("query");
    S.sel.query = undefined;
    S.view = "query";
    S.back = null;
    S.inNote = false;
  });
  return refresh();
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

/** The folders the mine leaves out, each holding its own .lode.toml or .obsidian/, as a clause: "" when none. */
export function leftOut() {
  const folders = S.summary?.left_out ?? [];
  if (!folders.length) return "";
  const one = folders.length === 1;
  return `${folders.join(", ")} ${one ? "has its" : "have their"} own .lode.toml or .obsidian/, so ${one ? "it's" : "they're"} left out`;
}

export const emptyWorkspace = () =>
  emptyState(
    "inbox",
    "No notes in this folder yet",
    `lode reads every .md file in ${S.ws.root} and its subfolders, but not hidden folders or a folder with its own .lode.toml or .obsidian/.${leftOut() ? ` Here, ${leftOut()}.` : ""} Write a note in your editor and it shows up here at once.`,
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

/** The open mine stopped opening, as when its .lode.toml lost `format = 1`: the first-run screen says why. */
function closed(why) {
  const root = S.ws?.root ?? "";
  Object.assign(S, START(), { ws: null, summary: null, open: [] });
  $("app").hidden = true;
  dismissWarnings();
  askForFolder(root, why);
}

async function openFolder(path) {
  try {
    const ws = await api.openWorkspace(path);
    Object.assign(S, START(), { ws });
    closeFirstRun();
    dismissWarnings();
    $("app").hidden = false;
    if (ws.unremembered) toast({ kind: "warn", glyph: "alert", title: "Won't reopen this folder next time", detail: ws.unremembered });
    await refresh();
  } catch (error) {
    askForFolder(path, api.problem(error));
  }
}

function enter() {
  if (S.view !== "notes") {
    const row = picked();
    if (row?.dataset.path) openNote(row.dataset.path, row.dataset.item);
  } else if (!S.inNote && S.page && (rowsIn("task").length || narrow.matches)) {
    if (!rowsIn("task").some((row) => row.dataset.key === S.sel.task?.key)) S.sel.task = undefined;
    navigate(() => (S.inNote = true));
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

/** Shows or hides the list of keys, which holds the focus while it is open. */
function showKeys(on) {
  $("keys").hidden = !on;
  $("app").inert = on;
  if (on) return $("keys-close").focus();
  document.activeElement?.blur();
  paintSel();
}

const KEYS = {
  g: () => gPending(true),
  "?": () => showKeys(true),
  "/": find,
  j: () => move(1),
  ArrowDown: () => move(1),
  k: () => move(-1),
  ArrowUp: () => move(-1),
  o: () => external("obsidian"),
  e: () => external("editor"),
  Enter: enter,
  Escape: escape,
  "Alt+ArrowLeft": () => travel(-1),
  "Alt+ArrowRight": () => travel(1),
  ...Object.fromEntries(Object.entries(ACTIONS).flatMap(([name, action]) => action.keys.map((key) => [key, () => act(name)]))),
};

/** A key as `KEYS` names it: `Alt+` first, and `Shift+` too when the key isn't a character. */
const keyName = (e) => `${e.altKey ? "Alt+" : ""}${e.shiftKey && e.key.length > 1 ? "Shift+" : ""}${e.key}`;

function onKey(e) {
  if (dialogOpen()) return;
  if (!$("keys").hidden) {
    if (e.key === "Escape" || e.key === "?") {
      e.preventDefault();
      showKeys(false);
    }
    return;
  }
  if (!$("firstrun").hidden) {
    if (e.key === "Escape" && S.ws) closeFirstRun();
    return;
  }
  const field = e.target.matches("input, select, textarea");
  if ((e.ctrlKey || e.metaKey) && !e.altKey && e.key.toLowerCase() === "z" && !field) {
    e.preventDefault();
    return e.shiftKey ? noRedo() : act("undo");
  }
  if (e.ctrlKey || e.metaKey) return;
  if (field) return inField(e);
  if (!$("gpending").hidden) {
    gPending(false);
    const view = { a: "agenda", d: "day", n: "notes", q: "query", h: "history", m: "map" }[e.key];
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
  api.onClosed((e) => closed(e.payload));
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
  $("keys-open").addEventListener("click", () => showKeys(true));
  $("keys-close").addEventListener("click", () => showKeys(false));
  $("keys").addEventListener("click", (e) => {
    if (e.target === $("keys")) showKeys(false);
  });
  document.addEventListener("mouseup", (e) => {
    if (e.button !== 3 && e.button !== 4) return;
    e.preventDefault();
    if (!dialogOpen() && $("keys").hidden && S.ws) travel(e.button === 3 ? -1 : 1);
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
