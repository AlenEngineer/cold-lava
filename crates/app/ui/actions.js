// What a person can do to a task, in one table: the keys that do it, what the keymap and the row
// menu call it, what it asks for first, and the Changes it sends (model.rs). Then running one, or a
// view's own change (Day moving a task's time): saying what it wrote, offering to undo it, and
// saying why the engine refused it.

import * as api from "./api.js";
import { S, flash, hold, openNote, picked, refresh, render, renamed, rowOf, select } from "./app.js";
import { newTask, pickPlace, popup } from "./dialogs.js";
import { h, kbd, mono, plural, toast } from "./dom.js";
import { dateOf, failed, plain, shortDate, titleOf } from "./items.js";
import { NONE, edits, pickWhen, summary, texts, token, whenOf } from "./when.js";

const quoted = (item) => `“${plain(item)}”`;

/** The SetField Changes (model.rs) that write the fields `edits` gives. */
const setting = (writes) => writes.map(({ name, value }) => ({ op: "set-field", name, value }));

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
 * it; `change` makes the `Change`, or several sent one after another; `said` is the toast and what
 * Undo calls the change.
 */
export const ACTIONS = {
  new: { keys: ["n"], label: "New task", run: () => newTask() },
  tick: {
    keys: ["x", " "],
    label: "Tick or untick",
    menu: (item) => (item.done ? "Untick" : "Tick"),
    verb: "ticked",
    change: () => ({ op: "toggle" }),
    said: (before, { item, created }) => ({
      title: created ? `Ticked · next one ${when(created)}` : item.done ? "Ticked" : "Unticked",
      detail: [quoted(item), written(before, item), next(created), " in ", mono(item.path)],
      undid: item.done ? "ticking" : "unticking",
    }),
  },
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
      const was = whenOf(item);
      const now = await pickWhen(was, { item, words: plain(item) });
      const writes = now ? edits(item, was, now) : [];
      return writes.length ? writes : null;
    },
    change: setting,
    said: (before, { item }, writes) => {
      const { set, out } = texts(writes);
      return {
        title: summary(whenOf(item)) || "No date, time or repeat",
        detail: [
          quoted(item),
          set.length ? [" · wrote ", mono(set.join(" "))] : null,
          out.length ? [" · took out ", mono(out.join(" "))] : null,
          " in ",
          mono(item.path),
        ],
        undid: "changing the dates of",
      };
    },
  },
  move: {
    keys: ["m"],
    label: "Move to a note or heading",
    verb: "moved",
    async ask(item) {
      const [place, nested] = await Promise.all([pickPlace({ title: `Move ${quoted(item)} to`, near: item.path }), nestedIn(item)]);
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
    label: "Cancel, keeping the line",
    verb: "cancelled",
    change: () => ({ op: "cancel" }),
    said: (before, { item }) => ({
      title: "Cancelled",
      detail: [quoted(item), written(before, item), " in ", mono(item.path)],
      undid: "cancelling",
    }),
  },
  delete: {
    keys: ["Shift+Delete", "Shift+Backspace"],
    label: "Delete, with its subtasks",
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

const UNDO = { label: "Undo", key: "u", glyph: "undo", run: () => undo() };

/** The day a recurring task's next occurrence happens on, as the toast's title says it. */
function when(created) {
  const date = dateOf(created);
  return date ? `${date.word.toLowerCase()} ${shortDate(date.iso)}` : "written";
}

function next(created) {
  const date = created && dateOf(created);
  return date ? [" · next one ", mono(token(date.field, date.iso))] : null;
}

/** The done and cancelled dates a change wrote or took out. */
function written(before, after) {
  const marks = [];
  for (const [field, emoji] of [
    ["done", "✅"],
    ["cancelled", "❌"],
  ]) {
    const [was, now] = [before.fields?.[field], after.fields?.[field]];
    if (now && now !== was) marks.push([" · wrote ", mono(`${emoji} ${now}`)]);
    else if (was && !now) marks.push([" · took out ", mono(`${emoji} ${was}`)]);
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
const lists = () => [S.open, S.started, S.day?.items, S.page?.note.items, S.found].filter(Boolean);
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

/** Does the action `name`: to the task `id` (the picked row's when not given), unless it stands alone. */
export async function act(name, id = picked()?.dataset.item) {
  const action = ACTIONS[name];
  if (action.run) return action.run();
  const before = findItem(id);
  if (busy || before?.kind !== "task") return;
  if (settleRewrite()) render();
  const row = rowOf(id);
  if (row) select(row);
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

/**
 * Makes `change` (or several, one after another) to the task `before`: `said(result)` is the toast and what Undo calls the change,
 * `verb` what a refusal says wasn't done.
 */
export async function edit(before, change, said, verb) {
  if (busy) return;
  busy = true;
  try {
    const changes = [change].flat();
    const result = await chain(before, changes);
    done(said(result), before, result, changes[0].op);
  } catch (error) {
    refused(error, before, verb);
  } finally {
    busy = false;
  }
}

/**
 * Sends `changes` one after another, each to `item` as the write before left it, after the writes
 * already in `results`. When the engine refuses one, puts back everything written and throws the
 * refusal. Resolves the last write's EditResult, with one Undo for them all.
 */
async function chain(item, changes, results = []) {
  for (const change of changes) {
    const at = results.at(-1)?.item ?? item;
    try {
      results.push(await api.edit({ path: at.path, item: at.id, rev: at.rev, change }));
    } catch (error) {
      if (results.length) await api.undo(joined(results)).catch(failed);
      throw error;
    }
  }
  return { ...results.at(-1), undo: joined(results) };
}

/**
 * One Undo for changes written one after another. It puts each file back as it was before the
 * first of them, and only while the file still holds what the last of them wrote.
 */
function joined(results) {
  const files = new Map();
  for (const file of results.flatMap((result) => result.undo.files)) {
    const first = files.get(file.path);
    files.set(file.path, { ...file, before: first ? first.before : file.before });
  }
  return { files: [...files.values()] };
}

/** Says what a change wrote, offers to undo it, and shows the view as it is now. */
function done(said, before, { item: after, undo }, op) {
  remember({ undo, undid: said.undid, text: quoted(after), from: after.id, back: before.id });
  toast({ title: said.title, detail: h("span", {}, said.detail), actions: [UNDO] });
  if (op !== "delete") renamed(before.id, after.id);
  if (op !== "delete" && op !== "move") patch(before.id, after);
  if (op === "move" || op === "set-text" || op === "set-field") flash(after.id);
  render();
  const row = rowOf(op === "delete" ? before.id : after.id);
  if (S.view === "agenda" && row && (op === "delete" || (after.done && !before.done))) leave(row);
  refresh().then(() => op === "set-field" && rowOf(after.id)?.scrollIntoView({ block: "nearest" }));
}

/**
 * Writes a new task of `text` at `place` (today's inbox when null), then the fields of `when` on it
 * as the dates action does, says so and offers to undo it all. Resolves null, or when it couldn't,
 * what to tell the person.
 */
export async function add(text, place, label, when = NONE) {
  if (busy) return { reason: "lode is still writing the last change", detail: "Try again in a moment." };
  busy = true;
  try {
    const made = await api.create({ place, text });
    const result = await chain(made.item, setting(edits(made.item, NONE, when)), [made]);
    const item = result.item;
    remember({ undo: result.undo, undid: "adding", text: quoted(item), from: item.id, back: null });
    toast({ title: "Added", detail: h("span", {}, quoted(item), " to ", label, " · ", mono(item.path)), actions: [UNDO] });
    flash(item.id);
    refresh().then(() => {
      const row = rowOf(item.id);
      if (!row) return;
      select(row);
      row.scrollIntoView({ block: "nearest" });
    });
    return null;
  } catch (error) {
    const said = told(error, { path: place?.path ?? S.summary.inbox });
    if (said.reread) refresh();
    return said;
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
  S.undos.push({ ...entry, paths: entry.undo.files.map((file) => file.path) });
  S.undos.splice(0, S.undos.length - UNDOS);
}

/**
 * Puts back every file the newest change not undone yet wrote, as its `Undo` says, and picks the
 * task it put back. The keys wait until the view shows it, so the next one can't act on the row
 * that slid into its place meanwhile.
 */
async function undo() {
  if (busy) return;
  const last = S.undos.at(-1);
  if (!last) return toast({ glyph: "undo", title: "Nothing to undo", detail: "lode undoes what it changed since this folder was opened, newest first.", timeout: 3500 });
  S.undos.pop();
  busy = true;
  try {
    await api.undo(last.undo);
    if (last.back) {
      renamed(last.from, last.back);
      flash(last.back);
    }
    await refresh();
    const row = last.back && rowOf(last.back);
    if (row) {
      select(row);
      row.scrollIntoView({ block: "nearest" });
    }
    const paths = last.paths.map((path, i) => [i ? ", " : " in ", mono(path)]);
    const more = S.undos.length ? [UNDO] : [];
    toast({ glyph: "undo", title: "Put back", detail: h("span", {}, `Undid ${last.undid} ${last.text}`, paths), actions: more, timeout: 4000 });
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
  const gone = S.undos.filter((entry) => entry.paths.some((path) => last.paths.includes(path)));
  S.undos = S.undos.filter((entry) => !gone.includes(entry));
  const path = last.paths[0];
  const changed = error?.error === "changed";
  const detail = changed
    ? [
        "Another program saved ",
        mono(path),
        " after that change, and putting the note back would lose what it wrote. lode wrote nothing.",
        gone.length ? ` The ${plural(gone.length, "older change")} to it can't be undone either.` : "",
      ]
    : [told(error, { path }).reason, "."];
  // The toast of the change offers to undo it, and its button would now undo an older one instead.
  document.querySelectorAll(".toast.ok").forEach((t) => t.remove());
  toast({
    kind: "warn",
    glyph: "alert",
    title: `Can't undo ${last.undid} ${last.text}`,
    detail: h("span", {}, detail),
    actions: [{ label: "Show note", run: () => openNote(path) }],
  });
  refresh();
}

/** lode keeps no redo: an `Undo` holds what a file was, not what the change made it. */
export const noRedo = () =>
  toast({ glyph: "undo", title: "lode doesn't redo", detail: "Make the change again, and u undoes it as before.", timeout: 3500 });

/** A row the agenda no longer holds strikes through, then slides out before the agenda is drawn again. */
function leave(row) {
  row.classList.add("ticking");
  hold(700);
  setTimeout(() => {
    const out = { height: "0px", opacity: 0, paddingTop: "0px", paddingBottom: "0px", marginTop: "0px" };
    row.animate([{ height: `${row.offsetHeight}px`, opacity: 1 }, out], { duration: 240, easing: "ease", fill: "forwards" });
  }, 420);
}

/** Shakes the task's row: nothing was written. */
export function nudge(id) {
  const row = rowOf(id);
  row?.classList.remove("shake");
  void row?.offsetWidth;
  row?.classList.add("shake");
  return null;
}

/** The row menu: every action on the task, with its key. */
export function menu(e, item) {
  if (item.kind !== "task") return;
  e.preventDefault();
  const row = rowOf(item.id);
  if (row) select(row);
  const entries = Object.entries(ACTIONS)
    .filter(([, action]) => action.change)
    .map(([name, action]) => ({
      label: action.menu?.(item) ?? action.label,
      key: action.keys[0],
      danger: action.danger,
      run: () => act(name, item.id),
    }));
  popup(e.clientX, e.clientY, entries);
}

/** Asks for the task's new words in its row. Resolves them, or null when the person lets it be. */
function rewrite(item) {
  return new Promise((done) => {
    S.rewrite = { key: item.id, text: item.text, was: item.text, done };
    render();
    const input = document.getElementById("rewrite");
    input?.focus();
    input?.setSelectionRange(input.value.length, input.value.length);
  });
}

/** Ends editing the task's words, with `text` when given and changed. False when none was being edited. */
export function settleRewrite(text = null) {
  const editing = S.rewrite;
  if (!editing) return false;
  S.rewrite = null;
  editing.done(text === editing.was ? null : text);
  return true;
}

/** The field the task's words are being edited in, with its keys; null when they aren't. */
export function rewriting(item) {
  if (S.rewrite?.key !== item.id) return null;
  const input = h("input", {
    class: "input rewrite",
    id: "rewrite",
    value: S.rewrite.text,
    "aria-label": "The task's words",
    spellcheck: "false",
    autocomplete: "off",
  });
  input.addEventListener("input", () => (S.rewrite.text = input.value));
  input.addEventListener("keydown", (e) => {
    if (e.key !== "Enter" && e.key !== "Escape") return;
    e.preventDefault();
    e.stopPropagation();
    if (settleRewrite(e.key === "Enter" ? input.value : null)) render();
  });
  // A redraw puts a new field in this one's place and focuses it, so the edit ends only when focus
  // went elsewhere in the window: not to another program, and not to the field drawn after it.
  input.addEventListener("blur", () =>
    setTimeout(() => {
      if (document.hasFocus() && document.activeElement?.id !== "rewrite" && settleRewrite()) render();
    }),
  );
  for (const type of ["click", "dblclick", "contextmenu"]) input.addEventListener(type, (e) => e.stopPropagation());
  return [input, h("div", { class: "rewrite-keys" }, kbd("Enter"), "save", kbd("Esc"), "leave it as it was")];
}

const inObsidian = (item) => ({
  label: "Open in Obsidian",
  key: "o",
  glyph: "out",
  run: () => api.openInObsidian(item.path).catch(failed),
});

const sentence = (words) => {
  const s = words.charAt(0).toUpperCase() + words.slice(1);
  return /[.!?]$/.test(s) ? s : `${s}.`;
};

/** What each `EditError` (model.rs) means to the person, and whether the view is read again. */
const REFUSALS = {
  changed: (e, item) => ({
    reason: `“${titleOf(item.path)}” changed since lode read it`,
    detail: h(
      "span",
      {},
      "Another program saved ",
      mono(item.path),
      ", so lode wrote nothing. The view now shows the note as it is; try again if you still mean to.",
    ),
    actions: [{ label: "Show note", run: () => openNote(item.path) }],
    reread: true,
  }),
  "not-found": (e, item) => ({
    reason: item.id ? "the task isn't in its note any more" : "the place to put it isn't there any more",
    detail: "Another program changed or removed it, so lode wrote nothing.",
    reread: true,
  }),
  refused: (e, item) => ({ reason: "lode can't make this change", detail: sentence(e.why), actions: [inObsidian(item)] }),
  "read-back": (e) => ({ reason: "the change didn't read back as meant", detail: `${sentence(e.why)} lode wrote nothing.` }),
  io: (e) => ({ reason: "lode couldn't read or write the note", detail: sentence(e.why) }),
};

/** What to tell the person about a rejected change to `item` (a task, or `{ path }` for a new one). */
const told = (error, item) => REFUSALS[error?.error]?.(error, item) ?? { reason: api.problem(error) };

function refused(error, item, verb) {
  const said = told(error, item);
  toast({ kind: "warn", glyph: "alert", title: `Not ${verb}: ${said.reason}`, detail: said.detail, actions: said.actions });
  if (!said.reread) return nudge(item.id);
  if (item.id) flash(item.id);
  refresh();
}
