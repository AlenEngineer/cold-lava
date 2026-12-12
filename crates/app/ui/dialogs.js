// The window's dialogs: the place picker (the end of a note, or last under one of its headings),
// the new-task dialog and the row menu, and the stack every dialog opens on (when.js's too). While
// one is open the window behind it is inert and the keys are the dialog's; a picker opens over the
// new-task dialog, which waits hidden.

import { add } from "./actions.js";
import * as api from "./api.js";
import { S, paintSel, picked } from "./app.js";
import { combo, fold, h, icon, kbd, mono } from "./dom.js";
import { failed } from "./items.js";
import { NONE, pickWhen, summary } from "./when.js";

const stack = [];

export const dialogOpen = () => stack.length > 0;

export function open(root) {
  stack.at(-1)?.setAttribute("hidden", "");
  stack.push(root);
  document.body.append(root);
  document.getElementById("app").inert = true;
}

export function close(root) {
  root.remove();
  stack.splice(stack.indexOf(root), 1);
  const under = stack.at(-1);
  if (under) {
    under.hidden = false;
    return;
  }
  document.getElementById("app").inert = false;
  if (!document.activeElement || document.activeElement === document.body) paintSel();
}

const handlersOf = new WeakMap();

/**
 * Keys a dialog answers itself, so the window's own keys don't see them too. They reach the
 * top dialog wherever focus is: after a click outside its fields, focus sits on the page.
 */
export function keys(root, handlers) {
  handlersOf.set(root, handlers);
}

document.addEventListener(
  "keydown",
  (e) => {
    const top = stack.at(-1);
    const handle = top && handlersOf.get(top)?.[e.key];
    if (!handle || handle(e) === false) return;
    e.preventDefault();
    e.stopPropagation();
  },
  true,
);

export const head = (title, shut) =>
  h(
    "h2",
    {},
    h("span", { text: title }),
    h("button", { class: "btn ghost", type: "button", "aria-label": "Close", onclick: shut }, kbd("Esc")),
  );

/** Rows the picker draws at most; typing narrows the rest down. */
const SHOWN = 80;

/**
 * Every note, its own note first, each followed by its headings: where a task can go. A heading
 * that only repeats the note's title is left out, since last under it is the note's end.
 */
function places(notes, headings, near, inbox) {
  const under = new Map();
  const titles = new Map(notes.map((note) => [note.path, fold(note.title)]));
  for (const x of headings) {
    if (x.level === 1 && fold(x.text) === titles.get(x.path)) continue;
    if (!under.has(x.path)) under.set(x.path, []);
    under.get(x.path).push(x);
  }
  const first = (note) => (note.path === near ? 0 : 1);
  const out = inbox ? [{ inbox: true, to: null, label: "the inbox", path: inbox, find: fold(`inbox ${inbox}`) }] : [];
  for (const note of [...notes].sort((a, b) => first(a) - first(b) || a.path.localeCompare(b.path))) {
    const end = { to: { path: note.path, at: { at: "end" } }, label: note.title, path: note.path, find: fold(note.path) };
    out.push(end);
    const own = (under.get(note.path) ?? []).sort((a, b) => a.line - b.line);
    const top = Math.min(...own.map((x) => x.level));
    for (const x of own) {
      out.push({
        to: { path: note.path, at: { at: "in-section", heading: x.id } },
        label: `${note.title} › ${x.text}`,
        path: note.path,
        heading: x,
        depth: Math.min(x.level - top, 3),
        note: end,
        find: fold(`${note.path} ${x.text}`),
      });
    }
  }
  return out;
}

/** The places that hold every word typed, each heading with its note above it. */
function matching(all, typed) {
  const words = fold(typed).split(/\s+/).filter(Boolean);
  if (!words.length) return all;
  const kept = new Set();
  for (const place of all) {
    if (!words.every((word) => place.find.includes(word))) continue;
    kept.add(place);
    if (place.note) kept.add(place.note);
  }
  return all.filter((place) => kept.has(place));
}

const folderOf = (path) => (path.includes("/") ? path.slice(0, path.lastIndexOf("/") + 1) : "");

function placeRow(place) {
  if (place.heading)
    return h(
      "li",
      { class: `heading d${place.depth}`, role: "option" },
      h("span", { class: "lvl", text: `H${place.heading.level}` }),
      h("span", { class: "t", text: place.heading.text }),
    );
  return h(
    "li",
    { class: "file", role: "option" },
    icon(place.inbox ? "inbox" : "notes", "sm"),
    h("span", { class: "t", text: place.inbox ? "Inbox" : place.label }),
    h("span", { class: "where mono", text: place.inbox ? place.path : folderOf(place.path) }),
  );
}

/**
 * Asks where a task goes. Resolves `{ to, label }`, `to` a `Place` (model.rs), or null for today's
 * inbox when `inbox` (its path) is offered; or null when the person closes it.
 */
export async function pickPlace({ title, near, inbox = null }) {
  const [notes, headings] = await Promise.all([api.notes(), api.query({ kind: "heading" })]);
  const all = places(notes, headings, near, inbox);
  return new Promise((resolve) => {
    let shown = [];
    let at = 0;
    const input = h("input", {
      class: "input",
      id: "pick-filter",
      placeholder: "Find a note or heading",
      spellcheck: "false",
      autocomplete: "off",
      "aria-label": "Find a note or heading",
    });
    const list = h("ul", { class: "places", role: "listbox", "aria-label": "Places" });
    const more = h("p", { class: "more" });
    const finish = (place) => {
      close(root);
      resolve(place ? { to: place.to, label: place.label } : null);
    };
    const root = h(
      "div",
      { class: "overlay top" },
      h(
        "div",
        { class: "dialog picker", role: "dialog", "aria-modal": "true", "aria-label": title },
        head(title, () => finish(null)),
        h("p", { class: "lead", text: "A note puts it at the note's end; a heading, last under that heading." }),
        h("div", { class: "find" }, icon("search", "sm"), input),
        list,
        more,
        h(
          "div",
          { class: "hints" },
          h("span", {}, kbd("↑", "↓"), "choose"),
          h("span", {}, kbd("Enter"), "put it there"),
          h("span", {}, kbd("Esc"), "close"),
        ),
      ),
    );
    const paint = () => {
      [...list.children].forEach((li, i) => li.classList.toggle("selected", i === at));
      list.children[at]?.scrollIntoView({ block: "nearest" });
    };
    const draw = () => {
      shown = matching(all, input.value).slice(0, SHOWN + 1);
      at = 0;
      const rows = shown.slice(0, SHOWN).map((place, i) => {
        const li = placeRow(place);
        li.addEventListener("click", () => finish(place));
        li.addEventListener("mousemove", () => {
          if (at === i) return;
          at = i;
          paint();
        });
        return li;
      });
      list.replaceChildren(...rows);
      more.textContent =
        shown.length > SHOWN ? "There are more: type to narrow them down." : rows.length ? "" : "No note or heading holds those words.";
      paint();
    };
    const by = (n) => () => {
      at = Math.max(0, Math.min(list.children.length - 1, at + n));
      paint();
    };
    input.addEventListener("input", draw);
    keys(root, {
      ArrowDown: by(1),
      ArrowUp: by(-1),
      Enter: () => shown[at] && finish(shown[at]),
      Escape: () => finish(null),
      Tab: () => {},
    });
    root.addEventListener("mousedown", (e) => {
      if (e.target === root) finish(null);
    });
    open(root);
    draw();
    input.focus();
  });
}

/** The note the person is looking at: the one open in Notes, else the picked row's. */
const here = () => (S.view === "notes" ? S.page?.note.path : picked()?.dataset.path);

/**
 * Asks for a new task's words, when it happens (no day unless one is picked) and where it goes
 * (today's inbox unless another place is picked), and adds it.
 */
export async function newTask() {
  if (dialogOpen() || !S.summary) return;
  // Absent while lode refuses new tasks in the inbox; adding there says why.
  const inbox = S.summary.inbox ?? null;
  // Only the engine saying there's no note there makes it new: a failed read is said, not guessed.
  const fresh = inbox !== null && (await api.note(inbox).catch(failed)) === null;
  if (dialogOpen()) return;
  let place = null;
  let when = NONE;
  const text = h("input", {
    class: "input",
    id: "new-text",
    placeholder: "What needs doing?",
    spellcheck: "false",
    autocomplete: "off",
    "aria-label": "The new task",
  });
  const dates = h("button", { class: "when-btn", type: "button", title: "Dates, times and repeat (↑)", onclick: () => date() });
  const dest = h("button", { class: "dest", type: "button", title: "Put it somewhere else (↓)", onclick: () => choose() });
  const daily = S.ws.settings?.inbox?.kind === "daily";
  const inboxSaid = h("p", {
    class: inbox ? "tip" : "tip refused",
    text: inbox
      ? `The inbox is ${daily ? "today's daily note" : "the note new tasks go to"}, unless you pick another place.`
      : "lode can't follow the inbox's settings in .lode.toml, so it adds nothing to the inbox until they're fixed. Pick another place.",
  });
  const err = h("div", { class: "err", role: "alert" });
  const shut = () => close(root);
  const form = h(
    "form",
    { class: "dialog compose", role: "dialog", "aria-modal": "true", "aria-label": "New task", autocomplete: "off" },
    head("New task", shut),
    text,
    h("p", { class: "tip", text: "#tags and [[links]] work as in Obsidian." }),
    h(
      "div",
      { class: "opts" },
      h("span", { class: "muted", text: "When" }),
      dates,
      h("span", { class: "muted" }, kbd("↑"), " dates and repeat"),
      h("span", { class: "muted", text: "Goes to" }),
      dest,
      h("span", { class: "muted" }, kbd("↓"), " somewhere else"),
    ),
    inboxSaid,
    err,
    h("div", { class: "foot" }, h("button", { class: "btn primary", type: "submit" }, "Add task", kbd("Enter"))),
  );
  const root = h("div", { class: "overlay top" }, form);
  const paint = () => {
    const said = summary(when);
    dates.replaceChildren(icon("cal", "sm"), h("span", { class: said ? "t" : "t none", text: said || "No date" }), icon("p-down", "sm"));
    dest.replaceChildren(
      ...[
        icon(place ? "notes" : "inbox", "sm"),
        h("span", { class: "t", text: place ? place.label : "Inbox" }),
        (place || inbox) && mono(place ? place.to.path : inbox),
        !place && fresh && h("span", { class: "chip", text: "new note" }),
        !place && !inbox && h("span", { class: "chip refused", text: "refused" }),
        icon("p-down", "sm"),
      ].filter(Boolean),
    );
    inboxSaid.hidden = Boolean(place);
  };
  const date = async () => {
    const picked = await pickWhen(when, { words: text.value.trim() }).catch(failed);
    if (picked) when = picked;
    paint();
    text.focus();
  };
  const choose = async () => {
    const picked = await pickPlace({ title: "Add the task to", near: here(), inbox }).catch(failed);
    if (picked) place = picked.to ? picked : null;
    paint();
    text.focus();
  };
  form.addEventListener("submit", async (e) => {
    e.preventDefault();
    const words = text.value.trim();
    if (!words) {
      err.replaceChildren(icon("alert", "sm"), h("span", { text: "Type what needs doing first: a task needs words." }));
      text.classList.remove("shake");
      void text.offsetWidth;
      text.classList.add("shake");
      return text.focus();
    }
    err.replaceChildren();
    const problem = await add(words, place?.to ?? null, place ? place.label : "the inbox", when);
    if (!problem) return shut();
    err.replaceChildren(icon("alert", "sm"), h("span", {}, h("b", { text: `Not added: ${problem.reason}.` }), " ", problem.detail ?? ""));
    text.focus();
  });
  keys(root, {
    Escape: shut,
    ArrowDown: (e) => (e.target === text ? void choose() : false),
    ArrowUp: (e) => (e.target === text ? void date() : false),
  });
  root.addEventListener("mousedown", (e) => {
    if (e.target === root) shut();
  });
  paint();
  open(root);
  text.focus();
}

/** A menu of `entries` (`{ label, key, danger, run }`) at the pointer. */
export function popup(x, y, entries) {
  if (dialogOpen()) return;
  const buttons = entries.map((entry) =>
    h(
      "button",
      {
        class: entry.danger ? "danger" : null,
        type: "button",
        role: "menuitem",
        onclick: () => {
          close(layer);
          entry.run();
        },
      },
      h("span", { text: entry.label }),
      h("span", { class: "k" }, combo(entry.key)),
    ),
  );
  const box = h(
    "div",
    { class: "menu", role: "menu" },
    buttons.map((button, i) => [entries[i].danger && i ? h("hr") : null, button]),
  );
  const layer = h("div", { class: "menu-layer" }, box);
  const focus = (n) => () => {
    const at = buttons.indexOf(document.activeElement);
    buttons[(at + n + buttons.length) % buttons.length].focus();
  };
  keys(layer, { Escape: () => close(layer), ArrowDown: focus(1), ArrowUp: focus(-1), Tab: () => {} });
  for (const type of ["mousedown", "contextmenu"])
    layer.addEventListener(type, (e) => {
      if (e.target !== layer) return;
      e.preventDefault();
      close(layer);
    });
  open(layer);
  box.style.setProperty("left", `${Math.max(8, Math.min(x, innerWidth - box.offsetWidth - 8))}px`);
  box.style.setProperty("top", `${Math.max(8, Math.min(y, innerHeight - box.offsetHeight - 8))}px`);
  buttons[0].focus();
}
