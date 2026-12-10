// Dates, priorities and counts, as a person reads them. Dates are the strings notes hold
// (YYYY-MM-DD), compared as strings, in the computer's own time zone.

const pad = (n) => String(n).padStart(2, "0");
const isoOf = (d) => `${d.getFullYear()}-${pad(d.getMonth() + 1)}-${pad(d.getDate())}`;

function dateOf(iso) {
  const [y, m, d] = iso.split("-").map(Number);
  return new Date(y, m - 1, d);
}

export const today = () => isoOf(new Date());

export function addDays(iso, days) {
  const d = dateOf(iso);
  d.setDate(d.getDate() + days);
  return isoOf(d);
}

/** `value` when it is a date as YYYY-MM-DD, else null. */
export const isoDate = (value) =>
  typeof value === "string" && /^\d{4}-\d{2}-\d{2}$/.test(value) ? value : null;

const monthDay = new Intl.DateTimeFormat(undefined, { month: "short", day: "numeric" });
const monthDayYear = new Intl.DateTimeFormat(undefined, { month: "short", day: "numeric", year: "numeric" });
const monthYear = new Intl.DateTimeFormat(undefined, { month: "long", year: "numeric" });
const weekday = new Intl.DateTimeFormat(undefined, { weekday: "long" });
const ago = new Intl.RelativeTimeFormat(undefined, { numeric: "auto" });

/** "Nov 12", with the year when it isn't this year's. */
export function shortDate(iso, now = today()) {
  return (iso.slice(0, 4) === now.slice(0, 4) ? monthDay : monthDayYear).format(dateOf(iso));
}

/** "today", "tomorrow", "Friday", "3 days ago", "in 2 weeks". */
export function relative(iso, now = today()) {
  const days = Math.round((dateOf(iso) - dateOf(now)) / 86_400_000);
  if (days > 1 && days < 7) return weekday.format(dateOf(iso));
  if (Math.abs(days) < 14) return ago.format(days, "day");
  if (Math.abs(days) < 60) return ago.format(Math.round(days / 7), "week");
  return ago.format(Math.round(days / 30), "month");
}

/** A field that may hold a date, for showing. */
export const dateWords = (value) => (isoDate(value) ? shortDate(value) : value);

/** "November 2026", from "2026-11". */
export const monthName = (yearMonth) => monthYear.format(dateOf(`${yearMonth}-01`));

/** The last day of a month, from "2026-11". */
export function monthEnd(yearMonth) {
  const [y, m] = yearMonth.split("-").map(Number);
  return isoOf(new Date(y, m, 0));
}

/** The Tasks plugin's priorities, as the engine names them, in order. */
export const PRIORITIES = {
  highest: { rank: 0, label: "Highest" },
  high: { rank: 1, label: "High" },
  medium: { rank: 2, label: "Medium" },
  low: { rank: 4, label: "Low" },
  lowest: { rank: 5, label: "Lowest" },
};

/** Where an item sorts among priorities; no priority sits between medium and low, as in Tasks. */
export const priorityRank = (item) => PRIORITIES[item.fields?.priority]?.rank ?? 3;

export const count = (n, one, many = `${one}s`) => `${n.toLocaleString()} ${n === 1 ? one : many}`;

/** Plain string order (paths, ISO dates), as the engine sorts, not by locale. */
export const byText = (a, b) => (a < b ? -1 : a > b ? 1 : 0);
