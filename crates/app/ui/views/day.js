// Day: one day planned by the hour. The tasks planned for it with a time stand on a timeline, side
// by side where they overlap, with the free time between them; the others are listed beside it.
// plan.js works out where everything goes and this draws it. Moving a block, with Alt+↑/↓ or the
// mouse, rewrites the task's [time::] field; those keys never move a task in its note here. Today
// also lists the open tasks planned for days gone by, since today is the first day they can be done.

import { act, edit, menu, nudge, rewriting, setting } from "../actions.js";
import * as api from "../api.js";
import { FIRST_QUERY, S, emptyWorkspace, openNote, picked, refresh, render, select } from "../app.js";
import { h, hints, icon, kbd, mono, toast, viewHead } from "../dom.js";
import {
  addDays,
  checkbox,
  daysFrom,
  failed,
  itemText,
  longDate,
  plain,
  priorityIcon,
  readSections,
  slotText,
  showAll,
  someOf,
  taskRow,
  titleOf,
  today,
} from "../items.js";
import { STEP, clock, moved, plan } from "../plan.js";
import { whenOf } from "../when.js";

/** Pixels a minute takes on the timeline: style.css draws with it as `--px`. */
const PX = 1;

export async function load() {
  const date = S.date ?? today();
  const dates = { day: { after: date, before: date } };
  const overdue = { ...FIRST_QUERY, started: date, dates: { day: { before: addDays(date, -1) } } };
  const [, open, done, late] = await Promise.all([
    readSections(),
    api.query({ kind: "task", done: false, dates }),
    api.query({ kind: "task", state: "done", dates }),
    date === today() ? api.query(overdue) : [],
  ]);
  S.day = { date, items: [...open, ...done], late };
}

export function draw(main) {
  const day = S.day ?? { date: S.date ?? today(), items: [], late: [] };
  const p = plan(day.items, day.date);
  main.append(head(p));
  if (!S.summary.notes) return main.append(h("div", { class: "scroll" }, emptyWorkspace()));
  const hours = h("div", { class: "hours-scroll" }, timeline(p));
  main.append(h("div", { class: "dayview" }, hours, anytime(p, day.late)));
  hours.scrollTop = scrolled(p, hours.clientHeight);
  hours.addEventListener("scroll", () => (seen.top = hours.scrollTop));
}

export const keys = {
  "[": () => step(-1),
  "]": () => step(1),
  t: () => step(0),
  "Alt+ArrowUp": () => shift(-STEP),
  "Alt+ArrowDown": () => shift(STEP),
};

/** Shows the day `by` days from the one shown, or today when `by` is 0. */
function step(by) {
  S.date = by ? addDays(S.date ?? today(), by) : null;
  if (!by) seen.date = null;
  S.sel.day = undefined;
  refresh();
}

/**
 * Moves the picked block `by` minutes. A task with no time has none to move: it stays where it is
 * in its note and on the day, and the notice offers to give it one.
 */
function shift(by) {
  const row = picked();
  const block = S.day && plan(S.day.items, S.day.date).blocks.find((b) => b.key === row?.dataset.key);
  if (block) return retime(block, by);
  if (!row) return;
  const id = row.dataset.item;
  nudge(id);
  toast({
    glyph: "clock",
    title: "This task has no time of day",
    detail: h("span", {}, kbd("Alt", "↑"), " and ", kbd("Alt", "↓"), " move a time on the timeline by 15 minutes. Give it a time first."),
    actions: [{ label: "Set a time", key: "d", glyph: "clock", run: () => act("dates", id) }],
    timeout: 5000,
  });
}

/** Moves the block's time `by` minutes, writing what saving the task's When with it writes. */
async function retime(block, by) {
  const { item, slot } = block;
  const slots = moved(item.times, slot, by);
  if (!slots) return nudge(item.id);
  let changes;
  try {
    ({ changes } = await api.whenWrites(item.id, { ...whenOf(item), times: slots }));
  } catch (error) {
    render();
    return failed(error);
  }
  const was = slotText(item.times[slot]);
  const said = ({ item: now }) => ({
    title: `Moved to ${slotText(slots[slot])}`,
    detail: [`“${plain(now)}”`, " was at ", mono(was), " in ", mono(now.path)],
    undid: "moving",
  });
  return edit(item, setting(changes), said, "moved");
}

/** The day drawn last, and how far down its timeline was scrolled. */
let seen = { date: null, top: 0 };

/**
 * Where the timeline, `height` pixels tall on screen, is scrolled to: where it was, or for a day
 * drawn anew, with now a third of the way down (today) or its first time near the top.
 */
function scrolled(p, height) {
  if (seen.date !== p.date) {
    const top = p.date === today() ? (nowMinutes() - p.from) * PX - height / 3 : ((p.blocks[0]?.start ?? 8 * 60) - 30 - p.from) * PX;
    seen = { date: p.date, top: Math.max(0, top) };
  }
  return seen.top;
}

const nowMinutes = () => {
  const now = new Date();
  return now.getHours() * 60 + now.getMinutes();
};

setInterval(() => {
  const line = document.querySelector("#main .dayview .now");
  line?.style.setProperty("--at", nowMinutes() - Number(line.dataset.from));
}, 30_000);

const duration = (n) => (n < 60 ? `${n} min` : n % 60 ? `${Math.floor(n / 60)} h ${n % 60} min` : `${n / 60} h`);

function head(p) {
  const n = daysFrom(today(), p.date);
  const when = n === 0 ? "Today" : n === 1 ? "Tomorrow" : n === -1 ? "Yesterday" : n > 0 ? `In ${n} days` : `${-n} days ago`;
  const nav = h(
    "div",
    { class: "daynav", role: "group", "aria-label": "Days" },
    h("button", { class: "btn ghost", type: "button", title: "Previous day ([)", "aria-label": "Previous day", onclick: () => step(-1) }, icon("prev")),
    h("button", { class: "btn", type: "button", title: "Today (t)", disabled: n === 0, onclick: () => step(0) }, "Today"),
    h("button", { class: "btn ghost", type: "button", title: "Next day (])", "aria-label": "Next day", onclick: () => step(1) }, icon("next")),
  );
  const view = viewHead(longDate(p.date), when, nav, hints([["[", "]"], "day"], [["t"], "today"], [["j", "k"], "move"], [["Alt", "↑", "↓"], "time ±15 min"]));
  const count = (n, label) => h("span", { class: "pill" }, h("b", { text: n }), label);
  view.querySelector(".grow").append(h("div", { class: "summary" }, count(p.planned, "planned"), count(p.done, "done")));
  return view;
}

function timeline(p) {
  const place = (el, start, len) => {
    el.style.setProperty("--at", start - p.from);
    if (len != null) el.style.setProperty("--len", len);
    return el;
  };
  const hours = [];
  for (let m = p.from; m < p.to; m += 60) hours.push(place(h("li", {}, h("span", { text: clock(m) })), m));
  const lane = h("div", { class: "lane", role: "list", "aria-label": "Times of day" });
  for (const gap of p.gaps) {
    const len = gap.end - gap.start;
    const free = h("div", { class: `gap${len < 30 ? " thin" : ""}`, title: `Free ${clock(gap.start)}–${clock(gap.end)}` }, h("span", { text: `${duration(len)} free` }));
    lane.append(place(free, gap.start, len));
  }
  for (const b of p.blocks) lane.append(place(block(b, p), b.start, b.end - b.start));
  const now = nowMinutes();
  if (p.date === today() && now >= p.from) lane.append(place(h("div", { class: "now", title: "Now", data: { from: p.from } }), now));
  const view = h("div", { class: "timeline" }, h("ol", { class: "hours", "aria-hidden": "true" }, hours), lane);
  view.style.setProperty("--len", p.to - p.from);
  view.style.setProperty("--px", `${PX}px`);
  return view;
}

function block(b, p) {
  const { item } = b;
  const slot = item.times[b.slot];
  const editing = S.rewrite?.key === item.id && S.sel.day?.key === b.key && rewriting(item);
  const look = ["block", item.done && "done", item.blocked && "blocked", b.end - b.start < 45 && "short", editing && "editing"];
  const el = h(
    "div",
    { class: look.filter(Boolean).join(" "), role: "listitem", title: plain(item), data: { key: b.key, item: item.id, path: item.path } },
    checkbox(item),
    h(
      "div",
      { class: "what" },
      h("div", { class: "text" }, editing || itemText(item)),
      h(
        "div",
        { class: "when" },
        h("span", { class: "mono", text: slotText(slot) }),
        item.fields?.recurrence ? h("span", { title: `Repeats ${item.fields.recurrence}` }, icon("repeat", "sm")) : null,
        item.blocked ? h("span", { class: "field blocked", title: "Waits on a task that is still open (⛔)" }, icon("lock", "sm"), "Blocked") : null,
        priorityIcon(item),
        h("span", { class: "in", text: titleOf(item.path) }),
      ),
    ),
  );
  el.style.setProperty("--col", b.col);
  el.style.setProperty("--cols", b.cols);
  el.addEventListener("click", () => select(el));
  el.addEventListener("dblclick", () => openNote(item.path));
  el.addEventListener("contextmenu", (e) => menu(e, item));
  el.addEventListener("pointerdown", (e) => drag(e, el, b, p));
  return el;
}

/** Follows the mouse with the block, a step at a time, and moves the task's time where it lets go. */
function drag(e, el, b, p) {
  if (e.button !== 0 || e.target.closest("button, a, input")) return;
  select(el);
  const from = e.clientY;
  let by = 0;
  const follow = (e) => {
    const want = Math.round((b.start + (e.clientY - from) / PX) / STEP) * STEP - b.start;
    const slots = want !== by && moved(b.item.times, b.slot, want);
    if (!slots) return;
    by = want;
    el.style.setProperty("--at", b.start + by - p.from);
    el.querySelector(".when .mono").textContent = slotText(slots[b.slot]);
    el.classList.toggle("dragging", by !== 0);
  };
  const end = (e) => {
    el.removeEventListener("pointermove", follow);
    el.removeEventListener("pointerup", end);
    el.removeEventListener("pointercancel", end);
    if (by && e.type === "pointerup") retime(b, by);
    else if (by) render();
  };
  el.setPointerCapture(e.pointerId);
  el.addEventListener("pointermove", follow);
  el.addEventListener("pointerup", end);
  el.addEventListener("pointercancel", end);
}

function anytime(p, late) {
  const press = (...words) => h("p", { class: "tip" }, words);
  const tip = !p.planned
    ? press("Nothing is planned for this day. A task shows here on the day it is scheduled for, else on its due day: press ", kbd("d"), " on one to plan it.")
    : !p.blocks.length
      ? press("Press ", kbd("d"), " on a task and type a time, like 9 or 9-10:30, to put it on the timeline.")
      : null;
  const group = (name, cls, tasks, rowGroup) => [
    h("div", { class: `group-head ${cls}` }, h("h2", { text: name }), h("span", { class: "n", text: tasks.length })),
    tasks.length ? h("ul", { class: `rows ${cls}` }, someOf(`day ${rowGroup}`, tasks).map((item) => taskRow(item, { where: true, group: rowGroup }))) : null,
    showAll(`day ${rowGroup}`, tasks, "task"),
  ];
  return h(
    "aside",
    { class: "anytime scroll", "aria-label": "Anytime" },
    group("Anytime", "", p.anytime, "day"),
    tip,
    late.length ? group("Overdue", "late", late, "overdue") : null,
  );
}
