// The window's state and everything that changes it: what the views draw (read again from the
// engine whenever it may have changed), the view on screen and the row picked in each list, the
// way back and forward, the dialogs open, the notices at the foot, and what a person can do to a
// task (the Changes it sends, model.rs; saying what it wrote, offering to undo it, and saying why
// the engine refused it). Ported from the old app.js, actions.js, dialogs.js and settings.js.
//
// Rows the keys move through carry `data-zone` (one of ZONES), `data-key` (unique in the zone),
// and for a task's row `data-item` (its id) and `data-path`. A zone's picked row is the one whose
// key is `app.sel[zone].key`; it gets the `selected` class and tabindex 0. Lists of items are keyed
// by id (`{#each list as item (item.id)}`), so a row's own animations (flash, shake, leave) stay on
// its element.

import { tick } from "svelte";
import { SvelteSet } from "svelte/reactivity";
import { lastTouch } from "./activity.js";
import * as api from "./api.js";
import {
  NONE,
  SHOWN_PLACES,
  addDays,
  dateOf,
  fixWord,
  plain,
  plural,
  sentence,
  shortDate,
  tasksOf,
  tickWord,
  titleOf,
  today,
  told,
  whenOf,
  whenSummary,
  wireQuery,
  could,
  NO_FILE,
} from "./format.js";
import { asFile, shown } from "./lines.js";

/** Every open task: what the agenda and the sidebar show, and where the Query view starts. */
export const FIRST_QUERY = Object.freeze({ kind: "task", done: false });

/** Every cancelled task: each stays in its note, out of the open lists, and is found here. */
export const CANCELLED = Object.freeze({ kind: "task", state: "cancelled" });

/** The parts of the window the keys move through, each a list of rows (see the head of this file). */
export const ZONES = ["agenda", "day", "notes", "task", "query", "history"];

/** As long as the flash animation in style.css. */
export const FLASH_MS = 1200;

/** Rows a long list shows until asked for all: thousands take seconds to draw. */
export const SOME_ROWS = 200;

/** Notes the map draws at most: those last changed or opened most recently. */
export const MAX_NOTES = 2000;

/** A copy of `value` with no proxies in it, to hand to the engine or keep as a place. */
const snap = (value) => $state.snapshot(value);

/** What a freshly opened mine starts from, by the app's settings (null until they're read). */
function start(prefs) {
  const settings = prefs?.settings;
  return {
    view: settings?.start_view,
    back: null,
    /** Each heading's words by its id: what a row says of the section its task is in. */
    sections: new Map(),
    /** The open tasks in the agenda's groups (agenda.rs), and `open`, all of them in its order. */
    agenda: null,
    open: [],
    showUnstarted: Boolean(settings?.show_unstarted),
    /** The Day view's day (null: today) and what it read: `{ date, items, late }`. */
    date: null,
    day: null,
    /** Notes: the words searched, every note, the notes and lines found, and the note picked as a page. */
    search: "",
    list: [],
    matches: [],
    hits: [],
    /** Each link that leads to no file because two or more have its name (`Workspace::ambiguous`), as [note, link]. */
    ambiguous: [],
    page: null,
    /**
     * The picked note while it is edited as text, null while it is read:
     * `{ path, title, expected, draft, follow, crlf, status, kept, pendingLeave }`. `expected` is
     * what the file held when read or last saved, `draft` the text on screen (lines.js `shown`),
     * `follow` where the caret goes once `draft` was read again (model.rs `Follow`), `crlf`
     * whether new lines end in `\r\n`; `status` is "idle", "saving" or "conflict" (the file no
     * longer holds `expected`), with `kept` where the engine set another program's text aside, if
     * it did; `pendingLeave` holds what the person asked for back while they say what happens to the
     * unsaved text: called with true it is done, with false it isn't. `unsaved` says whether there
     * is any.
     */
    editor: null,
    inNote: false,
    /**
     * Query: the builder's values, the items found, and the open ones among them as an agenda; or,
     * when the engine refused the query, each end of its date ranges that isn't a day (`RefusedDay`).
     */
    q: { ...FIRST_QUERY },
    found: [],
    foundAgenda: null,
    refusedDays: [],
    sort: { key: "due", dir: 1 },
    /** The long lists shown whole, by `someOf` key. */
    allRows: new SvelteSet(),
    /** Each zone's picked row, `{ key, at }`; Notes' also holds the row's `kind` and `place` (`notesRows`). */
    sel: {},
    undos: [],
    past: [],
    future: [],
    /** The task whose words are being edited in its row: `{ id, text, was, done }`. */
    rewrite: null,
    flash: null,
    history: null,
    histDay: null,
    quietAll: false,
    backfilled: false,
    graph: null,
    /** The dialog that renames or moves a note, or the one that deletes it: `{ path, linked }`, `linked` as `api.note` gives it. */
    renameNote: null,
    deleteNote: null,
    /** The quick switcher: `{ words, error }`, the words typed as it opens and why a note by that name wasn't made, if one was tried. */
    switcher: null,
  };
}

/**
 * What the views draw: the open workspace (`Opened`, live.rs), its `Summary`, its open tasks, and
 * the rest, each view's own; the app's settings; and the dialogs open, each null while closed.
 */
export const app = $state({
  ws: null,
  summary: null,
  /** The app's settings (`AppSettingsView`, prefs.rs), read before a mine opens. */
  prefs: null,
  /** The folder being opened at startup, while it opens. */
  opening: null,
  /** Files are being dragged over the window. */
  dropping: false,
  /** The list of keys is open. */
  keysOpen: false,
  /** The first-run screen: `{ path, why, tab, canInit }`. */
  firstRun: null,
  /**
   * Unsaved text from mines that stopped opening, one entry `{ root, editor }` per mine root.
   * Outlives `reset`, and each entry returns to the editor once its mine opens again.
   */
  held: [],
  /** Whether the first-run screen is asking to close the window over `app.held`. */
  askingClose: false,
  /** The settings panel: `{ tab }`, "mine" or "app" or null for the default. */
  settings: null,
  /** The new-task dialog: `{ parent, parentStart, inbox, inboxLabel, daily, refusing, fresh, near }`. */
  newTask: null,
  /** The new-note dialog is open. */
  newNote: false,
  /** The place picker: `{ title, places, resolve }`. */
  placePicker: null,
  /** The dates picker: `{ was, item, words, resolve }`. */
  whenPicker: null,
  /** The row menu: `{ x, y, item }`. */
  contextMenu: null,
  ...start(null),
});

/** The notices at the foot of the window: `{ id, kind, glyph, title, detail, actions, out }`. */
export const toasts = $state([]);

/** Whether a dialog or menu holds the keys. */
export const dialogOpen = () =>
  Boolean(app.newTask || app.newNote || app.renameNote || app.deleteNote || app.switcher || app.settings || app.placePicker || app.whenPicker || app.contextMenu);

/** Whether what is dropped on the window goes into the note being edited. */
export const dropsIntoNote = () => Boolean(app.editor && !dialogOpen());

// ---------- notices ----------

let toastIds = 0;

/**
 * A notice at the foot of the window, with actions `{ label, run, key, glyph }`. `detail`: words,
 * or a list of parts, each words or `{ mono }` (a path) or `{ b }` (bold). A new `ok` one replaces
 * the last; a `warn` one stays until it is dismissed, unless given a `timeout`. Returns its id.
 */
export function toast({ kind = "ok", glyph = "check", title, detail = null, actions = [], timeout = kind === "warn" ? 0 : 6000 }) {
  if (kind === "ok") remove((t) => t.kind === "ok");
  const id = ++toastIds;
  toasts.push({ id, kind, glyph, title, detail, actions, out: false });
  if (timeout) setTimeout(dismissToast, timeout, id);
  return id;
}

function remove(which) {
  for (let i = toasts.length - 1; i >= 0; i--) if (which(toasts[i])) toasts.splice(i, 1);
}

/** Takes a notice away, after it fades out. */
export function dismissToast(id) {
  const t = toasts.find((t) => t.id === id);
  if (!t || t.out) return;
  t.out = true;
  setTimeout(() => remove((t) => t.id === id), 200);
}

export const dismissWarnings = () => remove((t) => t.kind === "warn");

/**
 * Takes the notices of what was done off the screen: they speak of the view they were done in.
 * The last change can still be undone by its key; a warning stays until it is dismissed.
 */
export function dismissNotices() {
  for (const t of toasts) if (t.kind === "ok") dismissToast(t.id);
}

export const failed = (error) => toast({ kind: "warn", glyph: "alert", title: api.problem(error), timeout: 8000 });

/** What lode refuses while it can't follow a setting, as the summary last said it, and the warnings saying so. */
let refusing = { said: "", warnings: [] };

/** Warns when lode starts refusing something because it can't follow a setting, and takes the warning back once it stops. */
function warn(now) {
  const said = now.join("\n");
  if (said === refusing.said) return;
  for (const id of refusing.warnings) dismissToast(id);
  const warnings = now.map((why) => toast({ kind: "warn", glyph: "alert", title: "Can't follow a setting", detail: sentence(why) }));
  refusing = { said, warnings };
}

// ---------- app settings ----------

/** Puts the app's settings (`AppSettingsView`, prefs.rs) in place, and their theme on `<html>` for style.css. */
export function applyPrefs(view) {
  app.prefs = view;
  document.documentElement.dataset.theme = view.settings.theme;
}

/** Reads the app's settings from disk: the defaults when they can't be read, and `unreadable` says why. */
export async function loadPrefs() {
  applyPrefs(await api.appSettings());
  return app.prefs;
}

/** Saves the app's `settings` (prefs.rs). Resolves the view saved, or null when it couldn't, which is said. */
export async function savePrefs(settings, { said = false } = {}) {
  try {
    const view = await api.saveAppSettings(snap(settings));
    applyPrefs(view);
    if (said) toast({ glyph: "check", title: "App settings saved", timeout: 2400 });
    return view;
  } catch (error) {
    failed(error);
    return null;
  }
}

// ---------- reading the engine ----------

let reading = null;
let again = false;
let heldUntil = 0;
let drawnView = null;

/** Keeps the view from being drawn again for `ms`, while a row animates out. */
export function hold(ms) {
  heldUntil = Math.max(heldUntil, Date.now() + ms);
}

const sleep = (ms) => new Promise((done) => setTimeout(done, ms));

/** Reads what the view shows from the engine and puts it in `app`. Calls meanwhile make one more pass. */
export function refresh() {
  if (!app.ws) return Promise.resolve();
  again = true;
  reading ??= (async () => {
    try {
      while (again) {
        again = false;
        const next = await load();
        if (again || !next) continue;
        await sleep(Math.max(0, heldUntil - Date.now()));
        if (again || !app.ws) continue;
        // The words changed since: what was found for the ones before is drawn, but the pick and the page
        // wait for the read the new ones ask for (`searched`, NotesView).
        if (next.search !== app.search) {
          putRows(next.own);
          continue;
        }
        await put(next);
        await settle();
        await followDisk();
      }
    } catch (error) {
      // A read cut short by the mine closing says nothing: the first-run screen says why.
      if (app.ws) failed(error);
    } finally {
      reading = null;
    }
  })();
  return reading;
}

async function load() {
  const { view, search } = app;
  const [summary, agenda, own] = await Promise.all([api.summary(), api.agenda(FIRST_QUERY, today()), LOADERS[view]()]);
  return app.ws ? { view, search, summary, agenda, own } : null;
}

/** Puts what was read in `app`. A pick is the person's, who may have moved it since: only `kept` moves it, from where it is now. */
async function put({ view, summary, agenda, own }) {
  warn(summary.refusing ?? []);
  if (drawnView && drawnView !== view) dismissNotices();
  drawnView = view;
  app.summary = summary;
  app.agenda = agenda;
  app.open = tasksOf(agenda);
  putRows(own);
  if (view === "notes") await putPage(own.read);
}

/** Puts in what the view itself read (`LOADERS`), without the page read ahead for the Notes pick. */
function putRows({ read, ...rows }) {
  Object.assign(app, rows);
}

/** Keeps the Notes pick among the rows just put in, and shows the page `read` (`readPage`) if it is that pick's. */
async function putPage(read) {
  const was = app.sel.notes?.place?.path;
  app.sel.notes = kept(app.sel.notes, notesRows(), app.list);
  const path = app.sel.notes.place?.path;
  if (read && read.path === path) {
    const opened = app.search.trim() || (path === was && path !== app.page?.note.path);
    // Nor may a read still out for the pick `kept` just moved from (its note is gone) empty the pane.
    pageAsked++;
    app.page = read.page;
    if (read.page && opened) noteOpened(path);
  } else if (path !== was) {
    // The note picked meanwhile is gone from the list. One still there is being read by `pick`.
    await showPage();
  }
}

/** Once the view shows what was read: the picks kept on their rows, and an edit whose row went ended. */
async function settle() {
  await tick();
  stayed();
  syncSelection();
  if (app.rewrite && !document.getElementById("rewrite")) settleRewrite();
}

const readSections = async () => ({ sections: new Map((await api.query({ kind: "heading" })).map((h) => [h.id, h.text])) });

/** What each view reads, as the part of `app` it replaces: only what the engine said, never a pick (`put`). */
const LOADERS = {
  agenda: readSections,
  async day() {
    const date = app.date ?? today();
    const dates = { day: { after: date, before: date } };
    const overdue = { ...FIRST_QUERY, started: date, dates: { day: { before: addDays(date, -1) } } };
    const [sections, open, done, late] = await Promise.all([
      readSections(),
      api.query({ kind: "task", done: false, dates }),
      api.query({ kind: "task", state: "done", dates }),
      date === today() ? api.query(overdue) : [],
    ]);
    return { ...sections, day: { date, items: [...open, ...done], late } };
  },
  async notes() {
    const { search } = app;
    const words = search.trim();
    const [list, matches, hits, ambiguous] = await Promise.all([
      api.notes(),
      words ? api.notes(words) : [],
      words ? api.search(words) : [],
      words ? [] : api.ambiguous(),
    ]);
    const rows = notesRows({ search, list, matches, hits, ambiguous });
    // The page of the pick as it stands, read ahead so that it is drawn with the rows.
    const read = await readPage(kept(app.sel.notes, rows, list).place?.path);
    return { list, matches, hits, ambiguous, read };
  },
  async query() {
    const q = wireQuery(snap(app.q));
    try {
      const [found, foundAgenda] = await Promise.all([api.query(q), api.agenda(q, today())]);
      return { found, foundAgenda, refusedDays: [] };
    } catch (error) {
      // The engine refuses a query that holds a day that isn't one with each such end: that is its answer.
      if (!Array.isArray(error)) throw error;
      return { found: [], foundAgenda: null, refusedDays: error };
    }
  },
  history: async () => ({ history: await api.history() }),
  async map() {
    const [list, history, links] = await Promise.all([api.notes(), api.history(), api.links()]);
    return { history, graph: { list: latest(list, history), notes: list.length, links } };
  },
};

/** The MAX_NOTES notes of `list` touched last, in the list's order. */
function latest(list, history) {
  if (list.length <= MAX_NOTES) return list;
  const at = new Map(history.notes.map((note) => [note.path, new Date(lastTouch(note).at).getTime()]));
  const when = (row) => at.get(row.path) ?? -Infinity;
  const kept = new Set([...list].sort((a, b) => when(b) - when(a)).slice(0, MAX_NOTES).map((row) => row.path));
  return list.filter((row) => kept.has(row.path));
}

const noteRow = (note) => ({ kind: "note", key: note.path, place: { path: note.path }, note });

/**
 * The Notes list's rows in order: the links to fix, then every note; or when searching, the notes
 * found by name, then the lines found by their words. Each says its `kind` ("link", "note" or
 * "hit"), holds what it draws under that name, and says its `place`: `{ path }`, with the `line`
 * of a link or a hit. `key` only tells rows apart.
 */
export function notesRows({ search, list, matches, hits, ambiguous } = app) {
  if (!search.trim()) {
    // A link written twice on one line is one row: two rows with one key would hold j still.
    const fix = new Map(
      ambiguous.map(([path, link]) => {
        const key = `${path}:${link.line}:${link.target}`;
        return [key, { kind: "link", key, place: { path, line: link.line }, link }];
      }),
    );
    return [...fix.values(), ...list.map(noteRow)];
  }
  const line = (hit) => ({ kind: "hit", key: `${hit.path}:${hit.line}`, place: { path: hit.path, line: hit.line }, hit });
  return [...matches.map(noteRow), ...hits.map(line)];
}

let pageAsked = 0;

/** Reads the note at `path` and its page as `{ path, page }`; null when a later read started meanwhile. */
async function readPage(path) {
  const mine = ++pageAsked;
  const [page, rendered] = path ? await Promise.all([api.note(path), api.render(path)]) : [];
  if (mine !== pageAsked) return null;
  if (page && path !== app.page?.note.path) stopOpening();
  return { path, page: page ? { ...page, rendered } : null };
}

/** The picked note follows the Notes list's pick. False when a later read started meanwhile. */
export async function showPage() {
  const read = await readPage(app.sel.notes?.place?.path);
  if (!read) return false;
  app.page = read.page;
  return true;
}

/** How long a note stays on screen before it counts as opened: passing it on the way down the list doesn't. */
const OPENED_AFTER = 1000;
let dwell = 0;
let pendingPath = null;
let loggedPath = null;

function stopOpening() {
  clearTimeout(dwell);
  pendingPath = null;
  loggedPath = null;
}

/** Tells the history the note was opened, once it has stayed on screen a moment. */
function noteOpened(path) {
  if (!path || path === loggedPath || path === pendingPath) return;
  clearTimeout(dwell);
  pendingPath = path;
  dwell = setTimeout(() => {
    pendingPath = null;
    if (app.view === "notes" && app.page?.note.path === path && loggedPath !== path) {
      loggedPath = path;
      // The history is a side record: failing to write it must not get in the way of reading.
      api.opened(path).catch(() => {});
    }
  }, OPENED_AFTER);
}

/** The rows of `list` to draw: its first SOME_ROWS, or all once asked for. `key` names the list among those on screen. */
export const someOf = (key, list) => (app.allRows.has(key) ? list : list.slice(0, SOME_ROWS));

/** Whether the list under `key` is cut short by `someOf`. */
export const cutShort = (key, list) => list.length > SOME_ROWS && !app.allRows.has(key);

/** Shows the whole list under `key`. */
export const showAllRows = (key) => app.allRows.add(key);

// ---------- the rows picked ----------

/** Marks the row of `key` for a moment. */
export function flash(key) {
  app.flash = { key, at: performance.now() };
}

/** How far into its flash the row of `key` is, as a negative animation-delay in ms; null when it isn't flashing. */
export function flashOf(key) {
  const since = performance.now() - (app.flash?.at ?? -Infinity);
  return app.flash?.key === key && since < FLASH_MS ? -since : null;
}

/** The zone the keys move in. */
export const zone = () => (app.view !== "notes" ? app.view : app.inNote ? "task" : "notes");

const rowsIn = (name) => [...document.querySelectorAll(`[data-zone="${name}"][data-key]`)];

/** The keys of a zone's rows on screen, in order. */
export const rowKeys = (name) => rowsIn(name).map((row) => row.dataset.key);

/** The picked row of the zone the keys move in, as an element. */
export function pickedRow() {
  const name = zone();
  const key = app.sel[name]?.key;
  return key == null ? null : document.querySelector(`[data-zone="${name}"][data-key="${CSS.escape(key)}"]`);
}

/** The row of the task `id`: the picked one when it is that task's, else the first. */
export function rowOf(id) {
  const mine = pickedRow();
  return mine?.dataset.item === id ? mine : document.querySelector(`[data-zone][data-key][data-item="${CSS.escape(id)}"]`);
}

/** A zone's rows as a pick is kept among them: Notes' say their kind and place, the others' only their key. */
const rowsOf = (name) => (name === "notes" ? notesRows() : rowKeys(name).map((key) => ({ key })));

/** What a pick holds of the row at `at`. */
const pickOf = ({ key, kind, place } = {}, at) => ({ key, kind, place, at });

/**
 * The pick `was` kept on its row among `rows`: the one rule for where a pick goes when its row is
 * gone. A pick with no place, or whose note isn't in `list` any more, goes to the row now in the
 * gone one's place. Any other stays on its note, so the page does too:
 * - on the note's next row of the same kind (its next link to fix), or its last;
 * - else, while the list has other rows of that kind, between them: no row is picked, and `at` is
 *   where the gone one sits in `list` order (so earlier removals don't shift it), so `move` goes
 *   on to the rows beside it;
 * - else on any remaining row of that note (its own row, or a search hit);
 * - else, while the note is edited or kept in the pane (`keepShown`), on the note with no row
 *   picked, even once it is gone from `list`: its text is on screen;
 * - else, if search hides the note too, the row at `was.at`.
 */
function kept(was, rows, list) {
  const pickAt = (at) => pickOf(rows[at], at);
  const found = rows.findIndex((row) => row.key === was?.key);
  if (found >= 0) return pickAt(found);
  const path = was?.place?.path;
  if (path && list.some((note) => note.path === path)) {
    const kin = [...rows.keys()].filter((i) => rows[i].kind === was.kind);
    const same = kin.filter((i) => rows[i].place.path === path);
    if (same.length) return pickAt(same.find((i) => rows[i].place.line >= was.place.line) ?? same.at(-1));
    if (kin.length) {
      const pos = (p) => list.findIndex((n) => n.path === p);
      const at = kin.find((i) => pos(rows[i].place.path) > pos(path)) ?? kin.at(-1) + 1;
      return pickOf(was, at);
    }
    const own = rows.findIndex((row) => row.place.path === path);
    if (own >= 0) return pickAt(own);
  }
  if (path && (path === app.editor?.path || path === keeping)) return pickOf(was, was.at);
  return pickAt(Math.max(0, Math.min(was?.at ?? 0, rows.length - 1)));
}

/** Moves each zone's pick from `from` to `to`, when a change gave its item a new id. */
export function renamed(from, to) {
  for (const sel of Object.values(app.sel)) if (sel?.key === from) sel.key = to;
}

/**
 * Keeps each zone's pick among the rows on screen (`kept`). The picked row of the zone the keys
 * move in holds the focus (or `#nrows` when a Notes pick sits between rows), so assistive tech
 * stays on the list. A field, a dialog or another control keeps the focus it has.
 */
export function syncSelection() {
  for (const name of ZONES) {
    if (rowKeys(name).length) app.sel[name] = kept(app.sel[name], rowsOf(name), app.list);
  }
  tick().then(() => {
    const mine = pickedRow() ?? (zone() === "notes" ? document.getElementById("nrows") : null);
    const at = document.activeElement;
    const loose = !at || at === document.body || at.matches("[data-zone][data-key], #nrows");
    if (mine && loose && at !== mine && !dialogOpen() && !app.keysOpen && !app.firstRun) mine.focus({ preventScroll: true });
  });
}

/** Where the list and the note can't stand side by side, picking a note shows it instead. */
const narrow = typeof matchMedia === "function" ? matchMedia("(max-width: 720px)") : { matches: false };

function pick(name, key) {
  const row = rowsOf(name).find((row) => row.key === key) ?? { key };
  const run = async () => {
    if (name === "notes" && !narrow.matches) app.inNote = false;
    const moved = app.sel[name]?.key !== key;
    app.sel[name] = pickOf(row);
    await tick();
    syncSelection();
    if (name === "notes") {
      if (moved) await showPage();
      if (app.page?.note.path === row.place?.path) noteOpened(row.place.path);
    }
  };
  return name === "notes" ? leaveNoteFor(row.place?.path, run) : run();
}

/** Picks the row `key` of `zone`. Where only the list or the note fits, showing a note is a step in the history. */
export function select(name, key) {
  if (!ZONES.includes(name)) return;
  if (name === "notes" && narrow.matches)
    return navigate(() => {
      app.inNote = true;
      pick(name, key);
    });
  if (name === "task") {
    app.inNote = true;
    noteOpened(app.page?.note.path);
  }
  return pick(name, key);
}

/** Picks a row element, by its `data-zone` and `data-key`. */
export const selectRow = (row) => select(row.dataset.zone, row.dataset.key);

/** Moves from the notes list into the open note (its tasks on wide screens, or the note pane on narrow screens). */
export function enterNote() {
  if (app.view !== "notes" || app.inNote || !app.page) return;
  noteOpened(app.page.note.path);
  if (!rowKeys("task").length && !narrow.matches) return;
  const step = () => {
    if (!rowKeys("task").includes(app.sel.task?.key)) app.sel.task = undefined;
    app.inNote = true;
    syncSelection();
    pickedRow()?.scrollIntoView({ block: "nearest" });
  };
  if (narrow.matches) navigate(step);
  else step();
}

/** A click handler for a control in a row: runs `run`, without the click picking the row too. */
export const stop = (run) => (e) => {
  e.stopPropagation();
  run();
};

/** Moves the pick `by` rows in the zone the keys move in: from between two rows, to the one below or above. */
export async function move(by) {
  const name = zone();
  const keys = rowKeys(name);
  if (!keys.length) return;
  const sel = app.sel[name];
  const at = keys.indexOf(sel?.key);
  const to = at >= 0 ? at + by : (sel?.at ?? 0) + (by > 0 ? by - 1 : by);
  const key = keys[Math.max(0, Math.min(keys.length - 1, to))];
  await pick(name, key);
  pickedRow()?.scrollIntoView({ block: "nearest" });
}

// ---------- where the window is ----------

/** The history keeps this many places to go back to. */
const HISTORY = 100;

/** Where the window is: the view and what it shows, which a step through the history shows again. */
const here = () => ({
  view: app.view,
  back: app.back,
  search: app.search,
  inNote: app.inNote,
  sel: snap(app.sel),
  q: snap(app.q),
  date: app.date,
});

/**
 * What makes two places look different. Moving the pick through a list doesn't, and neither does
 * stepping into a note's tasks while the note is already in sight.
 */
function sight({ view, search, inNote, sel, q, date }) {
  if (view === "notes") return JSON.stringify([view, search, sel.notes?.place?.path ?? null, narrow.matches && inNote]);
  return JSON.stringify([view, view === "query" ? q : null, view === "day" ? date : null]);
}

/** Makes `change` to what the window shows; when it shows another place, the one left goes on the history. */
export function navigate(change) {
  const from = here();
  change();
  if (sight(from) === sight(here())) return;
  app.past.push(from);
  app.past.splice(0, app.past.length - HISTORY);
  app.future = [];
}

/** Where in the past (-1) or future (1) the nearest place that looks different from this one is; -1 for none. */
function placeIndex(by) {
  const now = sight(here());
  return snap(by < 0 ? app.past : app.future).findLastIndex((place) => sight(place) !== now);
}

/** The place a step back (-1) or forward (1) shows: the nearest that looks different from this one. */
export function placeAt(by) {
  const at = placeIndex(by);
  return at < 0 ? null : snap((by < 0 ? app.past : app.future)[at]);
}

/** Steps back (-1) or forward (1) through the places shown, each with the search and the pick it had. */
export const travel = (by) => (placeIndex(by) < 0 ? Promise.resolve() : leaveNote(() => travelled(by)));

function travelled(by) {
  const at = placeIndex(by);
  const [from, to] = by < 0 ? [app.past, app.future] : [app.future, app.past];
  const place = snap(from[at]);
  to.push(here());
  from.splice(at);
  Object.assign(app, { view: place.view, back: place.back, search: place.search, inNote: place.inNote, date: place.date });
  app.sel = place.sel;
  app.q = place.q;
  return refresh().then(() => pickedRow()?.scrollIntoView({ block: "nearest" }));
}

/** A place as the way back to it names it. */
export function placeName(place) {
  if (place.view !== "notes") return app.prefs.views.find((view) => view.id === place.view).name;
  const words = place.search.trim();
  if (words) return `the search “${words}”`;
  const path = place.sel.notes?.place?.path;
  return path && (!narrow.matches || place.inNote) ? `“${titleOf(path)}”` : "Notes";
}

export function go(view) {
  const run = () => {
    navigate(() => {
      app.view = view;
      app.back = null;
      app.inNote = false;
    });
    return refresh();
  };
  return view === "notes" ? run() : leaveNote(run);
}

export const back = () => go(app.back);

/**
 * Shows the note in Notes, with a way back to the view it was opened from. With `item`, that task
 * is picked among the note's.
 */
export const openNote = (path, item = null) => leaveNoteFor(path, () => showNote(path, item));

/** Clears the search when none of the rows last read is the one wanted (`is`). True when none was. */
function clearHiding(is) {
  if (notesRows().some(is)) return false;
  app.search = "";
  return true;
}

function showNote(path, item) {
  navigate(() => {
    if (app.view !== "notes") app.back = app.view;
    app.view = "notes";
    app.inNote = Boolean(item) || narrow.matches;
    clearHiding((row) => row.kind === "note" && row.place.path === path);
    app.sel.notes = pickOf(noteRow({ path }));
    if (item) app.sel.task = { key: item };
  });
  return refresh().then(async () => {
    if (app.page?.note.path === path) noteOpened(path);
    if (item && !rowKeys("task").includes(item)) {
      app.inNote = narrow.matches;
      await tick();
      syncSelection();
    }
    pickedRow()?.scrollIntoView({ block: "nearest" });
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
export const showQuery = (q) =>
  leaveNote(() => {
    navigate(() => {
      app.q = { ...q };
      app.allRows.delete("query");
      app.sel.query = undefined;
      app.view = "query";
      app.back = null;
      app.inNote = false;
    });
    return refresh();
  });

/** Every task with the tag, in Query. */
export const queryTag = (tag) => showQuery({ kind: "task", tag });

/** Says why a link that two or more files have the name of leads to none of them. */
export const couldBe = (name, files) =>
  toast({ kind: "warn", glyph: "alert", title: could(name, files), detail: "Write the path of the one you mean.", timeout: 8000 });

/** Goes where a link written in the item leads, as its note's links say, or makes the note it names. */
export async function followLink(item, target) {
  const page = await api.note(item.path).catch(failed);
  if (page === undefined) return;
  const link = page?.note.links?.find((l) => l.target === target && l.line >= item.line && l.line < item.end_line);
  if (link?.resolved) return openPath(link.resolved);
  if (link?.ambiguous) return couldBe(target, link.ambiguous);
  if (link?.new_note) return addLinkedNote(link.new_note);
  const title = link ? NO_FILE : "That link isn't in the note any more";
  toast({ kind: "warn", glyph: "alert", title, timeout: 5000 });
}

const OUTSIDE = { obsidian: [api.openInObsidian, "Obsidian"], editor: [api.openInEditor, "your editor"] };

/** The note the person is looking at: the one open in Notes, else the picked row's. */
export const hereNote = () => (app.view === "notes" ? app.page?.note.path : pickedRow()?.dataset.path);

/** Opens the note on screen, or the picked row's, in Obsidian (`where` "obsidian") or the editor ("editor"). */
export function external(where) {
  const path = hereNote();
  if (!path) return;
  const [open, name] = OUTSIDE[where];
  const opening = () => toast({ glyph: "out", title: `Opening “${titleOf(path)}” in ${name}`, detail: [{ mono: path }], timeout: 3500 });
  open(path).then(opening, failed);
}

// ---------- a note edited as text ----------

/** Whether the editor holds text its file doesn't. */
export const unsaved = (editor = app.editor) => Boolean(editor) && editor.draft !== shown(editor.expected);

/** Whether closing the window would lose text no file holds: the editor's, or what `app.held` keeps. */
const hasUnsaved = () => unsaved() || app.held.length > 0;

/** An editor on a note as `api.readNote` read it. */
const editorOf = ({ path, title, text, eol, follow }) => ({
  path,
  title,
  expected: text,
  draft: shown(text),
  follow,
  crlf: eol === "\r\n",
  status: "idle",
  kept: null,
  pendingLeave: null,
});

/**
 * Does `run`, which shows something other than the note being edited. With unsaved text it waits
 * in `pendingLeave` until the person saves or lets the text go, and never runs when they keep
 * editing. Resolves what `run` does, or undefined when it never runs.
 */
function leaveNote(run) {
  if (unsaved()) {
    dropAsked();
    return new Promise((done) => (app.editor.pendingLeave = (left) => done(left ? run() : undefined)));
  }
  closeEditor();
  return run();
}

/** Puts the question about the unsaved text of `editor` away: what waited for its answer isn't done. */
function dropAsked(editor = app.editor) {
  const asked = editor?.pendingLeave;
  if (!asked) return;
  editor.pendingLeave = null;
  asked(false);
}

/**
 * Does `run`, a change of lode's to the notes at `paths`: the one way such a change is made, so
 * none is written under unsaved text, which could then never be saved. With unsaved text in one of
 * them it asks first, as `leaveNote` does, and the note is then read with the change in it.
 */
function guardOpenNote(paths, run) {
  if (!unsaved() || !paths.includes(app.editor.path)) return run();
  const { path } = app.editor;
  return leaveNote(() => {
    keepShown(path);
    return run();
  });
}

/** The path of the note `keepShown` keeps in the pane, while the view is first read again. */
let keeping = null;

/**
 * Reads the view again with the note at `path`, just edited, renamed or put back, still in the
 * pane: a search that no longer finds it is cleared.
 */
async function keepShown(path) {
  keeping = path;
  await refresh();
  keeping = null;
  if (app.sel.notes?.place?.path === path && clearHiding((row) => row.place.path === path)) await refresh();
}

/** The note is read again, not edited, with the keys back in the list. */
function closeEditor() {
  if (!app.editor) return;
  pendingFocus = undefined;
  dropAsked();
  app.editor = null;
  app.inNote = narrow.matches;
}

/** Does `run`, which shows the note at `path`: the one being edited stays in the editor. */
const leaveNoteFor = (path, run) => (app.editor?.path === path ? run() : leaveNote(run));

/** Lets the unsaved text go, and does what waited for that. */
export function leaveEditor() {
  const run = app.editor?.pendingLeave;
  if (run) app.editor.pendingLeave = null;
  closeEditor();
  run?.(true);
}

/** The text on screen (NoteEditor.svelte), while a note is edited: `focus(at)` and `insert(text, over)`. */
let noteText = null;
let pendingFocus = undefined;

/** Takes `text` for the one on screen; what it gives lets it go. */
export function holdText(text) {
  noteText = text;
  if (pendingFocus !== undefined) {
    const at = pendingFocus;
    pendingFocus = undefined;
    text.focus(at);
  }
  return () => {
    // The next note's text may be on screen before this one's is gone.
    if (noteText === text) noteText = null;
  };
}

/** Puts the keys in the editor's text, with the caret `at` when given. */
const focusText = (at = null) => {
  if (noteText) noteText.focus(at);
  else if (app.editor) pendingFocus = at;
};

/** The bytes of `file` in base64. */
const base64 = (file) =>
  new Promise((done, failed) => {
    const reader = new FileReader();
    reader.onload = () => done(reader.result.slice(reader.result.indexOf(",") + 1));
    reader.onerror = () => failed(reader.error);
    reader.readAsDataURL(file);
  });

/** Writes what shows each of `images` (`{ path, embed }`), a line each, at the caret: over the selected text with `replace`, else after it. */
function embedImages(images, replace) {
  const text = images.map((image) => image.embed).join("\n");
  if (text) noteText?.insert(text, replace);
}

/**
 * Adds `items` to the note being edited, in one edit to its text (`embedImages`). `save` puts one
 * beside the note at a path and resolves `{ path, embed }`, or null when it isn't one to add. Once
 * that note isn't being edited any more no other is saved, and the person is told what became of
 * them: they never go into the note edited next.
 */
async function addToNote(items, replace, save) {
  const editor = app.editor;
  if (!editor) return;
  const saved = [];
  let tried = 0;
  // One at a time, so they are named in order.
  for (const item of items) {
    if (app.editor !== editor) break;
    tried++;
    try {
      const image = await save(editor.path, item);
      if (image) saved.push(image);
    } catch (error) {
      notDone("added", meaning(error, { image: true }));
    }
  }
  if (app.editor === editor) return embedImages(saved, replace);
  const skipped = items.length - tried;
  if (!saved.length && !skipped) return;
  const kept = saved.flatMap(({ path }, i) => [i ? ", " : "Kept, but not in the note: ", mono(path)]);
  toast({
    kind: "warn",
    glyph: "alert",
    title: `“${titleOf(editor.path)}” was closed or reloaded before its images were in it`,
    detail: [...kept, saved.length ? ". " : "", skipped ? `Not added: ${skipped} more.` : ""],
  });
}

/** Adds the image files pasted in the page to the note being edited, over the text selected. */
export const addImages = (files) =>
  addToNote(files, true, async (note, file) => api.addImage(note, file.name || null, file.type, await base64(file)));

/** Files dropped on the window while a note is edited: its images. A folder alone opens, as one dropped anywhere does. */
async function droppedOnNote(paths) {
  let folders = 0;
  await addToNote(paths, false, async (note, path) => {
    const image = await api.addImageFile(note, path);
    if (!image) folders++;
    return image;
  });
  if (folders && paths.length === 1) return leaveNote(() => openFolder(paths[0]));
  if (folders) toast({ kind: "warn", glyph: "alert", title: "Only images can be dropped into a note", timeout: 5000 });
}

/** Opens the picked note as text, with the caret at its start. */
export async function startEditing() {
  if (app.view !== "notes") return;
  if (app.editor) return focusText();
  const path = app.sel.notes?.place?.path;
  if (!path) return;
  let read;
  try {
    read = await api.readNote(path);
  } catch (error) {
    return notDone("opened", meaning(error, { path, note: true }));
  }
  // The person went elsewhere while the note was read.
  if (app.view !== "notes" || app.editor || app.sel.notes?.place?.path !== path) return;
  settleRewrite();
  app.editor = editorOf(read);
  app.inNote = true;
  noteOpened(path);
  await tick();
  focusText(0);
}

/** Esc in the editor: back to reading the same note, or, while asked about unsaved text, back to editing. */
export function stopEditing() {
  if (!app.editor) return;
  if (app.editor.pendingLeave) return keepEditing();
  const { path } = app.editor;
  return leaveNote(() => keepShown(path));
}

/** Puts the question about unsaved text, or the news of a conflict, away. The next save still expects what it did. */
export function keepEditing() {
  if (!app.editor) return;
  dropAsked();
  if (app.editor.status === "conflict") app.editor.status = "idle";
  focusText();
}

/** Saves the editor's text over its note, then does what waited for that. */
export async function saveEditor() {
  const editor = app.editor;
  if (!editor || editor.status === "saving") return;
  // Asked about unsaved text, the person can still put it back as it was: nothing is left to save.
  if (!unsaved(editor)) return editor.pendingLeave && leaveEditor();
  if (busy) return notDone("saved", STILL_WRITING);
  busy = true;
  const { path, expected } = editor;
  const text = asFile(editor.draft, expected, editor.crlf);
  editor.status = "saving";
  try {
    const { undo } = await api.saveNote(path, expected, text);
    // What was sent, not the file read again: another program's write since must still conflict.
    editor.expected = text;
    editor.status = "idle";
    if (undo.files.length) wroteNote("Saved", "saving", path, undo);
    refresh();
  } catch (error) {
    dropAsked(editor);
    const conflict = error?.error === "changed";
    editor.status = conflict ? "conflict" : "idle";
    editor.kept = error?.kept ?? null;
    if (!conflict) notDone("saved", meaning(error, { path, note: true }));
  } finally {
    busy = false;
  }
  if (app.editor !== editor) return;
  if (editor.pendingLeave && !unsaved(editor)) return leaveEditor();
  await tick();
  // The Save button is off once nothing is unsaved, and the focus it had is nowhere.
  if (document.activeElement === document.body) focusText();
}

/** Puts what the note's file holds now in the editor, in place of the text there. */
export async function reloadEditor() {
  const editor = app.editor;
  try {
    const read = await api.readNote(editor.path);
    if (app.editor !== editor) return;
    app.editor = editorOf(read);
    await tick();
    focusText(0);
  } catch (error) {
    notDone("reloaded", meaning(error, { path: editor.path, note: true }));
  }
}

/**
 * Keeps an editor with nothing unsaved on what its file holds, as when a change is undone or
 * another program saves the note; one whose note is gone closes. Unsaved text stays, and saving it
 * says the file changed.
 */
async function followDisk() {
  const editor = app.editor;
  const expected = editor?.expected;
  const still = () => editor && app.editor === editor && editor.status !== "saving" && editor.expected === expected && !unsaved(editor);
  if (!still()) return;
  let read = null;
  try {
    read = await api.readNote(editor.path, expected);
  } catch (error) {
    // The text on screen is still what was read, and a save that can't be made says why.
    if (error?.error !== "not-found") return;
  }
  if (!still() || read?.text === expected) return;
  dropAsked(editor);
  if (read) return void Object.assign(editor, editorOf(read));
  closeEditor();
  // Not waited for: this runs inside the refresh it asks for one more pass of.
  refresh();
}

/** Says a note's text was written, and offers to undo it. No key: `u` is a letter in the editor. */
function wroteNote(title, undid, path, undo) {
  remember({ undo, undid, text: `“${titleOf(path)}”`, from: null, back: null });
  toast({ title, detail: [mono(path)], actions: [{ ...UNDO, key: null }] });
}

/** Opens the new-note dialog, once unsaved text is saved or let go: the note made opens in the editor. */
export function openNewNote() {
  if (dialogOpen() || !app.summary) return;
  const open = () => (app.newNote = true);
  return unsaved() ? leaveNote(open) : open();
}

export const closeNewNote = () => (app.newNote = false);

/**
 * Makes an empty note at `path`, as typed, and opens it in the editor. The dialog stays open until
 * then, so no key typed meanwhile is taken for a shortcut. Resolves null, or what to tell the
 * person as `addTask`'s `error`.
 */
export async function addNote(path) {
  if (busy) return STILL_WRITING;
  busy = true;
  let made;
  try {
    made = await api.createNote(path);
  } catch (error) {
    return meaning(error, {});
  } finally {
    busy = false;
  }
  await openNote(made.path);
  await startEditing();
  closeNewNote();
  closeSwitcher();
  // Closing, the dialog puts the focus back where it was before it opened.
  await tick();
  focusText();
  wroteNote("Made a note", "making", made.path, made.undo);
  return null;
}

/** Opens the quick switcher, to jump to a note or make one, unless another dialog holds the keys. */
export function openSwitcher() {
  if (dialogOpen() || app.keysOpen || app.firstRun || !app.summary) return;
  app.switcher = { words: "", error: null };
}

export const closeSwitcher = () => (app.switcher = null);

/** Closes the switcher and waits for it to put the focus back where it was, so what comes next can move it. */
async function leaveSwitcher() {
  closeSwitcher();
  await tick();
}

/** Opens the note at `path`, picked in the switcher. */
export async function jumpTo(path) {
  await leaveSwitcher();
  // The keys go to the note, not on into the search it was found without.
  if (document.activeElement?.id === "search") document.activeElement.blur();
  return openNote(path);
}

/**
 * Makes the note named in the switcher, as `addNote` does. Unsaved text is saved or let go first,
 * with the switcher away so that the question is in sight: a refusal then opens it again.
 */
export async function addNamed(words) {
  if (!unsaved()) return addNote(words);
  await leaveSwitcher();
  return leaveNote(async () => {
    const error = await addNote(words);
    if (error) app.switcher = { words, error };
  });
}

/** The notes `addLinkedNote` is making. */
const linking = new Set();

/**
 * Makes the note a link that leads nowhere names (`new_note`, model.rs) and opens it in the editor,
 * or says why not. The second click of a double-click, on a note still being made, does nothing.
 */
export async function addLinkedNote(name) {
  if (linking.has(name)) return;
  linking.add(name);
  try {
    const refused = await addNote(name);
    if (refused) notDone("made", refused);
  } finally {
    linking.delete(name);
  }
}

/** Opens the dialog `name` ("renameNote" or "deleteNote") on the note in the pane, once unsaved text is saved or let go. */
function openNoteDialog(name) {
  if (dialogOpen() || app.view !== "notes" || !app.page) return;
  const { note, linked } = app.page;
  const about = { path: note.path, linked: snap(linked) };
  return leaveNote(() => (app[name] = about));
}

export const openRenameNote = () => openNoteDialog("renameNote");
export const openDeleteNote = () => openNoteDialog("deleteNote");
export const closeNoteDialog = () => (app.renameNote = app.deleteNote = null);

/** What a dialog on a note says of a refusal: nothing to press, as the note is in sight behind it. */
const refusedNote = (error, path) => ({ ...meaning(error, { path, note: true }), actions: [] });

/** Picks the note at `path` in Notes, in place of the one there. `keepShown` then reads it. */
const pickNote = (path) => (app.sel.notes = pickOf(noteRow({ path })));

/** Every place gone through that shows the note at `from` shows it at `to`, where it is now. */
function noteMoved(from, to) {
  for (const { sel } of [app, ...app.past, ...app.future]) if (sel.notes?.place?.path === from) sel.notes = pickOf(noteRow({ path: to }));
}

/**
 * Renames or deletes the note at `path`, as its dialog asked: `write` has the engine do it, then the
 * dialog closes and `show` puts what it answered on screen, and says the path of the note to keep in
 * the pane, if any. Resolves null, or what to tell the person as `addTask`'s `error`. The view is
 * read again either way: a refusal can mean another program changed the note.
 */
async function changeNote(path, write, show) {
  if (busy) return STILL_WRITING;
  busy = true;
  let shown = null;
  try {
    const result = await write();
    closeNoteDialog();
    if (result.undo.files.length) shown = show(result);
    return null;
  } catch (error) {
    return refusedNote(error, path);
  } finally {
    busy = false;
    (shown ? keepShown(shown) : refresh()).then(() => pickedRow()?.scrollIntoView({ block: "nearest" }));
  }
}

/** Takes the note at `from` to the path `to`, as typed, and keeps it in the pane. */
export const renameNote = (from, to) =>
  changeNote(
    from,
    () => api.renameNote(from, to),
    ({ path, undo }) => {
      noteMoved(from, path);
      pickNote(path);
      remember({ undo, undid: "renaming", text: `“${titleOf(from)}”`, from: null, back: null, note: { from: path, to: from } });
      toast({ title: "Renamed", detail: [mono(from), " is now ", mono(path)], actions: [UNDO] });
      return path;
    },
  );

/** Removes the note at `path`: the pick goes to the row that takes its place (`kept`). */
export const deleteNote = (path) =>
  changeNote(
    path,
    () => api.deleteNote(path),
    ({ undo }) => {
      app.inNote = false;
      remember({ undo, undid: "deleting", text: `“${titleOf(path)}”`, from: null, back: null, note: { from: path, to: path } });
      toast({ title: "Deleted", detail: [mono(path)], actions: [UNDO] });
    },
  );

/** What each `PropChange` (model.rs) is called: its toast's title, what Undo undid, what a refusal says wasn't done, and what it is about, from the `name` the engine gives it. */
const PROP_CHANGES = {
  "add-tag": ["Added a tag", "adding a tag to", "added", (name) => `#${name}`],
  "remove-tag": ["Removed a tag", "removing a tag from", "removed", (name) => `#${name}`],
  "add-property": ["Added a property", "adding a property to", "added", (name, { value }) => `${name}: ${value}`],
  "set-property": ["Set a property", "setting a property of", "set", (name, { value }) => `${name}: ${value}`],
  "remove-property": ["Removed a property", "removing a property from", "removed", (name) => name],
};

/**
 * Makes `change` to the frontmatter of the note in the pane, says so and offers to undo it. The
 * note is read again before another change can start, as each is made only to the version shown.
 * Resolves whether the note now says so; why not is told.
 */
export async function editFrontmatter(change) {
  const [title, undid, verb, about] = PROP_CHANGES[change.op];
  if (busy) {
    notDone(verb, STILL_WRITING);
    return false;
  }
  busy = true;
  const { path, rev } = app.page.note;
  try {
    const { undo, name } = await api.editFrontmatter(path, rev, change);
    if (undo.files.length) {
      remember({ undo, undid, text: `“${titleOf(path)}”`, from: null, back: null, note: { from: path, to: path } });
      toast({ title, detail: [mono(about(name, change)), " in ", mono(path)], actions: [UNDO] });
    }
    await keepShown(path);
    return true;
  } catch (error) {
    const said = meaning(error, { path, note: true });
    notDone(verb, said);
    if (said.reread) await refresh();
    return false;
  } finally {
    busy = false;
  }
}

// ---------- opening a mine ----------

/** Where a new mine goes when the person names no folder. */
export const defaultMinesDir = () => app.prefs.settings.mines_dir || app.prefs.xdg_mines_dir;

/** `name` inside `dir`, as a path. */
export function joinFolder(dir, name) {
  const base = dir.trim().replace(/\/+$/, "");
  const leaf = name.trim().replace(/^\/+/, "");
  if (!base) return leaf;
  if (!leaf) return base;
  return `${base}/${leaf}`;
}

/** The mines opened before, newest first, but the one open. */
export const recentMines = () => (app.prefs.settings?.recent ?? []).filter((p) => p && p !== app.ws?.root);

/**
 * Shows the first-run screen: open a mine (`tab` "open") or make one ("new"), saying `why` when
 * the last try failed. `unopened`: which refusal of the engine's that was (mine.rs `Unopened`),
 * `nothing` being the folder that can be made a mine.
 */
export function openFirstRun({ path = "", why = "", unopened = null, tab = "open" } = {}) {
  app.firstRun = { path, why, tab, canInit: unopened === "nothing" };
}

/** Shows the first-run screen with why the mine at `path` didn't open: `error`, as the app's commands reject. */
const notOpened = (path, error) => openFirstRun({ path, why: api.problem(error), unopened: error?.unopened });

/** Asks for another mine to open or make, on the first-run screen. */
export const chooseMine = () => leaveNote(() => openFirstRun({ path: app.ws?.root ?? "" }));

/** Puts the first-run screen away, with what it asked about the text held. */
export function closeFirstRun() {
  app.firstRun = null;
  app.askingClose = false;
}

function reset(ws) {
  stopOpening();
  refusing = { said: "", warnings: [] };
  drawnView = null;
  Object.assign(app, start(app.prefs), { ws, summary: null, contextMenu: null });
}

/** The open mine stopped opening, as when its .lode.toml lost `format = 1`: the first-run screen says why (an `Unopened`). */
function closed(why) {
  const root = app.ws?.root ?? "";
  dropAsked();
  if (unsaved()) {
    const entry = { root, editor: { ...app.editor, status: "idle" } };
    app.held = [...app.held.filter((h) => h.root !== root), entry];
  }
  reset(null);
  dismissWarnings();
  notOpened(root, why);
}

async function finishOpen(ws) {
  await loadPrefs();
  reset(ws);
  const kept = app.held.find((h) => h.root === ws.root);
  if (kept) {
    app.held = app.held.filter((h) => h.root !== ws.root);
    Object.assign(app, { view: "notes", editor: kept.editor, inNote: true });
    app.sel.notes = pickOf(noteRow({ path: kept.editor.path }));
  }
  app.opening = null;
  closeFirstRun();
  dismissWarnings();
  if (ws.unremembered) toast({ kind: "warn", glyph: "alert", title: "Won't reopen this folder next time", detail: ws.unremembered });
  await refresh();
}

/** Opens the mine at `path`; when it can't, the first-run screen says why. */
export async function openFolder(path) {
  try {
    await finishOpen(await api.openWorkspace(path));
  } catch (error) {
    app.opening = null;
    notOpened(path, error);
  }
}

/**
 * Makes `path` a mine and opens it. Resolves null, or `{ error }` in words when it couldn't, which
 * the first-run screen's open tab also says unless the person is on its new-mine tab.
 */
export async function createMine(path) {
  try {
    const ws = await api.createMine(path);
    await finishOpen(ws);
    toast({ glyph: "check", title: `Created mine “${ws.name}”`, detail: [{ mono: ws.root }], timeout: 3500 });
    return null;
  } catch (error) {
    if (app.firstRun?.tab !== "new") notOpened(path, error);
    return { error: api.problem(error) };
  }
}

// ---------- dialogs ----------

/** Opens the settings panel at `tab` ("mine" or "app"; null for the mine's when one is open). */
export function openSettings(tab = null) {
  if (dialogOpen()) return;
  app.settings = { tab };
}

export const closeSettings = () => (app.settings = null);

/** From the settings panel: the mine's settings were saved, so the summary and the inbox are read again. */
export const mineSaved = () => refresh();

/** From the settings panel: open or make another mine. */
export function switchMine() {
  closeSettings();
  chooseMine();
}

/**
 * Asks where a task goes: the places the engine lists (places.rs), `near` the note listed first.
 * Resolves `{ to, label }`, `to` a `Place` (model.rs), or null for today's inbox when `inbox` (its
 * path) is offered; or null when the person closes it. It opens with the first places listed.
 */
export async function openPlacePicker({ title, near = null, inbox = null }) {
  const request = { near, inbox, words: "", limit: SHOWN_PLACES };
  const listed = await api.places(request);
  return new Promise((resolve) => {
    app.placePicker = { title, request, listed, resolve };
  });
}

/** Closes the place picker with the place picked (one of the engine's `PlaceRow`s), or null. */
export function closePlacePicker(place = null) {
  const open = app.placePicker;
  if (!open) return;
  app.placePicker = null;
  open.resolve(place ? { to: snap(place.to), label: place.label } : null);
}

/**
 * Asks when a task happens, starting from `was` (a When). `item`: the task being changed, so the
 * picker lists what saving writes to it; without one it is for a new task of the `words`.
 * Resolves the When, or null when the person closes it.
 */
export function openWhenPicker(was, { item = null, words = "" } = {}) {
  return new Promise((resolve) => {
    app.whenPicker = { was: snap(was), item: item && snap(item), words, resolve };
  });
}

/** Closes the dates picker with the When on screen, as the engine answered for it, or null. */
export function closeWhenPicker(when = null) {
  const open = app.whenPicker;
  if (!open) return;
  app.whenPicker = null;
  open.resolve(when && snap(when));
}

/**
 * Opens the new-task dialog; with `parent` (a task), in Subtasks mode under it. The dialog gets
 * `inbox` (today's inbox's path, null while lode refuses new tasks there and `refusing` says why),
 * `inboxLabel` (what the engine calls it), `daily` (the inbox is a daily note), `fresh` (it doesn't
 * exist yet), `parentStart` and `near` (the note in sight, where the place picker starts).
 */
export async function openNewTask({ parent = null } = {}) {
  if (dialogOpen() || !app.summary) return;
  const { inbox: todays, inbox_label: inboxLabel, refusing: refused = [] } = app.summary;
  const inbox = todays?.path ?? null;
  // Only the engine saying there's no note there makes it new: a failed read is said, not guessed.
  const fresh = !parent && inbox !== null && (await api.note(inbox).catch(failed)) === null;
  // A start the engine couldn't give is said; the dialog then shows none.
  const parentStart = parent ? await api.startsUnder(parent.path, parent.id, NONE).catch(failed) ?? null : null;
  if (dialogOpen()) return;
  app.newTask = { parent: parent && snap(parent), parentStart, inbox, inboxLabel, daily: Boolean(todays?.daily), refusing: [...refused], fresh, near: hereNote() ?? null };
}

export function closeNewTask() {
  app.newTask = null;
  // Closed while asked about unsaved text in the note it goes to, it adds nothing.
  dropAsked();
}

/** The row menu for `item`, at the pointer of the event `e` (a contextmenu). */
export function openContextMenu(e, item) {
  if (item.kind !== "task") return;
  e.preventDefault();
  if (dialogOpen()) return;
  const row = rowOf(item.id);
  if (row) selectRow(row);
  app.contextMenu = { x: e.clientX, y: e.clientY, item: snap(item) };
}

export const closeContextMenu = () => (app.contextMenu = null);

// ---------- what a person can do to a task ----------

const quoted = (item) => `“${plain(item)}”`;
const mono = (text) => ({ mono: text });

/** The SetField Changes (model.rs) that write the fields `when::writes` gives. */
export const setting = (writes) => writes.map(({ name, value }) => ({ op: "set-field", name, value }));

/** Moving a task a step among its siblings, up (-1) or down (1). */
const step = (by, word, side) => ({
  keys: [by < 0 ? "Alt+ArrowUp" : "Alt+ArrowDown"],
  label: `Move ${word} in its note`,
  verb: "moved",
  ask: (item) => neighbour(item, by),
  change: ({ to }) => ({ op: "move", to }),
  said: (before, { item }, { next }) => ({
    title: `Moved ${word}`,
    detail: [quoted(item), ` is now ${side} `, quoted(next), " in ", mono(item.path)],
    undid: "moving",
  }),
});

/**
 * Every action, in the order the keymap and the row menu list them. One with `run` stands alone;
 * the others act on a task: `ask` (when there is one) gets what the change needs, or null to drop
 * it; `change` makes the `Change`, or several written as one; `menu` is its label in the row
 * menu when that isn't `label`, null to leave it out; `said` is the toast and what
 * Undo calls the change. `keys` name keys as `keysOf` (format.js) reads them.
 */
export const ACTIONS = {
  new: { keys: ["n"], label: "New task", run: () => openNewTask() },
  tick: {
    keys: ["x", " "],
    label: "Tick or untick",
    menu: (item) => (item.tick?.refused ? null : tickWord(item)),
    verb: "ticked",
    change: () => ({ op: "toggle" }),
    said: (before, { item, created }) => ({
      title: created ? `Ticked · next one ${whenNext(created)}` : item.done ? "Ticked" : "Unticked",
      detail: [quoted(item), ...written(before, item), created ? " · the next one is a new line above it" : "", " in ", mono(item.path)],
      undid: item.done ? "ticking" : "unticking",
      flash: created?.id,
    }),
  },
  subtask: { keys: ["a"], label: "Add subtask", onTask: (item) => openNewTask({ parent: item }) },
  rewrite: {
    keys: ["r"],
    label: "Edit the words",
    verb: "edited",
    ask: rewrite,
    change: (text) => ({ op: "set-text", text }),
    said: (before, { item }) => ({
      title: "Edited",
      detail: [quoted(item), ", was ", quoted(before), " in ", mono(item.path)],
      undid: "editing",
    }),
  },
  dates: {
    keys: ["d"],
    label: "Dates and repeat",
    verb: "changed",
    async ask(item) {
      const now = await openWhenPicker(whenOf(item), { item, words: plain(item) });
      const writes = now ? (await api.whenWrites(item.id, now)).changes : [];
      return writes.length ? writes : null;
    },
    change: setting,
    said: (before, { item }) => ({
      title: whenSummary(whenOf(item)) || "No date, time or repeat",
      detail: [quoted(item), " · was ", whenSummary(whenOf(before)) || "no date, time or repeat", " · in ", mono(item.path)],
      undid: "changing the dates of",
    }),
  },
  move: {
    keys: ["m"],
    label: "Move to a note or heading",
    verb: "moved",
    async ask(item) {
      const [place, nested] = await Promise.all([openPlacePicker({ title: `Move ${quoted(item)} to`, near: item.path }), nestedIn(item)]);
      return place && { ...place, nested };
    },
    change: ({ to }) => ({ op: "move", to }),
    said: (before, { item }, { label, nested }) => ({
      title: "Moved",
      detail: [quoted(item), along(nested), " to ", label, " · ", mono(item.path)],
      undid: "moving",
    }),
  },
  up: step(-1, "up", "above"),
  down: step(1, "down", "below"),
  cancel: {
    keys: ["Delete", "Backspace"],
    label: "Cancel task",
    verb: "cancelled",
    change: () => ({ op: "set-status", state: "cancelled" }),
    said: (before, { item }) => ({
      title: "Task cancelled",
      glyph: "x",
      detail: [quoted(item), " stays in ", mono(item.path), ", struck through. Query lists every cancelled task."],
      undid: "cancelling",
      actions: [{ label: "Show cancelled", run: () => showQuery(CANCELLED) }],
    }),
  },
  delete: {
    keys: ["Shift+Delete", "Shift+Backspace"],
    label: "Delete task and its subtasks",
    danger: true,
    verb: "deleted",
    ask: async (item) => ({ nested: await nestedIn(item) }),
    change: () => ({ op: "delete" }),
    said: (before, result, { nested }) => ({
      title: "Deleted",
      detail: [quoted(before), along(nested), " taken out of ", mono(before.path)],
      undid: "deleting",
    }),
  },
  undo: { keys: ["u"], label: "Undo the last change, then the one before", run: () => undo() },
};

/** The engine's fixes for the fields of `item` it can't trust (`FieldProblem::fixes`), each once: two problems of one field have the same. */
const fixesOf = (item) => [...new Map((item.problems ?? []).flatMap((p) => p.fixes).map((fix) => [fixWord(fix), fix])).values()];

/**
 * The row menu's entries for `item`: its fields' fixes, `{ name, label, fix }`, then every action
 * the task takes, `{ name, label, key, danger }`.
 */
export const menuEntries = (item) => [
  ...fixesOf(item).map((fix) => ({ name: `fix ${fixWord(fix)}`, label: fixWord(fix), fix })),
  ...Object.entries(ACTIONS)
    .filter(([, action]) => action.change || action.onTask)
    .map(([name, action]) => ({ name, label: action.menu ? action.menu(item) : action.label, key: action.keys[0], danger: Boolean(action.danger) }))
    .filter((entry) => entry.label),
];

/** Makes `fix`, a change the engine named as the way past a refusal, to `item`, as the view holds it now. */
export const fixTask = (item, fix) =>
  edit(
    snap(findItem(item.id) ?? item),
    snap(fix),
    ({ item: after }) => ({
      title: fix.value === null ? `Removed ${fix.name}` : fixWord(fix),
      detail: [quoted(after), " in ", mono(after.path)],
      undid: `changing ${fix.name} of`,
    }),
    "changed",
  );

const UNDO = { label: "Undo", key: "u", glyph: "undo", run: () => undo() };

/** The day a recurring task's next occurrence happens on, as the toast's title says it. */
function whenNext(created) {
  const date = dateOf(created);
  return date ? `${date.word.toLowerCase()} ${shortDate(date.iso)}` : "written";
}

const dayWord = (iso) => (iso === today() ? "today" : shortDate(iso));

/** The done and cancelled dates a change wrote or took out, in words. */
function written(before, after) {
  const marks = [];
  for (const field of ["done", "cancelled"]) {
    const [was, now] = [before.fields?.[field], after.fields?.[field]];
    if (now && now !== was) marks.push(` · marked ${field} ${dayWord(now)}`);
    else if (was && !now) marks.push(` · no longer marked ${field}`);
  }
  return marks;
}

const along = (nested) => (nested ? ` and the ${plural(nested, "item")} under it` : "");

const noteItems = async (path) => (await api.note(path))?.note.items ?? [];

/** How many items are nested under the task, as its note reads now: they go where it goes. */
async function nestedIn(item) {
  const under = new Set([item.id]);
  let n = 0;
  for (const i of await noteItems(item.path)) {
    if (!under.has(i.parent)) continue;
    under.add(i.id);
    n += 1;
  }
  return n;
}

/** Where the task goes to trade places with the next task of its parent and section, `by` -1 above or 1 below. */
async function neighbour(item, by) {
  const items = await noteItems(item.path);
  const siblings = items.filter((i) => i.kind === "task" && i.parent === item.parent && i.section === item.section);
  const at = siblings.findIndex((i) => i.id === item.id);
  const next = at < 0 ? null : siblings[at + by];
  if (!next) return nudge(item.id);
  return { to: { path: item.path, at: { at: by < 0 ? "before" : "after", item: next.id } }, next };
}

/** Every loaded list that holds items. */
const lists = () =>
  [
    app.open,
    ...(app.agenda?.groups.map((g) => g.items) ?? []),
    app.day?.items,
    app.page?.note.items,
    app.found,
    ...(app.foundAgenda?.groups.map((g) => g.items) ?? []),
  ].filter(Boolean);

const findItem = (id) =>
  lists()
    .flat()
    .find((item) => item.id === id);

/** Puts the item as the engine read it back in place of the one each loaded list holds as `id`. */
function patch(id, item) {
  for (const list of lists()) {
    const at = list.findIndex((i) => i.id === id);
    if (at >= 0) list[at] = item;
  }
}

let busy = false;

/** What to tell the person who asks for a change while another is being written. */
const STILL_WRITING = { reason: "lode is still writing the last change", detail: "Try again in a moment." };

/** Does the action `name`: to the task `id` (the picked row's when not given), unless it stands alone. */
export async function act(name, id = pickedRow()?.dataset.item) {
  const action = ACTIONS[name];
  if (action.run) return action.run();
  const found = findItem(id);
  if (busy || found?.kind !== "task") return;
  const before = snap(found);
  settleRewrite();
  const row = rowOf(id);
  if (row) selectRow(row);
  if (action.onTask) return action.onTask(before);
  let asked = null;
  if (action.ask) {
    try {
      asked = await action.ask(before);
    } catch (error) {
      return failed(error);
    }
    if (asked == null || busy) return;
  }
  await edit(before, action.change(asked), (result) => action.said(before, result, asked), action.verb);
}

export const tickTask = (id) => act("tick", id);
export const cancelTask = (id) => act("cancel", id);
export const deleteTask = (id) => act("delete", id);
export const moveTask = (id) => act("move", id);
/** Moves the task a step among its siblings in its note: up (-1) or down (1). */
export const stepTask = (id, by) => act(by < 0 ? "up" : "down", id);
/** Edits the task's words in its row. */
export const editTaskText = (id) => act("rewrite", id);
export const editTaskWhen = (id) => act("dates", id);

/**
 * Makes `change` (or several, saved as one write that the engine makes whole or not at all) to the
 * task `before`: `said(result)` is the toast and what Undo calls the change, `verb` what a refusal
 * says wasn't done. `change` may be a function that asks the engine for the changes, so asking
 * waits for the last write and a refusal is told like the edit's. Day moving a task's time uses it.
 */
export const edit = (before, change, said, verb) =>
  guardOpenNote([before.path, ...[change].flat().map((one) => one.to?.path)], () => makeEdit(before, change, said, verb));

async function makeEdit(before, change, said, verb) {
  if (busy) return;
  busy = true;
  try {
    const changes = [typeof change === "function" ? await change() : change].flat();
    const result = await api.edit({ path: before.path, item: before.id, rev: before.rev, changes });
    await done(said(result), before, result, changes[0].op);
  } catch (error) {
    refused(error, before, verb);
  } finally {
    busy = false;
  }
}

/** Says what a change wrote, offers to undo it, and shows the view as it is now. */
async function done(said, before, { item: after, undo }, op) {
  remember({ undo, undid: said.undid, text: quoted(after), from: after.id, back: before.id });
  toast({ glyph: said.glyph, title: said.title, detail: said.detail, actions: [UNDO, ...(said.actions ?? [])] });
  if (said.flash) flash(said.flash);
  if (op !== "delete") renamed(before.id, after.id);
  if (op !== "delete" && op !== "move") patch(before.id, after);
  if (op === "move" || op === "set-text" || op === "set-field") flash(after.id);
  await tick();
  const row = rowOf(op === "delete" ? before.id : after.id);
  if (app.view === "agenda" && row && (op === "delete" || (after.done && !before.done))) leave(row);
  refresh().then(() => op === "set-field" && rowOf(after.id)?.scrollIntoView({ block: "nearest" }));
}

/**
 * Writes a new task of `text` at `place` (a `Place`, model.rs; today's inbox when null) with the
 * fields of `when` and `priority` on it, in one write, says so and offers to undo it. `label` names
 * the place in the toast. Resolves `{ item }`, or `{ error: { reason, detail?, actions? } }` saying
 * what to tell the person.
 */
export async function addTask(task) {
  const path = task.place?.path ?? app.summary?.inbox?.path;
  const added = await guardOpenNote([path], () => writeTask(task));
  return added ?? { error: { reason: `“${titleOf(path)}” still has unsaved text`, detail: "Save or discard it to add the task there." } };
}

async function writeTask({ text, place = null, label, when = NONE, priority = "" }) {
  if (busy) return { error: STILL_WRITING };
  busy = true;
  try {
    const { changes } = await api.whenWrites(null, snap(when));
    const all = [...setting(changes), ...(priority ? [{ op: "set-field", name: "priority", value: priority }] : [])];
    const made = await api.create({ place: snap(place), text, changes: all });
    const item = made.item;
    remember({ undo: made.undo, undid: "adding", text: quoted(item), from: item.id, back: null });
    toast({ title: "Added", detail: [quoted(item), " to ", label, " · ", mono(item.path)], actions: [UNDO] });
    flash(item.id);
    refresh().then(() => {
      const row = rowOf(item.id);
      if (!row) return;
      selectRow(row);
      row.scrollIntoView({ block: "nearest" });
    });
    return { item };
  } catch (error) {
    const said = meaning(error, { path: place?.path ?? app.summary?.inbox?.path });
    if (said.reread) refresh();
    return { error: said };
  } finally {
    busy = false;
  }
}

/** Undo goes back through this many changes. */
const UNDOS = 50;

/**
 * Keeps a change's `Undo` on top of the ones before it. Each puts its files back only while they
 * hold what that change wrote, so undoing from the top down puts every file back a step at a time.
 */
function remember(entry) {
  app.undos.push({ ...entry, paths: entry.undo.files.map((file) => file.path) });
  app.undos.splice(0, app.undos.length - UNDOS);
}

/**
 * Puts back every file the newest change not undone yet wrote, as its `Undo` says, and picks the
 * task it put back, or in Notes the note it renamed or deleted. The keys wait until the view shows
 * it, so the next one can't act on the row that slid into its place meanwhile.
 */
export async function undo() {
  if (busy) return;
  const newest = app.undos.at(-1);
  if (!newest)
    return toast({ glyph: "undo", title: "Nothing to undo", detail: "lode undoes what it changed since this folder was opened, newest first.", timeout: 3500 });
  return guardOpenNote(newest.paths, () => putBack(newest));
}

async function putBack(newest) {
  // Saved when asked about it, the unsaved text is the newest change now, and undoing that would
  // take it away: its notice offers to.
  if (busy || app.undos.at(-1) !== newest) return;
  const last = snap(newest);
  app.undos.pop();
  busy = true;
  try {
    await api.undo(last.undo);
    if (last.back) {
      renamed(last.from, last.back);
      flash(last.back);
    }
    if (last.note) noteMoved(last.note.from, last.note.to);
    if (last.note && app.view === "notes" && !app.editor) {
      navigate(() => pickNote(last.note.to));
      await keepShown(last.note.to);
    } else {
      await refresh();
    }
    if (last.note) pickedRow()?.scrollIntoView({ block: "nearest" });
    const row = last.back && rowOf(last.back);
    if (row) {
      selectRow(row);
      row.scrollIntoView({ block: "nearest" });
    }
    const paths = last.paths.flatMap((path, i) => [i ? ", " : " in ", mono(path)]);
    const more = app.undos.length ? [UNDO] : [];
    toast({ glyph: "undo", title: "Put back", detail: [`Undid ${last.undid} ${last.text}`, ...paths], actions: more, timeout: 4000 });
  } catch (error) {
    stale(error, last);
  } finally {
    busy = false;
  }
}

/**
 * Says why the engine wouldn't undo `last`, and forgets it with every older change to the same
 * files: each of those expects the files as a change after it left them, which can't come back.
 */
function stale(error, last) {
  const gone = app.undos.filter((entry) => entry.paths.some((path) => last.paths.includes(path)));
  app.undos = app.undos.filter((entry) => !gone.includes(entry));
  const changed = error?.error === "changed";
  const path = changed ? error.what : last.paths[0];
  const detail = error?.kept
    ? keptSaid(path, error.kept)
    : changed
      ? [
          "Another program saved ",
          mono(path),
          " after that change, and putting the note back would lose what it wrote. lode wrote nothing.",
          gone.length ? ` The ${plural(gone.length, "older change")} to it can't be undone either.` : "",
        ]
      : sentence(meaning(error, { path }).reason);
  // The toast of the change offers to undo it, and its button would now undo an older one instead.
  remove((t) => t.kind === "ok");
  toast({
    kind: "warn",
    glyph: "alert",
    title: `Can't undo ${last.undid} ${last.text}`,
    detail,
    actions: [{ label: "Show note", run: () => openNote(path) }],
  });
  refresh();
}

/** lode keeps no redo: an `Undo` holds what a file was, not what the change made it. */
export const noRedo = () =>
  toast({ glyph: "undo", title: "lode doesn't redo", detail: "Make the change again, and u undoes it as before.", timeout: 3500 });

/** The rows sliding out of the agenda, each with its animation once it has started. */
const leaving = new Map();

/** A row the agenda no longer holds strikes through, then slides out before the agenda is drawn again. */
function leave(row) {
  row.classList.add("ticking");
  leaving.set(row, null);
  hold(700);
  setTimeout(() => {
    if (!leaving.has(row)) return;
    const out = { height: "0px", opacity: 0, paddingTop: "0px", paddingBottom: "0px", marginTop: "0px" };
    leaving.set(row, row.animate([{ height: `${row.offsetHeight}px`, opacity: 1 }, out], { duration: 240, easing: "ease", fill: "forwards" }));
  }, 420);
}

/**
 * A row that was sliding out but is drawn again stands as it was: its task came back before the
 * agenda was drawn without it, as when the change is undone at once. Its element is the same one,
 * so it would stay struck through, folded to nothing.
 */
function stayed() {
  for (const [row, slide] of leaving) {
    if (!row.isConnected) continue;
    row.classList.remove("ticking");
    slide?.cancel();
  }
  leaving.clear();
}

/** Shakes the task's row: nothing was written. Returns null, so an `ask` can drop its change with it. */
export function nudge(id) {
  const row = rowOf(id);
  row?.classList.remove("shake");
  void row?.offsetWidth;
  row?.classList.add("shake");
  return null;
}

/** Asks for the task's new words in its row. Resolves them, or null when the person lets it be. */
function rewrite(item) {
  return new Promise((resolve) => {
    app.rewrite = { id: item.id, text: item.text, was: item.text, done: resolve };
    tick().then(() => {
      const input = document.getElementById("rewrite");
      input?.focus();
      input?.setSelectionRange(input.value.length, input.value.length);
    });
  });
}

/** Ends editing the task's words, with `text` when given and changed. False when none was being edited. */
export function settleRewrite(text = null) {
  const editing = app.rewrite;
  if (!editing) return false;
  app.rewrite = null;
  editing.done(text === editing.was ? null : text);
  return true;
}

const inEditor = (item) => ({
  label: "Open in editor",
  key: "e",
  glyph: "edit",
  run: () => api.openInEditor(item.path).catch(failed),
});

/** What became of the note at `path` when another program wrote it while lode did, and its text is `kept` aside. */
const keptSaid = (path, kept) => `Another program saved ${path} while lode was writing it. The note may hold lode's text; what the other program wrote is kept in ${kept}.`;

/** What each `EditError` (model.rs) means to the person, and whether the view is read again. */
const REFUSALS = {
  changed: (e, item) => ({
    reason: `“${titleOf(item.path)}” changed since lode read it`,
    detail: e.kept
      ? keptSaid(item.path, e.kept)
      : ["Another program saved ", mono(item.path), ", so lode wrote nothing. The view now shows the note as it is; try again if you still mean to."],
    actions: [{ label: "Show note", run: () => openNote(item.path) }],
    reread: true,
  }),
  "not-found": (e, item) => ({
    reason: item.note ? `there's no ${item.path} any more` : item.id ? "the task isn't in its note any more" : "the place to put it isn't there any more",
    detail: "Another program changed or removed it, so lode wrote nothing.",
    reread: true,
  }),
  exists: (e) => ({ reason: `there's already a file at ${e.what}`, detail: "lode left it as it is. Pick another name or folder." }),
  refused: (e, item) => ({
    reason: "lode can't make this change",
    detail: sentence(e.why),
    actions: [...(e.fixes ?? []).map((fix) => ({ label: fixWord(fix), run: () => fixTask(item, fix) })), ...(item.path ? [inEditor(item)] : [])],
  }),
  "read-back": (e) => ({ reason: "the change didn't read back as meant", detail: `${sentence(e.why)} lode wrote nothing.` }),
  io: (e, item) => ({ reason: `lode couldn't read or write the ${item.image ? "image" : "note"}`, detail: sentence(e.why) }),
};

/** What to tell the person about a rejected change to `item` (a task, `{ path }` for a new one, `{ path, note: true }` for a whole note, or `{ image: true }`). */
const meaning = (error, item) => REFUSALS[error?.error]?.(error, item) ?? { reason: api.problem(error) };

/** Warns that something wasn't done, and why (`said`, from `meaning`). */
const notDone = (verb, said) => toast({ kind: "warn", glyph: "alert", title: told(verb, said), detail: said.detail, actions: said.actions });

function refused(error, item, verb) {
  const said = meaning(error, item);
  notDone(verb, said);
  if (!said.reread) return nudge(item.id);
  if (item.id) flash(item.id);
  refresh();
}

// ---------- starting and closing ----------

/**
 * Holds the window open while there is unsaved text, and asks about it: the editor's as leaving its
 * note does, then what `app.held` keeps. What is open over the note's bar closes; the new-task
 * dialog stays, as it shows the bar itself.
 */
function askToClose(e) {
  if (!hasUnsaved()) return;
  e.preventDefault();
  app.keysOpen = false;
  closeSettings();
  closeSwitcher();
  closeContextMenu();
  closePlacePicker();
  closeWhenPicker();
  if (unsaved()) leaveNote(() => (app.held.length ? askAboutHeld() : closeWindow()));
  else askAboutHeld();
}

/** Closes the window without asking, letting go of any text still held. */
export const closeWindow = () => api.destroyWindow().catch(failed);

/**
 * Asks on the first-run screen whether to close the window over the text held. Over another mine it
 * opens at the first held text's mine, which brings it back; a dialog would hide it, so it closes.
 */
function askAboutHeld() {
  closeNewTask();
  closeNewNote();
  closeNoteDialog();
  if (!app.firstRun) openFirstRun({ path: app.held[0].root });
  app.askingClose = true;
}

/** Keeps the window open: back to the mine on screen, or to the first-run screen when none is open. */
export function keepOpen() {
  if (app.ws) closeFirstRun();
  else app.askingClose = false;
}

let started = false;

/** Listens for the engine and the window, reads the app's settings and opens the mine lode last had open. */
export async function init() {
  if (started) return;
  started = true;
  try {
    window.addEventListener("focus", () => refresh());
    api.onCloseRequested(askToClose);
    // A page loaded again shows no bar: the webview asks instead.
    window.addEventListener("beforeunload", (e) => {
      if (!hasUnsaved()) return;
      e.preventDefault();
      e.returnValue = "";
    });
    api.onChanged(() => refresh());
    api.onClosed((e) => closed(e.payload));
    api.onDrag({
      enter: () => (app.dropping = true),
      leave: () => (app.dropping = false),
      drop(paths) {
        app.dropping = false;
        if (dropsIntoNote()) return droppedOnNote(paths);
        if (paths.length === 1) leaveNote(() => openFolder(paths[0]));
        else toast({ kind: "warn", glyph: "alert", title: "Drop one folder at a time", timeout: 4000 });
      },
    });
    await loadPrefs();
    if (app.prefs.unreadable)
      toast({ kind: "warn", glyph: "alert", title: "App settings couldn't be read; using the defaults", detail: sentence(app.prefs.unreadable) });
    const path = await api.startup();
    if (!path) return openFirstRun();
    app.opening = path;
    await openFolder(path);
  } catch (error) {
    failed(error);
  }
}
