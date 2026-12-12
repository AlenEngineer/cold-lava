// How an item shows, the same in the agenda, a note and the query: its day, status, text and row.
// What a person can do to it is in actions.js.

import { act, menu, rewriting } from "./actions.js";
import * as api from "./api.js";
import { S, openNote, openPath, queryTag, render, select } from "./app.js";
import { either, h, icon, mono, plural, toast } from "./dom.js";

// Dates are the YYYY-MM-DD strings notes hold, read in the computer's own time zone.
const WD = ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"];
const MO = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
const LONG_WD = ["Sunday", "Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday"];
const LONG_MO = ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"];

const pad = (n) => String(n).padStart(2, "0");
export const isoOf = (d) => `${d.getFullYear()}-${pad(d.getMonth() + 1)}-${pad(d.getDate())}`;

export function dayOf(iso) {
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
export const daysFrom = (a, b) => Math.round((dayOf(b) - dayOf(a)) / 864e5);

/** The day a field starts with, as the engine's date conditions read it. */
const isoDate = (value) => (/^\d{4}-\d{2}-\d{2}/.test(value ?? "") ? value.slice(0, 10) : null);

export function shortDate(iso, now = today()) {
  const d = dayOf(iso);
  const day = `${WD[d.getDay()]} ${d.getDate()} ${MO[d.getMonth()]}`;
  return iso.slice(0, 4) === now.slice(0, 4) ? day : `${day} ${d.getFullYear()}`;
}

export function longDate(iso) {
  const d = dayOf(iso);
  return `${LONG_WD[d.getDay()]} ${d.getDate()} ${LONG_MO[d.getMonth()]} ${d.getFullYear()}`;
}

export const monthOf = (iso) => `${LONG_MO[dayOf(iso).getMonth()]} ${iso.slice(0, 4)}`;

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

/** The day a task is planned for, which the agenda and the Day view go by: `Item::day`, its scheduled date, else its due one. */
export function planned(item) {
  const iso = isoDate(item.day);
  const [field, word] = DAYS[item.fields?.scheduled ? 1 : 0];
  return iso && { iso, field, word };
}

/** A time of day as people read it: `09:00–10:15`. */
export const slotText = (slot) => (slot.end ? `${slot.start}–${slot.end}` : slot.start);

/** The agenda's groups (agenda.rs), in its order, as people read them: a name and the days it spans. */
export const GROUPS = [
  { key: "overdue", name: "Overdue", range: () => "oldest first" },
  { key: "today", name: "Today", range: (t) => shortDate(t) },
  { key: "week", name: "Next 7 days", range: (t) => `to ${shortDate(addDays(t, 7))}` },
  { key: "later", name: "Later", range: () => "" },
  { key: "undated", name: "No date", range: () => "" },
];

/** Every open task in an agenda (agenda.rs), in its groups' order. */
export const tasksOf = (agenda) => agenda.groups.flatMap((g) => g.items);

/** A task's priorities: their icon and where they sort, none between medium and low. */
const PRIORITY = { highest: ["p-up2", 0], high: ["p-up2", 1], medium: ["p-up", 2], low: ["p-down", 4], lowest: ["p-down2", 5] };
export const priorityRank = (item) => PRIORITY[item.fields?.priority]?.[1] ?? 3;

export function priorityIcon(item) {
  const p = item.fields?.priority;
  if (!PRIORITY[p]) return null;
  return h("span", { class: `prio ${p}`, title: `Priority: ${p}`, "aria-label": `Priority ${p}` }, icon(PRIORITY[p][0], "sm"));
}

export const STATUS = {
  todo: { name: "Todo", check: "", split: "s-open" },
  doing: { name: "Doing", check: "progress", split: "s-prog" },
  done: { name: "Done", check: "on", split: "s-done" },
  cancelled: { name: "Cancelled", check: "cancelled", split: "s-canc" },
};

/** How the task repeats, as the date picker words it, when its fields say it does. */
export const repeats = ({ fields, when }) => (fields?.every && when?.rule ? `${when.rule.text}${when.when_done ? " when done" : ""}` : null);

export const titleOf = (path) => path.slice(path.lastIndexOf("/") + 1).replace(/\.[^.]*$/, "");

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

export const plain = (item) =>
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
  const page = await api.note(item.path).catch(failed);
  if (page === undefined) return;
  const link = page?.note.links?.find((l) => l.target === target && l.line >= item.line && l.line < item.end_line);
  if (link?.resolved) return openPath(link.resolved);
  if (link?.ambiguous) return couldBe(target, link.ambiguous);
  const title = link ? `There's no note called “${target}” yet` : "That link isn't in the note any more";
  toast({ kind: "warn", glyph: "alert", title, timeout: 5000 });
}

/** Which files a link by `name`, a name two or more files have, could mean: `files`, by path. */
export const could = (name, files) => `“${name}” could be ${either(files)}`;

/** Says why a link that two or more files have the name of leads to none of them. */
export const couldBe = (name, files) =>
  toast({ kind: "warn", glyph: "alert", title: could(name, files), detail: "Write the path of the one you mean.", timeout: 8000 });

/** A task's checkbox, named after its words; a status besides to do and done is said after them. */
export function checkbox(item) {
  const { name, check } = STATUS[item.state];
  const plainStatus = item.state === "todo" || item.state === "done";
  const go = (e) => {
    e.stopPropagation();
    act("tick", item.id);
  };
  return h(
    "button",
    {
      class: `check ${check}`,
      type: "button",
      role: "checkbox",
      "aria-checked": item.done ? "true" : item.state === "doing" ? "mixed" : "false",
      "aria-label": plainStatus ? plain(item) : `${plain(item)} (${name})`,
      title: `${name}. ${item.done ? "Untick" : "Tick"} (x)`,
      onclick: go,
    },
    icon(item.state === "cancelled" ? "x" : "check"),
  );
}

/**
 * The date a row shows. In an agenda `group`, or the Day view's (`day`), it is the day the task is
 * planned for and says only what the group doesn't.
 */
export function dateCell(item, group) {
  const date = group ? planned(item) : dateOf(item);
  if (!date) return h("span", { class: "date" });
  const now = today();
  const n = daysFrom(now, date.iso);
  const d = dayOf(date.iso);
  let label = n === 0 ? "Today" : n === 1 ? "Tomorrow" : shortDate(date.iso, now);
  if (group === "today" || group === "day") label = "";
  else if (group === "week" && n > 1) label = `${WD[d.getDay()]} ${d.getDate()}`;
  const late = n < 0 && !item.done;
  const tip = `${date.word} ${date.iso}${late ? `, ${plural(-n, "day")} ago` : ""}`;
  const shown = date.field === "due" ? label : h("span", { class: "sched" }, icon("clock", "sm"), label || date.word.toLowerCase());
  return h("span", { class: `date${late ? " late" : n === 0 ? " today" : ""}`, title: tip }, shown);
}

/** Fields a row shows in its own place, or that say what its checkbox says. */
const SHOWN = new Set(["due", "scheduled", "start", "priority", "every", "created", "time"]);

/** What a row says besides the task's words: its status, when, how it repeats, its other fields. */
function about(item, { where, group, unstarted }) {
  const sub = [];
  const field = (title, glyph, ...text) => h("span", { class: "field", title }, icon(glyph, "sm"), text);
  if (item.state === "doing") sub.push(h("span", { class: "field", text: STATUS.doing.name }));
  const start = isoDate(item.fields?.start);
  if (unstarted && start) sub.push(field(`Starts ${start}`, "start", `Starts ${shortDate(start)}`));
  if (item.times?.length) sub.push(field("Time of day", "clock", item.times.map(slotText).join(", ")));
  const due = group && isoDate(item.fields?.due);
  if (due && due !== planned(item)?.iso) {
    const late = due < today() && !item.done;
    sub.push(h("span", { class: `field${late ? " late" : ""}`, title: `Due ${due}` }, h("span", { class: "k", text: "due" }), shortDate(due)));
  }
  const rule = repeats(item);
  if (rule) sub.push(field("Repeats", "repeat", rule));
  for (const [k, v] of Object.entries(item.fields ?? {})) {
    const dated = (k === "done" || k === "cancelled") && isoDate(v);
    if (SHOWN.has(k) || (dated && where)) continue;
    sub.push(h("span", { class: "field", title: dated ? `${k} ${v}` : null }, h("span", { class: "k", text: k }), dated ? shortDate(dated) : v));
  }
  return sub;
}

/**
 * The field words the engine can't trust on a task (`Item::problems`), each as written with the
 * engine's reason; null when there are none. Until they are fixed the engine refuses to tick the
 * task or change its fields, and says how to fix it.
 */
export function problems(item) {
  if (!item.problems?.length) return null;
  const one = ({ word, why }) =>
    h("span", { class: "field problem", title: `${word}: ${why}` }, icon("alert", "sm"), mono(word), h("span", { class: "why", text: why }));
  return h("span", { class: "problems" }, item.problems.map(one));
}

/**
 * A task's fields in a note's page, as the agenda shows them: its days in words, then what a row
 * says besides them. The line in the file keeps its field words.
 */
export function fieldChips(item) {
  const days = [...DAYS, ["created", "Created"]].flatMap(([field, word]) => {
    const iso = isoDate(item.fields?.[field]);
    if (!iso) return [];
    const late = field === "due" && iso < today() && !item.done;
    const n = daysFrom(today(), iso);
    const when = n === 0 ? "today" : n === 1 ? "tomorrow" : shortDate(iso);
    return [h("span", { class: `field${late ? " late" : ""}`, title: `${word} ${iso}` }, h("span", { class: "k", text: word.toLowerCase() }), when)];
  });
  return [...days, ...about(item, { where: false }), priorityIcon(item)].filter(Boolean);
}

/** Rows a long list shows until asked for all: thousands take seconds to draw. */
const SOME_ROWS = 200;

/** The rows of `list` to draw: its first SOME_ROWS, or all once its button was pressed. `key`
 * names the list among those on screen. */
export const someOf = (key, list) => (S.allRows.has(key) ? list : list.slice(0, SOME_ROWS));

/** The button under a list cut short by `someOf` that shows the rest; null when nothing is cut. */
export function showAll(key, list, noun) {
  if (list.length <= SOME_ROWS || S.allRows.has(key)) return null;
  const all = () => {
    S.allRows.add(key);
    render();
  };
  return h("button", { class: "btn more-rows", type: "button", onclick: all }, `Show all ${plural(list.length, noun)}`);
}

/**
 * A task as a row. `where`: show the note and section it is in (the agenda). `group`: the agenda
 * group it is in, or the Day view's (`day`). `unstarted`: it starts after today.
 */
export function taskRow(item, { where, group, unstarted } = {}) {
  const sub = [problems(item), ...about(item, { where, group, unstarted })].filter(Boolean);
  const kinds = ["row", item.done && "done", unstarted && "unstarted", !where && "bare", !where && item.parent && "child"];
  const row = h(
    "li",
    { class: kinds.filter(Boolean).join(" "), data: { key: item.id, item: item.id, path: item.path } },
    checkbox(item),
    h("div", { class: "body" }, h("div", { class: "text" }, rewriting(item) ?? itemText(item)), sub.length ? h("div", { class: "sub" }, sub) : null),
    where ? noteLink(item) : null,
    h("div", { class: "meta" }, priorityIcon(item), dateCell(item, group)),
  );
  row.addEventListener("click", () => select(row));
  row.addEventListener("dblclick", () => openNote(item.path, item.id));
  row.addEventListener("contextmenu", (e) => menu(e, item));
  return row;
}

/** Reads the workspace's headings, for the rows that say which section of its note a task is in. */
export async function readSections() {
  S.sections = new Map((await api.query({ kind: "heading" })).map((heading) => [heading.id, heading.text]));
}

function noteLink(item) {
  const section = S.sections.get(item.section);
  const title = titleOf(item.path);
  const go = (e) => {
    e.stopPropagation();
    openNote(item.path, item.id);
  };
  return h(
    "button",
    { class: "notelink where", type: "button", title: `${item.path}${section ? ` › ${section}` : ""}. Open the note (Enter)`, onclick: go },
    h("span", { text: title }),
    section && section !== title ? h("span", { class: "sec", text: section }) : null,
  );
}

export const failed = (error) => toast({ kind: "warn", glyph: "alert", title: api.problem(error), timeout: 8000 });
