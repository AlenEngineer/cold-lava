// Showing an item, and ticking a task: the same everywhere an item appears.

import * as api from "./api.js";
import { h, plain, rich, toast } from "./dom.js";
import { PRIORITIES, dateWords } from "./format.js";
import { isNote, stale, statusOf, titleOf } from "./workspace.js";

export const noteHref = (path) => `#/note/${encodeURIComponent(path)}`;

export const noteLink = (path) => h("a", { class: "note-link", href: noteHref(path) }, titleOf(path));

/** The item's words, with its links and tags as links. */
export function itemText(item) {
  const follow = (target) => followLink(item, target);
  return h("span", { class: "run" }, rich(item.text, { tags: item.tags ?? [], follow }));
}

/** The line under an item: its note, dates, priority and recurrence, when it has them. */
export function itemMeta(item, { note = true, due = true } = {}) {
  const fields = item.fields ?? {};
  const priority = PRIORITIES[fields.priority];
  const parts = [
    note && noteLink(item.path),
    due && fields.due && h("span", {}, `Due ${dateWords(fields.due)}`),
    fields.scheduled && h("span", {}, `Scheduled ${dateWords(fields.scheduled)}`),
    fields.start && h("span", {}, `Starts ${dateWords(fields.start)}`),
    priority && h("span", { class: `priority-${fields.priority}` }, `${priority.label} priority`),
    fields.recurrence && h("span", {}, `Repeats ${fields.recurrence}`),
  ].filter(Boolean);
  return parts.length ? h("div", { class: "meta" }, parts) : null;
}

/** Goes where a link written in the item leads, as its note's links say. */
async function followLink(item, target) {
  try {
    const page = await api.note(item.path);
    const link = (page?.note.links ?? []).find(
      (l) => l.target === target && l.line >= item.line && l.line < item.end_line,
    );
    if (!link) toast("That link isn't in the note any more.");
    else if (!link.resolved) toast(`There's no note called “${target}” yet.`);
    else if (isNote(link.resolved)) location.hash = noteHref(link.resolved);
    else await api.openInEditor(link.resolved);
  } catch (error) {
    toast(api.problem(error));
  }
}

/**
 * A task's checkbox. Ticking it asks the engine to toggle the task as it was last read (its
 * `rev`), then calls `ticked(after)` with the task read back, and offers to undo.
 */
export function taskBox(item, ticked) {
  const box = h("input", { type: "checkbox", class: "box", "data-nav": true, "data-key": item.id, "aria-label": plain(item.text) });
  // The task as the file now has it: a second tick before the view is read again starts here.
  let now = item;
  const show = (task) => {
    box.checked = Boolean(task.done);
    box.dataset.status = task.status ?? "";
    box.title = statusOf(task.status)?.name ?? "";
  };
  show(now);
  box.addEventListener("change", async () => {
    const before = now;
    box.disabled = true;
    try {
      const done = await api.edit({ path: before.path, item: before.id, rev: before.rev, change: { op: "toggle" } });
      now = done.item;
      show(now);
      ticked(now);
      offerUndo(before, now);
    } catch (error) {
      show(before);
      editFailed(error, before);
    } finally {
      box.disabled = false;
    }
  });
  return box;
}

function offerUndo(before, after) {
  // Toggling back is a true undo when the status returns to where it was (it also takes out the
  // done date a toggle wrote); otherwise put the old status back as it was.
  const back = statusOf(after.status)?.next === before.status;
  const change = back ? { op: "toggle" } : { op: "set-status", symbol: before.status };
  const undo = () =>
    api
      .edit({ path: after.path, item: after.id, rev: after.rev, change })
      .then(stale, (error) => editFailed(error, after));
  toast(`${after.done ? "Done" : "Reopened"}: ${plain(after.text)}`, { label: "Undo", key: "z", run: undo });
}

// What each `EditError` (model.rs) means to the person, and whether what's shown is now stale.
const EDIT_ERRORS = {
  changed: () => ["That task changed in another program, so nothing was written. Here it is as it is now.", true],
  "not-found": () => ["That task isn't in its note any more.", true],
  refused: (e) => [sentence(e.why), false],
  "read-back": (e) => [`The note was written but doesn't read back as meant: ${e.why}`, true],
  io: (e) => [sentence(e.why), false],
};

const sentence = (words) => words.charAt(0).toUpperCase() + words.slice(1);

export function editFailed(error, item) {
  const said = EDIT_ERRORS[error?.error]?.(error) ?? [api.problem(error), false];
  const [message, isStale] = said;
  if (isStale) stale();
  const inObsidian = { label: "Open in Obsidian", run: () => api.openInObsidian(item.path).catch(failed) };
  toast(message, error?.error === "refused" ? inObsidian : undefined);
}

export const failed = (error) => toast(api.problem(error));
