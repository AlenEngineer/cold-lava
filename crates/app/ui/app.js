// The window: which view shows, keeping it current, opening a workspace, and the keys.

import * as api from "./api.js";
import { dismiss, fill, h, takeAction, toast } from "./dom.js";
import { failed, noteHref } from "./items.js";
import { agenda } from "./views/agenda.js";
import { note } from "./views/note.js";
import { notes } from "./views/notes.js";
import { query } from "./views/query.js";
import { loadNotes, opened, reread, ws } from "./workspace.js";

const VIEWS = { agenda, notes, note, query };
const main = document.getElementById("main");
const opener = document.getElementById("opener");
const folderInput = document.getElementById("open-path");
const help = document.getElementById("help");
let view = null;

/** The address after `#`: `/agenda`, `/notes?q=…`, `/note/<path>`, `/query?…`. */
function route() {
  const [where, search = ""] = (location.hash.slice(1) || "/agenda").split("?");
  const [, name = "", ...rest] = where.split("/");
  return {
    name: VIEWS[name] ? name : "agenda",
    arg: rest.length ? decodeURIComponent(rest.join("/")) : null,
    params: new URLSearchParams(search),
  };
}

async function show() {
  if (!ws.root) return;
  const here = route();
  for (const link of document.querySelectorAll("nav a")) {
    const current = link.dataset.view === (here.name === "note" ? "notes" : here.name);
    if (current) link.setAttribute("aria-current", "page");
    else link.removeAttribute("aria-current");
  }
  fill(main);
  main.scrollTop = 0;
  view = VIEWS[here.name](main, here);
  await view.refresh().catch(failed);
}

let refreshing = false;
let again = false;

/** Reads everything on screen again; calls that arrive meanwhile make one more pass. */
async function refreshAll() {
  if (!ws.root) return;
  if (refreshing) {
    again = true;
    return;
  }
  refreshing = true;
  try {
    do {
      again = false;
      await loadNotes();
      showCounts();
      await keepingFocus(() => view?.refresh());
    } while (again);
  } catch (error) {
    failed(error);
  } finally {
    refreshing = false;
  }
}

/** Runs `work`, which may redraw the view, and puts focus back on the same row, or the next. */
async function keepingFocus(work) {
  const navigable = () => [...main.querySelectorAll("[data-nav]")];
  const before = document.activeElement;
  const key = before?.dataset?.key;
  const at = navigable().indexOf(before);
  await work();
  if (!before || before.isConnected) return;
  const rows = navigable();
  const same = key ? rows.find((el) => el.dataset.key === key) : null;
  (same ?? rows[Math.min(at, rows.length - 1)])?.focus({ preventScroll: true });
}

function showCounts() {
  let open = 0;
  for (const row of ws.notes.values()) open += row.open;
  document.getElementById("count-agenda").textContent = open > 0 ? open.toLocaleString() : "";
  document.getElementById("count-notes").textContent = ws.notes.size.toLocaleString();
}

function showWorkspace() {
  document.getElementById("ws-name").textContent = ws.name;
  document.getElementById("ws-path").textContent = ws.root;
  document.getElementById("switch").title = `${ws.root}\nOpen another folder`;
  const unwatched = document.getElementById("unwatched");
  unwatched.hidden = !ws.unwatched;
  unwatched.title = ws.unwatched ?? "";
  showCounts();
}

function askForFolder(path = "", why = "") {
  opener.hidden = false;
  folderInput.value = path;
  document.getElementById("open-problem").textContent = why;
  document.getElementById("open-cancel").hidden = !ws.root;
  folderInput.focus();
  folderInput.select();
}

async function openFolder(path) {
  const switching = Boolean(ws.root);
  opener.classList.add("busy");
  document.getElementById("open-problem").textContent = "";
  try {
    opened(await api.openWorkspace(path));
    await loadNotes();
    showWorkspace();
    opener.hidden = true;
    if (switching) history.replaceState(null, "", "#/agenda");
    await show();
  } catch (error) {
    askForFolder(path, api.problem(error));
  } finally {
    opener.classList.remove("busy");
  }
}

function go(hash) {
  if (location.hash !== hash) location.hash = hash;
}

/** Moves focus to the next row (`by` 1) or the one before (-1); false when there are none. */
function step(by) {
  const rows = [...main.querySelectorAll("[data-nav]")];
  if (!rows.length) return false;
  const at = rows.indexOf(document.activeElement);
  const next = at < 0 ? rows[by > 0 ? 0 : rows.length - 1] : rows[Math.min(rows.length - 1, Math.max(0, at + by))];
  next.focus({ preventScroll: true });
  next.scrollIntoView({ block: "nearest" });
}

function focusSearch() {
  const field = main.querySelector("[data-search]");
  if (field) field.focus();
  else go("#/notes");
}

/** The note on screen, or the one the focused row is in. */
function noteHere() {
  return view?.path ?? document.activeElement?.closest?.("[data-path]")?.dataset.path;
}

function withNote(open) {
  const path = noteHere();
  if (!path) return false;
  open(path).catch(failed);
}

const KEYS = {
  1: () => go("#/agenda"),
  2: () => go("#/notes"),
  3: () => go("#/query"),
  "/": focusSearch,
  j: () => step(1),
  ArrowDown: () => step(1),
  k: () => step(-1),
  ArrowUp: () => step(-1),
  o: () => withNote(api.openInObsidian),
  e: () => withNote(api.openInEditor),
  z: () => takeAction("z"),
  Backspace: () => history.back(),
  "?": () => help.showModal(),
  Escape: dismiss,
};

function onKey(event) {
  if (!opener.hidden) {
    if (event.key === "Escape" && ws.root) opener.hidden = true;
    return;
  }
  if (help.open) return;
  const target = event.target;
  if ((event.ctrlKey || event.metaKey) && (event.key === "k" || event.key === "o")) {
    event.preventDefault();
    focusSearch();
    return;
  }
  if (event.altKey && event.key === "ArrowLeft") {
    history.back();
    return;
  }
  if (event.ctrlKey || event.metaKey || event.altKey) return;
  if (target.matches("input:not([type=checkbox]), select, textarea")) {
    if (event.key === "Escape") target.blur();
    return;
  }
  if (event.key === "Enter" && target.matches(".box")) {
    const path = target.closest("[data-path]")?.dataset.path;
    if (path && path !== view?.path) go(noteHref(path));
    return;
  }
  const act = KEYS[event.key];
  if (act && act() !== false) event.preventDefault();
}

async function start() {
  window.addEventListener("hashchange", show);
  window.addEventListener("focus", refreshAll);
  window.addEventListener("keydown", onKey);
  reread.addEventListener("stale", refreshAll);
  api.onChanged(refreshAll);

  const drop = document.getElementById("drop");
  api.onDrag({
    enter: () => (drop.hidden = false),
    leave: () => (drop.hidden = true),
    drop(paths) {
      drop.hidden = true;
      if (paths.length === 1) openFolder(paths[0]);
      else if (paths.length > 1) toast("Drop one folder at a time.");
    },
  });

  document.getElementById("open-form").addEventListener("submit", (event) => {
    event.preventDefault();
    openFolder(folderInput.value);
  });
  document.getElementById("open-cancel").addEventListener("click", () => (opener.hidden = true));
  document.getElementById("switch").addEventListener("click", () => askForFolder(ws.root));
  document.getElementById("keys").addEventListener("click", () => help.showModal());

  const path = await api.startup();
  if (!path) return askForFolder();
  fill(main, h("div", { class: "page" }, h("p", { class: "lede" }, `Opening ${path}…`)));
  await openFolder(path);
}

start().catch(failed);
