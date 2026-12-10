// A day's plan, worked out from the tasks planned for it alone: each time a task has as a block on
// the timeline, side by side with the blocks it overlaps; the free time between blocks; and the
// tasks with no time. The Day view only draws it.

import { priorityRank } from "./items.js";

/** The grid a dragged block snaps to and the step keys move one by, in minutes. */
export const STEP = 15;
/** How long a time without an end is drawn, in minutes. */
const SHORT = 30;
const DAY = 24 * 60;
/** The timeline starts at 06:00, or on the hour of an earlier block, and ends at midnight. */
const FIRST = 6 * 60;

const pad = (n) => String(n).padStart(2, "0");

/** `HH:MM` as minutes after midnight, up to `24:00`; null when it isn't a time of day. */
export function minutes(hhmm) {
  const m = /^(\d{1,2}):(\d{2})$/.exec(hhmm ?? "");
  const n = m && Number(m[1]) * 60 + Number(m[2]);
  return m && Number(m[2]) < 60 && n <= DAY ? n : null;
}

export const clock = (n) => `${pad(Math.floor(n / 60))}:${pad(n % 60)}`;

/** Slots as a `[time::]` field holds them: `09:00-10:15, 21:00`. */
export const written = (slots) => slots.map((slot) => (slot.end ? `${slot.start}-${slot.end}` : slot.start)).join(", ");

/** The slots with slot `i` moved `by` minutes, or null when it would leave the day. */
export function moved(slots, i, by) {
  const start = minutes(slots[i].start) + by;
  const end = minutes(slots[i].end);
  const to = end == null ? null : end + by;
  if (start < 0 || start >= DAY || (to != null && (to < 0 || to > DAY))) return null;
  const slot = to == null ? { start: clock(start) } : { start: clock(start), end: clock(to) };
  return slots.map((s, j) => (j === i ? slot : s));
}

const last = (yes) => (yes ? 1 : 0);
/** Open before done, waiting on nothing before blocked, then by priority. */
const order = (a, b) => last(a.done) - last(b.done) || last(a.blocked) - last(b.blocked) || priorityRank(a) - priorityRank(b);

/**
 * The plan of `date` from the tasks planned for it (`Item::day`), open and done: `blocks`, one for
 * each of a task's `times` (a time without an end is a short one, a span that ends past midnight
 * stops there), in time order, each in column `col` of the `cols` that blocks overlapping it stand
 * in; `gaps`, the free time between blocks, of a step or more; `anytime`, the tasks with no time;
 * `from` and `to`, the minutes the timeline shows; and how many tasks are `planned` and `done`.
 */
export function plan(items, date) {
  const blocks = [];
  const anytime = [];
  for (const item of items) {
    const at = (item.times ?? []).flatMap((slot, i) => {
      const start = minutes(slot.start);
      const end = minutes(slot.end);
      if (start == null || start === DAY) return [];
      const stop = end == null || end === start ? Math.min(start + SHORT, DAY) : end < start ? DAY : end;
      return [{ key: `${item.id}@${i}`, item, slot: i, start, end: stop }];
    });
    if (at.length) blocks.push(...at);
    else anytime.push(item);
  }
  side(blocks);
  return {
    date,
    planned: items.length,
    done: items.filter((item) => item.done).length,
    from: Math.min(FIRST, ...blocks.map((b) => b.start - (b.start % 60))),
    to: DAY,
    blocks,
    gaps: free(blocks),
    anytime: anytime.sort(order),
  };
}

/** Puts overlapping blocks side by side: each in the first column free when it starts. */
function side(blocks) {
  blocks.sort((a, b) => a.start - b.start || b.end - a.end);
  let run = [];
  let ends = [];
  const close = () => run.forEach((b) => (b.cols = ends.length));
  for (const b of blocks) {
    if (run.length && b.start >= Math.max(...ends)) {
      close();
      [run, ends] = [[], []];
    }
    const col = ends.findIndex((end) => end <= b.start);
    b.col = col < 0 ? ends.length : col;
    ends[b.col] = b.end;
    run.push(b);
  }
  close();
  blocks.sort((a, b) => a.start - b.start || a.col - b.col);
}

function free(blocks) {
  const gaps = [];
  let end = null;
  for (const b of blocks) {
    if (end != null && b.start - end >= STEP) gaps.push({ start: end, end: b.start });
    end = Math.max(end ?? b.end, b.end);
  }
  return gaps;
}
