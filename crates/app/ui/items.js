// How an item shows and changes, the same in the agenda, a note and the query: its day, status,
// text, row, and ticking it.

import * as api from "./api.js";
import { S, flash, hold, openNote, openPath, queryTag, refresh, render, rowOf, select } from "./app.js";
import { h, icon, mono, plural, toast } from "./dom.js";

// Dates are the YYYY-MM-DD strings notes hold, read in the computer's own time zone.
const WD = ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"];
const MO = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
const LONG_WD = ["Sunday", "Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday"];
const LONG_MO = ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"];

const pad = (n) => String(n).padStart(2, "0");
const isoOf = (d) => `${d.getFullYear()}-${pad(d.getMonth() + 1)}-${pad(d.getDate())}`;

function dayOf(iso) {
  const [y, m, d] = iso.split("-").map(Number);
  return new Date(y, m - 1, d);
}

export const today = () => isoOf(new Date());

export function addDays(iso, n) {
  const d = dayOf(iso);
  d.setDate(d.getDate() + n);
  return isoOf(d);
}

export const weekStart = (iso) => addDays(iso, -((dayOf(iso).getDay() + 6) % 7));
const daysFrom = (a, b) => Math.round((dayOf(b) - dayOf(a)) / 864e5);

/** The day a field starts with, as the engine's date conditions read it. */
const isoDate = (value) => (/^\d{4}-\d{2}-\d{2}/.test(value ?? "") ? value.slice(0, 10) : null);

function shortDate(iso, now = today()) {
  const d = dayOf(iso);
  const day = `${WD[d.getDay()]} ${d.getDate()} ${MO[d.getMonth()]}`;
  return iso.slice(0, 4) === now.slice(0, 4) ? day : `${day} ${d.getFullYear()}`;
}

export function longDate(iso) {
  const d = dayOf(iso);
  return `${LONG_WD[d.getDay()]} ${d.getDate()} ${LONG_MO[d.getMonth()]} ${d.getFullYear()}`;
}

const DAYS = [
  ["due", "Due"],
  ["scheduled", "Scheduled"],
  ["start", "Starts"],
];

/** The day a task happens on: its due date, else its scheduled one, else its start. */
export function dateOf(item) {
  for (const [field, word] of DAYS) {
    const iso = isoDate(item.fields?.[field]);
    if (iso) return { iso, field, word };
  }
  return null;
}

/** The agenda's groups, in order: a dated task is in the first that holds its day. */
export const BUCKETS = [
  { key: "overdue", name: "Overdue", holds: (n) => n < 0, range: () => "oldest first" },
  { key: "today", name: "Today", holds: (n) => n === 0, range: (t) => shortDate(t) },
  { key: "week", name: "Next 7 days", holds: (n) => n <= 7, range: (t) => `to ${shortDate(addDays(t, 7))}` },
  { key: "later", name: "Later", holds: () => true, range: () => "" },
];
export const UNDATED = { key: "none", name: "No date", range: () => "" };

export function bucketOf(item, now) {
  const date = dateOf(item);
  return date ? BUCKETS.find((b) => b.holds(daysFrom(now, date.iso))) : UNDATED;
}

/** The Tasks plugin's priorities: their icon and where they sort, none between medium and low. */
const PRIORITY = { highest: ["p-up2", 0], high: ["p-up2", 1], medium: ["p-up", 2], low: ["p-down", 4], lowest: ["p-down2", 5] };
export const priorityRank = (item) => PRIORITY[item.fields?.priority]?.[1] ?? 3;

export function priorityIcon(item) {
  const p = item.fields?.priority;
  if (!PRIORITY[p]) return null;
  return h("span", { class: `prio ${p}`, title: `Priority: ${p}`, "aria-label": `Priority ${p}` }, icon(PRIORITY[p][0], "sm"));
}

export const statusOf = (symbol) => S.summary.statuses.find((s) => s.symbol === symbol);

/** How a checkbox looks for each kind of status. */
const LOOK = { "in-progress": "progress", done: "on", cancelled: "cancelled", "non-task": "cancelled" };

/** How often the task recurs: the engine refuses to tick it done (edit.rs's RECURRING). */
const recurrence = (item) => item.fields?.recurrence ?? item.fields?.repeat;

export const titleOf = (path) => path.slice(path.lastIndexOf("/") + 1).replace(/\.[^.]*$/, "");

const sentence = (words) => {
  const s = words.charAt(0).toUpperCase() + words.slice(1);
  return /[.!?]$/.test(s) ? s : `${s}.`;
};

// Code spans, wikilinks, Markdown links and tags in an item's text, so they can be shown as such.
const SPANS = /(`+)(.+?)\1|!?\[\[(.+?)\]\]|!?\[([^\]]*)\]\(([^)\s]*)\)|#([\p{L}\p{N}_/-]+)/gu;

/** An item's words: its links as links, the tags the engine read in it as chips, code as code. */
export function itemText(item) {
  const out = [];
  let at = 0;
  for (const m of item.text.matchAll(SPANS)) {
    const [whole, , code, wiki, label, href, tag] = m;
    if (tag !== undefined && !(item.tags ?? []).includes(tag)) continue;
    out.push(item.text.slice(at, m.index));
    at = m.index + whole.length;
    if (code !== undefined) out.push(h("code", { text: code }));
    else if (tag !== undefined) out.push(button("chip", `#${tag}`, `Query #${tag}`, () => queryTag(tag)));
    else {
      const [target, shown] = wiki !== undefined ? wikiParts(wiki) : [decode(href.split("#")[0]), label || href];
      out.push(button("wikilink", shown, target, () => follow(item, target)));
    }
  }
  out.push(item.text.slice(at));
  return out;
}

const plain = (item) =>
  itemText(item)
    .map((part) => (typeof part === "string" ? part : part.textContent))
    .join("");

function button(cls, text, title, run) {
  const go = (e) => {
    e.stopPropagation();
    run();
  };
  return h("button", { class: cls, type: "button", title, text, onclick: go });
}

function wikiParts(inside) {
  const [ref, display] = inside.split(/\\?\|/);
  const [target, sub] = ref.split("#");
  return [target, display ?? (sub ? `${target} › ${sub}` : target)];
}

function decode(s) {
  try {
    return decodeURIComponent(s);
  } catch {
    return s;
  }
}

/** Goes where a link written in the item leads, as its note's links say. */
async function follow(item, target) {
  const page = await api.note(item.path).catch(() => null);
  const link = page?.note.links?.find((l) => l.target === target && l.line >= item.line && l.line < item.end_line);
  if (link?.resolved) return openPath(link.resolved);
  const title = link ? `There's no note called “${target}” yet` : "That link isn't in the note any more";
  toast({ kind: "warn", glyph: "alert", title, timeout: 5000 });
}

export function checkbox(item) {
  const status = statusOf(item.status);
  const repeats = !item.done && recurrence(item);
  const label = repeats
    ? `Repeats ${repeats}: tick it in Obsidian (o)`
    : `${status?.name ?? `Status [${item.status}]`}. ${item.done ? "Untick" : "Tick"} (x)`;
  const look = LOOK[status?.kind] ?? (item.done ? "on" : "");
  const go = (e) => {
    e.stopPropagation();
    tick(item.id);
  };
  return h(
    "button",
    { class: `check ${look}${repeats ? " repeat" : ""}`, type: "button", title: label, "aria-label": label, onclick: go },
    icon(status?.kind === "cancelled" ? "x" : "check"),
  );
}

/** The date a row shows. In an agenda `group`, it says only what the group doesn't. */
export function dateCell(item, group) {
  const date = dateOf(item);
  if (!date) return h("span", { class: "date" });
  const now = today();
  const n = daysFrom(now, date.iso);
  const d = dayOf(date.iso);
  let label = n === 0 ? "Today" : n === 1 ? "Tomorrow" : shortDate(date.iso, now);
  if (group === "today") label = "";
  else if (group === "week" && n > 1) label = `${WD[d.getDay()]} ${d.getDate()}`;
  const late = n < 0 && !item.done;
  const tip = `${date.word} ${date.iso}${late ? `, ${plural(-n, "day")} ago` : ""}`;
  const shown = date.field === "due" ? label : h("span", { class: "sched" }, icon("clock", "sm"), label || date.word.toLowerCase());
  return h("span", { class: `date${late ? " late" : n === 0 ? " today" : ""}`, title: tip }, shown);
}

/** Fields a row shows in its own place, or that say what its checkbox says. */
const SHOWN = new Set(["due", "scheduled", "start", "priority", "recurrence", "repeat", "created"]);

/**
 * A task as a row. `where`: show the note and section it is in (the agenda). `group`: the agenda
 * group it is in.
 */
export function taskRow(item, { where, group } = {}) {
  const status = statusOf(item.status);
  const sub = [];
  if (status?.kind === "in-progress") sub.push(h("span", { class: "field", text: status.name }));
  const repeats = recurrence(item);
  if (repeats) sub.push(h("span", { class: "field", title: "Repeats" }, icon("repeat", "sm"), repeats));
  for (const [k, v] of Object.entries(item.fields ?? {})) {
    const dated = k === "done" || k === "cancelled";
    if (SHOWN.has(k) || (dated && where)) continue;
    sub.push(h("span", { class: "field" }, h("span", { class: "k", text: k }), dated ? mono(v) : v));
  }
  const kinds = ["row", item.done && "done", !where && "bare", !where && item.parent && "child"];
  const row = h(
    "li",
    { class: kinds.filter(Boolean).join(" "), data: { key: item.id, path: item.path } },
    checkbox(item),
    h("div", { class: "body" }, h("div", { class: "text" }, itemText(item)), sub.length ? h("div", { class: "sub" }, sub) : null),
    where ? noteLink(item) : null,
    h("div", { class: "meta" }, priorityIcon(item), dateCell(item, group)),
  );
  row.addEventListener("click", () => select(row));
  row.addEventListener("dblclick", () => openNote(item.path));
  return row;
}

function noteLink(item) {
  const section = S.sections.get(item.section);
  const title = titleOf(item.path);
  const go = (e) => {
    e.stopPropagation();
    openNote(item.path);
  };
  return h(
    "button",
    { class: "notelink where", type: "button", title: `${item.path}${section ? ` › ${section}` : ""}. Open the note (Enter)`, onclick: go },
    h("span", { text: title }),
    section && section !== title ? h("span", { class: "sec", text: section }) : null,
  );
}

/** Every loaded list that holds items. */
const lists = () => [S.open, S.page?.note.items, S.found].filter(Boolean);
const findItem = (id) =>
  lists()
    .flat()
    .find((item) => item.id === id);

/** Puts the item as the engine read it back in place of the one each loaded list holds. */
function patch(item) {
  for (const list of lists()) {
    const at = list.findIndex((i) => i.id === item.id);
    if (at >= 0) list[at] = item;
  }
}

let editing = false;

/** Ticks or unticks the task as it was last read, says what that wrote, and offers to undo it. */
export async function tick(id) {
  const before = findItem(id);
  if (!before || before.kind !== "task" || editing) return;
  const row = rowOf(id);
  if (row) select(row);
  editing = true;
  try {
    const { item: after } = await api.edit({ path: before.path, item: id, rev: before.rev, change: { op: "toggle" } });
    S.undo = { before, after };
    toast({
      title: after.done ? "Ticked" : "Unticked",
      detail: written(before, after),
      actions: [{ label: "Undo", key: "u", glyph: "undo", run: undo }],
    });
    patch(after);
    if (S.view === "agenda" && after.done && row) leave(row);
    else render();
    refresh();
  } catch (error) {
    refused(error, before, "ticked");
  } finally {
    editing = false;
  }
}

/** A ticked row in the agenda strikes through, then slides out before the agenda is drawn again. */
function leave(row) {
  row.classList.add("ticking");
  hold(700);
  setTimeout(() => {
    const out = { height: "0px", opacity: 0, paddingTop: "0px", paddingBottom: "0px", marginTop: "0px" };
    row.animate([{ height: `${row.offsetHeight}px`, opacity: 1 }, out], { duration: 240, easing: "ease", fill: "forwards" });
  }, 420);
}

/** What a change wrote into the file, and where. */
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
  return h("span", {}, `“${plain(after)}”`, marks, " in ", mono(after.path));
}

/**
 * Puts the last tick back: toggling again when that returns to the old status (which also takes
 * out the date the tick wrote), else setting the old status.
 */
export async function undo() {
  const last = S.undo;
  if (!last || editing) return;
  S.undo = null;
  const { before, after } = last;
  const back = statusOf(after.status)?.next === before.status;
  const change = back ? { op: "toggle" } : { op: "set-status", symbol: before.status };
  editing = true;
  try {
    const { item } = await api.edit({ path: after.path, item: after.id, rev: after.rev, change });
    patch(item);
    flash(item.id);
    toast({
      glyph: "undo",
      title: "Put back",
      detail: h("span", {}, `“${plain(item)}” is ${item.done ? "done" : "open"} again in `, mono(item.path)),
      timeout: 4000,
    });
    render();
    refresh();
  } catch (error) {
    refused(error, after, "put back");
  } finally {
    editing = false;
  }
}

const inObsidian = (item) => ({
  label: "Open in Obsidian",
  key: "o",
  glyph: "out",
  run: () => api.openInObsidian(item.path).catch(failed),
});

/** What each `EditError` (model.rs) means to the person, and whether the view is read again. */
const REFUSALS = {
  changed: (e, item) => ({
    reason: `“${titleOf(item.path)}” changed since lode read it`,
    detail: h(
      "span",
      {},
      "Another program saved ",
      mono(item.path),
      ", so lode wrote nothing. The row now shows the note as it is; tick it again if you still mean to.",
    ),
    actions: [{ label: "Show note", run: () => openNote(item.path) }],
    reread: true,
  }),
  "not-found": () => ({
    reason: "the task isn't in its note any more",
    detail: "Another program changed or removed it, so lode wrote nothing.",
    reread: true,
  }),
  refused: (e, item) => ({
    glyph: recurrence(item) ? "repeat" : "alert",
    reason: recurrence(item) ? "this task repeats" : "lode can't make this change",
    detail: sentence(e.why),
    actions: [inObsidian(item)],
  }),
  "read-back": (e) => ({ reason: "the change didn't read back as meant", detail: `${sentence(e.why)} lode wrote nothing.` }),
  io: (e) => ({ reason: "lode couldn't read or write the note", detail: sentence(e.why) }),
};

function refused(error, item, verb) {
  const said = REFUSALS[error?.error]?.(error, item) ?? { reason: api.problem(error) };
  toast({ kind: "warn", glyph: said.glyph ?? "alert", title: `Not ${verb}: ${said.reason}`, detail: said.detail, actions: said.actions });
  if (said.reread) {
    flash(item.id);
    refresh();
    return;
  }
  const row = rowOf(item.id);
  row?.classList.remove("shake");
  void row?.offsetWidth;
  row?.classList.add("shake");
}

export const failed = (error) => toast({ kind: "warn", glyph: "alert", title: api.problem(error), timeout: 8000 });
