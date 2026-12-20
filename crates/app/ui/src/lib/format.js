// Pure helpers, no DOM: words, dates, how an item reads (its day, status, text parts and chips),
// when a task happens (the engine's `When`, when.rs) and the places a task can go. Everything a
// view shows of an item is worked out here; the components only draw it. Ported from the old
// items.js, when.js, dom.js, dialogs.js and app.js without changing what any of it says.

// ---------- words ----------

/** Lowercase with accents and ʻokina taken out, as the engine's `search_key` folds what it searches. */
export const fold = (s) =>
  s
    .normalize("NFD")
    .replace(/[\u0300-\u036f\u02bb]/g, "")
    .toLowerCase();

export const plural = (n, one, many = `${one}s`) => `${n.toLocaleString()} ${n === 1 ? one : many}`;

/** Words as a sentence: a capital first, and a full stop unless one ends it. */
export const sentence = (words) => {
  const s = words.charAt(0).toUpperCase() + words.slice(1);
  return /[.!?]$/.test(s) ? s : `${s}.`;
};

/** A list as said in a sentence: `a`, `a or b`, `a, b or c`. */
export const either = (list) => (list.length < 2 ? list.join("") : `${list.slice(0, -1).join(", ")} or ${list.at(-1)}`);

/** A list joined with `and`: `a`, `a and b`, `a, b and c`. */
export const and = (words) => (words.length > 1 ? `${words.slice(0, -1).join(", ")} and ${words.at(-1)}` : words[0]);

const CAPS = { " ": "Space", Delete: "Del", Backspace: "⌫", ArrowUp: "↑", ArrowDown: "↓" };

/** A key as the keymap names it (`Shift+Delete`), as the keys to press together: `["Shift", "Del"]`. */
export const keysOf = (key) => key.split("+").map((part) => CAPS[part] ?? part);

export const titleOf = (path) => path.slice(path.lastIndexOf("/") + 1).replace(/\.[^.]*$/, "");

/** The folders the mine leaves out (`Summary::left_out`), as a clause: "" when none. */
export function leftOut(summary) {
  const folders = summary?.left_out ?? [];
  if (!folders.length) return "";
  const one = folders.length === 1;
  return `${folders.join(", ")} ${one ? "has its" : "have their"} own .lode.toml or .obsidian/, so ${one ? "it's" : "they're"} left out`;
}

/** Which files a link by `name`, a name two or more files have, could mean: `files`, by path. */
export const could = (name, files) => `“${name}” could be ${either(files)}`;

// ---------- dates ----------
// Dates are the YYYY-MM-DD strings notes hold, read in the computer's own time zone.

export const WD = ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"];
export const MO = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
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

/** `n` months after `iso`, on the month's last day when it is shorter. */
export function addMonths(iso, n) {
  const d = dayOf(iso);
  const to = new Date(d.getFullYear(), d.getMonth() + n, 1);
  to.setDate(Math.min(d.getDate(), new Date(to.getFullYear(), to.getMonth() + 1, 0).getDate()));
  return isoOf(to);
}

export const weekStart = (iso) => addDays(iso, -((dayOf(iso).getDay() + 6) % 7));
export const daysFrom = (a, b) => Math.round((dayOf(b) - dayOf(a)) / 864e5);

/** The day a field starts with, as the engine's date conditions read it. */
export const isoDate = (value) => (/^\d{4}-\d{2}-\d{2}/.test(value ?? "") ? value.slice(0, 10) : null);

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

// ---------- items ----------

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

/** The agenda's groups (agenda.rs), in its order, as people read them: a name and the days it spans, from today and the agenda. */
export const GROUPS = [
  { key: "overdue", name: "Overdue", range: () => "oldest first" },
  { key: "today", name: "Today", range: (t) => shortDate(t) },
  { key: "unplanned", name: "Unplanned", range: (t, agenda) => `in the inbox ${agenda.unplanned_after} days or more, no date yet` },
  { key: "week", name: "Next 7 days", range: (t) => `to ${shortDate(addDays(t, 7))}` },
  { key: "later", name: "Later", range: () => "" },
  { key: "undated", name: "No date", range: () => "" },
];

/** Every open task in an agenda (agenda.rs), in its groups' order. */
export const tasksOf = (agenda) => agenda.groups.flatMap((g) => g.items);

/** The priorities a task can have, "" for none, highest first: what the new-task dialog offers. */
export const PRIORITIES = ["", "highest", "high", "medium", "low", "lowest"];

/** A task's priorities: their icon and where they sort, none between medium and low. */
const PRIORITY = { highest: ["p-up2", 0], high: ["p-up2", 1], medium: ["p-up", 2], low: ["p-down", 4], lowest: ["p-down2", 5] };
export const priorityRank = (item) => PRIORITY[item.fields?.priority]?.[1] ?? 3;
/** The icon of priority `p`, a name in PRIORITIES; none for "". */
export const priorityGlyph = (p) => PRIORITY[p]?.[0];

/** The task's priority as a row shows it: `{ name, glyph }`, or null when it has none. */
export function priorityOf(item) {
  const p = item.fields?.priority;
  return PRIORITY[p] ? { name: p, glyph: priorityGlyph(p) } : null;
}

/** Each status's name, its checkbox's look (style.css `.check.<check>`) and its query split. */
export const STATUS = {
  todo: { name: "Todo", check: "", split: "s-open" },
  doing: { name: "Doing", check: "progress", split: "s-prog" },
  done: { name: "Done", check: "on", split: "s-done" },
  cancelled: { name: "Cancelled", check: "cancelled", split: "s-canc" },
};

/** How the task repeats, as the date picker words it, when its fields say it does. */
export const repeats = ({ fields, when }) => (fields?.every && when?.rule ? `${when.rule.text}${when.when_done ? " when done" : ""}` : null);

// Code spans, wikilinks, Markdown links and tags in an item's text, so they can be shown as such.
const SPANS = /(`+)(.+?)\1|!?\[\[(.+?)\]\]|!?\[([^\]]*)\]\(([^)\s]*)\)|#([\p{L}\p{N}_/-]+)/gu;

function wikiParts(inside) {
  const [ref, display] = inside.split(/\\?\|/);
  const [target, sub] = ref.split("#");
  return [target, display ?? (sub ? `${target} › ${sub}` : target)];
}

function decode(s) {
  try {
    return decodeURIComponent(s);
  } catch {
    // Not percent-encoded as a URL would be: the link is meant as written.
    return s;
  }
}

/**
 * An item's words in parts: `{ text }`, `{ code }`, `{ tag }` (only the tags the engine read in
 * it) and `{ link, shown }` (a wikilink's or Markdown link's target and the words it shows).
 */
export function partsOf(item) {
  const out = [];
  let at = 0;
  for (const m of item.text.matchAll(SPANS)) {
    const [whole, , code, wiki, label, href, tag] = m;
    if (tag !== undefined && !(item.tags ?? []).includes(tag)) continue;
    if (m.index > at) out.push({ text: item.text.slice(at, m.index) });
    at = m.index + whole.length;
    if (code !== undefined) out.push({ code });
    else if (tag !== undefined) out.push({ tag });
    else {
      const [link, shown] = wiki !== undefined ? wikiParts(wiki) : [decode(href.split("#")[0]), label || href];
      out.push({ link, shown });
    }
  }
  if (at < item.text.length) out.push({ text: item.text.slice(at) });
  return out;
}

/** An item's words as they read on screen. */
export const plain = (item) =>
  partsOf(item)
    .map((p) => p.text ?? p.code ?? (p.tag !== undefined ? `#${p.tag}` : p.shown))
    .join("");

/**
 * The date a row shows: `{ label, sched, late, today, tip }`, or null for none. `sched`: the day
 * is a planned one, not a deadline, and shows with a clock. In an agenda `group`, or the Day view's
 * (`day`), it is the day the task is planned for and says only what the group doesn't.
 */
export function dateCellOf(item, group) {
  const date = group ? planned(item) : dateOf(item);
  if (!date) return null;
  const now = today();
  const n = daysFrom(now, date.iso);
  const d = dayOf(date.iso);
  let label = n === 0 ? "Today" : n === 1 ? "Tomorrow" : shortDate(date.iso, now);
  if (group === "today" || group === "day") label = "";
  else if (group === "week" && n > 1) label = `${WD[d.getDay()]} ${d.getDate()}`;
  const late = n < 0 && !item.done;
  const tip = `${date.word} ${date.iso}${late ? `, ${plural(-n, "day")} ago` : ""}`;
  const sched = date.field !== "due";
  return { label: sched ? label || date.word.toLowerCase() : label, sched, late, today: !late && n === 0, tip };
}

/** Fields a row shows in its own place, or that say what its checkbox says. */
const SHOWN = new Set(["due", "scheduled", "start", "priority", "every", "created", "time"]);

/**
 * What a row says besides the task's words, as chips `{ text, title?, glyph?, k?, late? }`: its
 * status, when, how it repeats, its other fields. `where`: the row shows its note (the agenda).
 * `group`: the agenda group it is in, or `day`. `unstarted`: the day it starts, after today, as
 * the agenda says (its own `start:` or a parent's), or null.
 */
export function chipsOf(item, { where = false, group = null, unstarted = null } = {}) {
  const sub = [];
  if (item.state === "doing") sub.push({ text: STATUS.doing.name });
  const start = unstarted;
  if (start) sub.push({ title: `Starts ${start}`, glyph: "start", text: `Starts ${shortDate(start)}` });
  if (item.times?.length) sub.push({ title: "Time of day", glyph: "clock", text: item.times.map(slotText).join(", ") });
  const due = group && isoDate(item.fields?.due);
  if (due && due !== planned(item)?.iso) sub.push({ title: `Due ${due}`, k: "due", text: shortDate(due), late: due < today() && !item.done });
  const rule = repeats(item);
  if (rule) sub.push({ title: "Repeats", glyph: "repeat", text: rule });
  for (const [k, v] of Object.entries(item.fields ?? {})) {
    const dated = (k === "done" || k === "cancelled") && isoDate(v);
    if (SHOWN.has(k) || (dated && where)) continue;
    sub.push({ title: dated ? `${k} ${v}` : null, k, text: dated ? shortDate(dated) : v });
  }
  return sub;
}

/**
 * A task's fields in a note's page, as the agenda shows them: its days in words, then what a row
 * says besides them. The line in the file keeps its field words.
 */
export function pageChipsOf(item) {
  const days = [...DAYS, ["created", "Created"]].flatMap(([field, word]) => {
    const iso = isoDate(item.fields?.[field]);
    if (!iso) return [];
    const late = field === "due" && iso < today() && !item.done;
    const n = daysFrom(today(), iso);
    const when = n === 0 ? "today" : n === 1 ? "tomorrow" : shortDate(iso);
    return [{ title: `${word} ${iso}`, k: word.toLowerCase(), text: when, late }];
  });
  return [...days, ...chipsOf(item, { where: false })];
}

// ---------- when a task happens (when.rs) ----------

/** The days of the week, Monday first as the calendar has them. */
export const WEEKDAYS = ["Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday", "Sunday"];

/** 0 for Monday. */
export const weekdayOf = (iso) => (dayOf(iso).getDay() + 6) % 7;

/**
 * When a task happens, the one value the picker edits, as when.rs has it:
 * - `due`, `scheduled` and `start` are YYYY-MM-DD or null.
 * - `times` are model.rs's Slots.
 * - `rule` is null when it doesn't repeat. One the picker builds is `{ unit, every, days, on }`,
 *   `unit` one of "day", "weekday", "week", "month" and "year". A weekly rule's `days` index
 *   WEEKDAYS, and none means its date's own. A monthly rule's `on` is `{ day }` or
 *   `{ nth, weekday }` (`nth` -1 for the last), and null means its date's own day. The engine
 *   adds `text`, the rule as written; a rule the picker can't build is `{ text }` alone.
 * - `when_done` and `until` (YYYY-MM-DD or null) count only with a rule.
 */
export const NONE = Object.freeze({ due: null, scheduled: null, start: null, times: [], rule: null, when_done: false, until: null });

/** When `item` (model.rs) happens, as the engine read it from its fields. */
export const whenOf = (item) => ({ ...NONE, ...item.when });

/** A rule the picker can't build, kept as written. */
export const writtenRule = (rule) => Boolean(rule && !rule.unit);

/** How each day reads, in the order the picker offers them. */
export const DAY_WORDS = { scheduled: "Do on", due: "Deadline", start: "Hide until" };
/** What each day means, in the line at the top of its picker. */
export const DAY_MEANS = { scheduled: "Shows in Agenda & Day", due: "Turns red if missed", start: "Hidden until this day" };
const MANY = { 2: "Twice", 3: "Three times", 4: "Four times" };

export function ordinal(n) {
  const teen = n % 100 > 10 && n % 100 < 14;
  return `${n}${(!teen && ["th", "st", "nd", "rd"][n % 10]) || "th"}`;
}

/** A monthly rule's `on`, in words: `3rd`, `last Friday`. */
export const monthDay = (on) => (on.day ? ordinal(on.day) : `${on.nth < 0 ? "last" : ordinal(on.nth)} ${WEEKDAYS[on.weekday]}`);
/** Whether two monthly `on`s are the same day. */
export const sameOn = (a, b) => a.day === b.day && a.nth === b.nth && a.weekday === b.weekday;

/** Times as the picker shows them, such as `09:00`, `09:00-10:15` or `09:00, 21:00`. */
export const spans = (times) => times.map((t) => (t.end ? `${t.start}-${t.end}` : t.start)).join(", ");

/** A time of day typed as `9`, `09`, `9:30`, `930`, `9.30` or `9pm`, as `HH:MM`; null when it isn't one. */
export function clock(typed) {
  const m = /^(\d{1,2})(?:[:.h]?(\d{2}))?(?: ?([ap])m?)?$/.exec(typed.trim().toLowerCase());
  if (!m) return null;
  let hour = Number(m[1]);
  const minute = Number(m[2] ?? 0);
  if (m[3] && (hour < 1 || hour > 12)) return null;
  if (m[3]) hour = (hour % 12) + (m[3] === "p" ? 12 : 0);
  return hour < 24 && minute < 60 ? `${pad(hour)}:${pad(minute)}` : null;
}

/**
 * Times typed as `9`, `9-10:15`, `22-6` or `9, 21`, as model.rs's Slots, each once as the engine
 * takes them; [] for none, null when they aren't times.
 */
export function slotsOf(typed) {
  const slots = [];
  for (const part of typed.split(",")) {
    if (!part.trim()) continue;
    const ends = part.split(/[-–]/).map(clock);
    const [start, end] = ends;
    if (ends.length > 2 || !start || (ends.length === 2 && (!end || end === start))) return null;
    if (!slots.some((s) => s.start === start && s.end === end)) slots.push(end ? { start, end } : { start });
  }
  return slots;
}

const minutesOf = (hhmm) => Number(hhmm.slice(0, 2)) * 60 + Number(hhmm.slice(3));

/** How long a span lasts, such as `1 h 15 min`; one that ends before it starts ends the next day. */
function lasting(slot) {
  const n = (minutesOf(slot.end) - minutesOf(slot.start) + 1440) % 1440;
  return [Math.floor(n / 60) && `${Math.floor(n / 60)} h`, n % 60 && `${n % 60} min`].filter(Boolean).join(" ");
}

/** Times of day in words, such as `At 09:00`, `From 22:00 to 06:00 the next day · 8 h` or `Twice a day: 09:00 and 21:00`. */
export function timesSaid(times) {
  if (!times.length) return "No time of day";
  const [one] = times;
  const overnight = one.end < one.start ? " the next day" : "";
  if (times.length === 1) return one.end ? `From ${one.start} to ${one.end}${overnight} · ${lasting(one)}` : `At ${one.start}`;
  return `${MANY[times.length] ?? `${times.length} times`} a day: ${and(times.map(slotText))}`;
}

/** The first day after `iso` that is `weekday` (0 Monday). */
export const following = (iso, weekday) => addDays(iso, ((weekday - weekdayOf(iso) + 6) % 7) + 1);

/**
 * A day typed as `tod`, `tom`, a weekday (`fri`, the next one), `wknd`, `next week`, `+3`, `+2w`,
 * `+1m` or `2026-12-24`, counted from `now`, as YYYY-MM-DD; "" for no day, null when it isn't one.
 */
export function dayFrom(typed, now) {
  const t = typed.trim().toLowerCase().replace(/\s+/g, " ");
  if (!t) return "";
  if (/^\d{4}-\d{2}-\d{2}$/.test(t)) return isoOf(dayOf(t)) === t ? t : null;
  const ahead = /^\+(\d{1,3}) ?([dwmy]?)$/.exec(t);
  if (ahead) {
    const [n, unit] = [Number(ahead[1]), ahead[2] || "d"];
    return unit === "d" || unit === "w" ? addDays(now, unit === "w" ? 7 * n : n) : addMonths(now, unit === "y" ? 12 * n : n);
  }
  if (t.length >= 3 && "today".startsWith(t)) return now;
  if (t.length >= 3 && "tomorrow".startsWith(t)) return addDays(now, 1);
  if (t === "wknd" || t === "weekend" || t === "this weekend") return weekdayOf(now) >= 5 ? now : following(now, 5);
  if (t === "next week") return following(now, 0);
  const day = t.length >= 2 ? WEEKDAYS.findIndex((name) => name.toLowerCase().startsWith(t)) : -1;
  return day < 0 ? null : following(now, day);
}

/** `when` in a few words, such as “Due Thu 10 Dec · 09:00 · every week until Sun 31 Jan”; "" for none. */
export function whenSummary(when) {
  const days = Object.keys(DAY_WORDS)
    .filter((field) => when[field])
    .map((field) => `${DAY_WORDS[field]} ${shortDate(when[field])}`);
  const times = when.times.length ? [spans(when.times).replaceAll("-", "–")] : [];
  const until = when.until ? ` until ${shortDate(when.until)}` : "";
  const repeat = when.rule?.text ? [`${when.rule.text}${when.when_done ? " when done" : ""}${until}`] : [];
  return [...days, ...times, ...repeat].join(" · ");
}

// ---------- places a task can go (the place picker) ----------

/** Rows the place picker draws at most; typing narrows the rest down. */
export const SHOWN_PLACES = 80;

/**
 * Every note, its own note first, each followed by its headings: where a task can go. A heading
 * that only repeats the note's title is left out, since last under it is the note's end. Each place
 * is `{ to, label, path, find, inbox?, heading?, depth?, noteAt? }`, `to` a `Place` (model.rs), null
 * for today's inbox when `inbox` (its path) is offered; a heading's `noteAt` is where its note is
 * in the list. An index, not the note itself: the dialog holds the list as state, whose proxies
 * make the note reached through a heading another object than the one in the list.
 */
export function placesOf(notes, headings, near, inbox) {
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
    const noteAt = out.length;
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
        noteAt,
        find: fold(`${note.path} ${x.text}`),
      });
    }
  }
  return out;
}

/** The places that hold every word typed, each heading with its note above it. */
export function matchingPlaces(all, typed) {
  const words = fold(typed).split(/\s+/).filter(Boolean);
  if (!words.length) return all;
  const kept = new Set();
  all.forEach((place, at) => {
    if (!words.every((word) => place.find.includes(word))) return;
    kept.add(at);
    if (place.noteAt != null) kept.add(place.noteAt);
  });
  return all.filter((place, at) => kept.has(at));
}

export const folderOf = (path) => (path.includes("/") ? path.slice(0, path.lastIndexOf("/") + 1) : "");

// ---------- queries ----------

const isMap = (v) => v?.constructor === Object;

/** The engine's `Query` from the query builder's values, blank ones left out, inside `dates` too. */
export const wireQuery = (q) =>
  Object.fromEntries(
    Object.entries(q)
      .map(([k, v]) => [k, typeof v === "string" ? v.trim() : isMap(v) ? wireQuery(v) : v])
      .filter(([, v]) => v !== undefined && v !== "" && !(isMap(v) && !Object.keys(v).length)),
  );
