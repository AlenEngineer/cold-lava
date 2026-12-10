// The workspace's history (`Activity`, model.rs) as the History view and the Map read it: how much
// a day weighs, how long a note has been left alone, and which band of recency that puts it in.

import { daysFrom, isoOf, today } from "./items.js";

/**
 * How much a day counts in the calendar. A note changed is the unit; a note made counts double,
 * since starting one is more than touching one; a task ticked counts like a change. Opening a note
 * is reading, not writing, so it doesn't count, and a task added is a change already counted.
 */
export const weight = (day) => (day ? day.changed + 2 * day.created + day.tasks_done : 0);

/**
 * How long ago a note was last touched, in bands: what the map colours it by and the legend names.
 * A note out of the first three (three months untouched) has gone quiet.
 */
export const BANDS = [
  { upTo: 7, name: "This week" },
  { upTo: 31, name: "This month" },
  { upTo: 92, name: "Past 3 months" },
  { upTo: 366, name: "Past year" },
  { upTo: Infinity, name: "Longer ago" },
];
export const QUIET_DAYS = BANDS[2].upTo;

export const localDay = (rfc3339) => isoOf(new Date(rfc3339));

/** When the note was last changed or opened in lode, whichever is later, and which it was. */
export function lastTouch(note) {
  const opened = note.opened && new Date(note.opened) > new Date(note.changed);
  const at = opened ? note.opened : note.changed;
  return { at, how: opened ? "opened" : "changed", days: Math.max(0, daysFrom(localDay(at), today())) };
}

export const bandOf = (days) => BANDS.findIndex((band) => days < band.upTo);

/** “today”, “3 days ago”, “5 weeks ago”, “8 months ago”, “2 years ago”. */
export function ago(days) {
  if (days <= 0) return "today";
  if (days === 1) return "yesterday";
  const [n, unit] = days < 14 ? [days, "day"] : days < 61 ? [Math.round(days / 7), "week"] : days < 730 ? [Math.round(days / 30.44), "month"] : [Math.floor(days / 365.25), "year"];
  return `${n} ${unit}${n === 1 ? "" : "s"} ago`;
}

const NONE = { created: 0, changed: 0, opened: 0, tasks_done: 0, tasks_added: 0 };

/**
 * Each day's activity by its date. Before lode has kept any history, the days are made from the
 * notes' own dates (their files' modified times, as `history` gives them): `estimated` says so.
 */
export function daysOf(activity) {
  if (activity.days.length) return { byDate: new Map(activity.days.map((d) => [d.date, d])), estimated: false };
  const byDate = new Map();
  const add = (date, what) => {
    const day = byDate.get(date) ?? { date, ...NONE };
    day[what] += 1;
    byDate.set(date, day);
  };
  for (const note of activity.notes) {
    const [first, changed] = [localDay(note.first), localDay(note.changed)];
    add(first, "created");
    if (changed !== first) add(changed, "changed");
  }
  return { byDate, estimated: true };
}

/** Runs of days with something written: the one going on now (today or up to yesterday) and the longest. */
export function streaks(byDate, now = today()) {
  const active = [...byDate.values()].filter((d) => weight(d) > 0).map((d) => d.date).sort();
  let longest = 0;
  let run = 0;
  let prev = null;
  for (const date of active) {
    run = prev && daysFrom(prev, date) === 1 ? run + 1 : 1;
    longest = Math.max(longest, run);
    prev = date;
  }
  const last = active.at(-1);
  const current = last && daysFrom(last, now) <= 1 ? run : 0;
  return { current, longest };
}

/** The level (1 to 4) of each weight above 0, by where it falls among the shown days: GitHub's quartiles. */
export function levels(weights) {
  const sorted = weights.filter((w) => w > 0).sort((a, b) => a - b);
  const at = (q) => sorted[Math.floor(q * (sorted.length - 1))] ?? 0;
  const cuts = [at(0.25), at(0.5), at(0.75)];
  return (w) => (w <= 0 ? 0 : 1 + cuts.filter((cut) => w > cut).length);
}
