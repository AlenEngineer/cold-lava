// When a task happens, as one value of its days, times and repeat. It is read from an item's
// fields and written back as fields, one SetField each, whose text FIELDS and `token` make. The
// picker edits it, for a new task or on one.

import * as api from "./api.js";
import { close, head, keys, open } from "./dialogs.js";
import { h, icon, kbd } from "./dom.js";
import { addDays, dayOf, daysFrom, isoOf, longDate, monthOf, shortDate, today, weekStart } from "./items.js";

/** The days of the week as the Tasks plugin names them, Monday first as the calendar has them. */
const WEEKDAYS = ["Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday", "Sunday"];

/** 0 for Monday. */
const weekdayOf = (iso) => (dayOf(iso).getDay() + 6) % 7;

/**
 * When a task happens, the one value the picker edits:
 * - `due`, `scheduled` and `start` are YYYY-MM-DD or null.
 * - `times` are model.rs's Slots.
 * - `rule` is null when it doesn't repeat. A rule the picker builds is `{ unit, every, days, on }`,
 *   `unit` one of "day", "weekday", "week", "month" and "year". A weekly rule's `days` index
 *   WEEKDAYS, and none means its date's own. A monthly rule's `on` is `{ day }` or
 *   `{ nth, weekday }` (`nth` -1 for the last), and null means its date's own day. A rule the
 *   picker can't build is `{ text }`, kept as written.
 * - `whenDone` and `until` (YYYY-MM-DD or null) count only with a rule.
 */
export const NONE = Object.freeze({ due: null, scheduled: null, start: null, times: [], rule: null, whenDone: false, until: null });

/** How each day reads, in the order the picker offers them. */
const DAY_WORDS = { due: "Due", scheduled: "Scheduled", start: "Starts" };

/** What each day means, in the line under its name: the one to pick for “do it at 9:00” is Scheduled. */
const DAY_MEANS = { due: "the day it must be done by", scheduled: "the day you'll do it, at a time", start: "hidden until this day" };

/** Written before a Tasks plugin field's value, as the engine's fields.rs has them. Any other field is `[name:: value]`. */
const SIGNS = { recurrence: "🔁", start: "🛫", scheduled: "⏳", due: "📅" };

/** A field as the engine writes it. */
export const token = (name, value) => (SIGNS[name] ? `${SIGNS[name]} ${value}` : `[${name}:: ${value}]`);

/**
 * Every field a When writes, with its value or null for none, in the order they are sent. The
 * engine adds a new emoji field at the end of the line, so the Tasks plugin's go last, in the order
 * it writes them, and lode's own (Dataview's form) before them.
 */
const FIELDS = [
  ["time", (w) => (w.times.length ? spans(w.times) : null)],
  ["until", (w) => (w.rule ? w.until : null)],
  ["recurrence", (w) => (w.rule ? `${ruleText(w.rule)}${w.whenDone ? " when done" : ""}` : null)],
  ["start", (w) => w.start],
  ["scheduled", (w) => w.scheduled],
  ["due", (w) => w.due],
];

/** Each field `when` writes, as `[name, value]`, value null where it writes none. */
const fieldsOf = (when) => FIELDS.map(([name, of]) => [name, of(when) ?? null]);

const isDay = (value) => /^\d{4}-\d{2}-\d{2}$/.test(value ?? "");

/** The field `item` writes its rule in, `🔁` or else `[repeat:: ]` as the Tasks plugin's Dataview format has it. */
const ruleField = (item) => (item?.fields?.recurrence == null && item?.fields?.repeat != null ? "repeat" : "recurrence");

/** When `item` (model.rs) happens, as its fields say. */
export function whenOf(item) {
  const fields = item.fields ?? {};
  const day = (name) => (isDay(fields[name]) ? fields[name] : null);
  const [rule, whenDone] = ruleOf(fields[ruleField(item)] ?? "");
  return {
    due: day("due"),
    scheduled: day("scheduled"),
    start: day("start"),
    times: item.times ?? [],
    rule,
    whenDone,
    until: day("until"),
  };
}

/**
 * What saving `now` over `was` writes to `item` (null for a task not written yet), in the order it
 * is sent. Each field whose text changes is `{ name, value, was }`, with `value` null to take the
 * field out.
 */
export function edits(item, was, now) {
  const before = new Map(fieldsOf(was));
  return fieldsOf(now)
    .filter(([name, value]) => value !== before.get(name))
    .map(([name, value]) => ({ name: name === "recurrence" ? ruleField(item) : name, value, was: before.get(name) }));
}

/** The text of the fields `edits` sets, and of those it takes out. */
export const texts = (changes) => ({
  set: changes.filter((c) => c.value).map((c) => token(c.name, c.value)),
  out: changes.filter((c) => !c.value).map((c) => token(c.name, c.was)),
});

function ordinal(n) {
  const teen = n % 100 > 10 && n % 100 < 14;
  return `${n}${(!teen && ["th", "st", "nd", "rd"][n % 10]) || "th"}`;
}

const monthDay = (on) => (on.day ? ordinal(on.day) : `${on.nth < 0 ? "last" : ordinal(on.nth)} ${WEEKDAYS[on.weekday]}`);
const same = (a, b) => a.day === b.day && a.nth === b.nth && a.weekday === b.weekday;

/** A rule as the Tasks plugin words it, such as `every 2 weeks on Monday, Thursday`. */
function ruleText(rule) {
  if (rule.text) return rule.text;
  if (rule.unit === "weekday") return "every weekday";
  const every = rule.every > 1 ? `every ${rule.every} ${rule.unit}s` : `every ${rule.unit}`;
  if (rule.unit === "week" && rule.days.length) return `${every} on ${rule.days.map((d) => WEEKDAYS[d]).join(", ")}`;
  if (rule.unit === "month" && rule.on) return `${every} on the ${monthDay(rule.on)}`;
  return every;
}

const RULE = /^every(?: (\d+))? (day|weekday|week|month|year)s?(?: on (?:the )?(.+))?$/;
const named = (name) => WEEKDAYS.findIndex((day) => day.toLowerCase() === name);

/** The day a monthly rule falls on, from `15th`, `2nd wednesday` or `last friday`; null for any other words. */
function monthOn(words) {
  const day = /^(\d{1,2})(?:st|nd|rd|th)$/.exec(words);
  if (day) return Number(day[1]) >= 1 && Number(day[1]) <= 31 ? { day: Number(day[1]) } : null;
  const nth = /^(last|[1-5](?:st|nd|rd|th)) (\w+)$/.exec(words);
  const at = nth ? named(nth[2]) : -1;
  return at < 0 ? null : { nth: nth[1] === "last" ? -1 : Number(nth[1][0]), weekday: at };
}

/** A rule as `ruleText` words it, read back; null for any other words. */
function built(text) {
  const m = RULE.exec(text.toLowerCase());
  if (!m) return null;
  const [, n, unit, on] = m;
  const rule = { unit, every: Number(n ?? 1), days: [], on: null };
  if (rule.every < 1 || (unit === "weekday" && (n || on))) return null;
  if (!on) return rule;
  if (unit === "week") {
    const days = on.split(/, | and /).map(named);
    return days.includes(-1) ? null : { ...rule, days: [...new Set(days)].sort((a, b) => a - b) };
  }
  const at = unit === "month" && monthOn(on);
  return at ? { ...rule, on: at } : null;
}

/** A task's rule as written, and whether it counts from the day it's done. */
function ruleOf(value) {
  const words = value.trim().replace(/\s+/g, " ");
  const whenDone = / when done$/i.test(words);
  const text = whenDone ? words.slice(0, -" when done".length) : words;
  return text ? [built(text) ?? { text }, whenDone] : [null, false];
}

const pad = (n) => String(n).padStart(2, "0");

/** Times as `[time:: ]` holds them, such as `09:00`, `09:00-10:15` or `09:00, 21:00`. */
const spans = (times) => times.map((t) => (t.end ? `${t.start}-${t.end}` : t.start)).join(", ");

/** A time of day typed as `9`, `09`, `9:30`, `930`, `9.30` or `9pm`, as `HH:MM`; null when it isn't one. */
function clock(typed) {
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
function slotsOf(typed) {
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

const minutes = (hhmm) => Number(hhmm.slice(0, 2)) * 60 + Number(hhmm.slice(3));

/** How long a span lasts, such as `1 h 15 min`; one that ends before it starts ends the next day. */
function lasting(slot) {
  const n = (minutes(slot.end) - minutes(slot.start) + 1440) % 1440;
  return [Math.floor(n / 60) && `${Math.floor(n / 60)} h`, n % 60 && `${n % 60} min`].filter(Boolean).join(" ");
}

/** The first day after `iso` that is `weekday` (0 Monday). */
const following = (iso, weekday) => addDays(iso, ((weekday - weekdayOf(iso) + 6) % 7) + 1);

/** `n` months after `iso`, on the month's last day when it is shorter. */
function addMonths(iso, n) {
  const d = dayOf(iso);
  const to = new Date(d.getFullYear(), d.getMonth() + n, 1);
  to.setDate(Math.min(d.getDate(), new Date(to.getFullYear(), to.getMonth() + 1, 0).getDate()));
  return isoOf(to);
}

/**
 * A day typed as `tod`, `tom`, a weekday (`fri`, the next one), `wknd`, `next week`, `+3`, `+2w`,
 * `+1m` or `2026-12-24`, counted from `now`, as YYYY-MM-DD; "" for no day, null when it isn't one.
 */
function dayFrom(typed, now) {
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
export function summary(when) {
  const days = Object.keys(DAY_WORDS)
    .filter((field) => when[field])
    .map((field) => `${DAY_WORDS[field]} ${shortDate(when[field])}`);
  const times = when.times.length ? [spans(when.times).replaceAll("-", "–")] : [];
  const until = when.until ? ` until ${shortDate(when.until)}` : "";
  const repeat = when.rule ? [`${ruleText(when.rule)}${when.whenDone ? " when done" : ""}${until}`] : [];
  return [...days, ...times, ...repeat].join(" · ");
}

/** The quick picks beside the calendar. Each types its words into the day field. */
const QUICK = [
  ["Today", "tod"],
  ["Tomorrow", "tom"],
  ["This weekend", "wknd"],
  ["Next week", "mon"],
  ["In N days", "+", "+N"],
  ["No date", ""],
];

const UNITS = [
  [null, "Never"],
  ["day", "Daily"],
  ["weekday", "Weekdays"],
  ["week", "Weekly"],
  ["month", "Monthly"],
  ["year", "Yearly"],
];

const NO_DAY = { due: "No due date", scheduled: "Not scheduled", start: "No start date" };
const MANY = { 2: "Twice", 3: "Three times", 4: "Four times" };

/** Whether the picker shows the fields as written: kept open once someone opens it. */
let showWritten = false;

const and = (words) => (words.length > 1 ? `${words.slice(0, -1).join(", ")} and ${words.at(-1)}` : words[0]);

/**
 * Asks when a task happens, starting from `was`. The foot lists the fields saving writes to `item`,
 * the task being changed, and those it takes out. Without `item` it lists them all, for a new task
 * of the `words`. Resolves the When, or null when the person closes it.
 */
export function pickWhen(was, { item = null, words = "" } = {}) {
  return new Promise((resolve) => {
    const now = today();
    let when = was;
    let target = Object.keys(DAY_WORDS).find((field) => was[field]) ?? "due";
    let month = (was[target] ?? now).slice(0, 7);
    let previewed = null;
    let previewing = 0;
    let asked = 0;

    const anchor = () => when.due ?? when.scheduled ?? when.start ?? now;
    const setDay = (iso) => {
      when = { ...when, [target]: iso || null };
      if (iso) month = iso.slice(0, 7);
    };

    /** How each typed field reads words (null when they aren't its kind), what it shows, and where it puts what it read. */
    const FIELD = {
      day: { read: (t) => dayFrom(t, now), show: () => when[target] ?? "", put: setDay },
      time: { read: slotsOf, show: () => spans(when.times), put: (times) => (when = { ...when, times }) },
      every: {
        read: (t) => (/^\d{1,3}$/.test(t.trim()) && Number(t) > 0 ? Number(t) : null),
        show: () => String(when.rule?.every ?? 1),
        put: (every) => (when = { ...when, rule: { ...when.rule, every } }),
      },
      until: { read: (t) => dayFrom(t, now), show: () => when.until ?? "", put: (until) => (when = { ...when, until: until || null }) },
    };
    /** The words in each field while they differ from what it shows, being typed or not understood. */
    const typed = { day: null, time: null, every: null, until: null };
    const wrong = (k) => typed[k] != null && FIELD[k].read(typed[k]) == null;
    const field = (k, label, props = {}) =>
      h("input", { class: "input mono", id: `when-${k}`, "aria-label": label, spellcheck: "false", autocomplete: "off", ...props });
    const inputs = {
      day: field("day", "Day", { placeholder: "tom, fri, +3, 2026-12-24" }),
      time: field("time", "Time of day", { placeholder: "9:30 or 9-10:15" }),
      every: field("every", "Every how many", { class: "input mono every", inputmode: "numeric", maxlength: "3" }),
      until: field("until", "Repeats until", { placeholder: "+4w, 2027-03-31" }),
    };
    for (const [k, input] of Object.entries(inputs)) {
      input.addEventListener("input", () => {
        typed[k] = input.value;
        const value = FIELD[k].read(input.value);
        if (value != null) FIELD[k].put(value);
        sync();
      });
      input.addEventListener("focusout", () => {
        if (wrong(k)) return;
        typed[k] = null;
        input.value = FIELD[k].show();
      });
    }
    const step = (k, by, change) =>
      inputs[k].addEventListener("keydown", (e) => {
        const n = { ArrowUp: by, ArrowDown: -by }[e.key];
        if (!n || e.altKey) return;
        e.preventDefault();
        change(n);
        typed[k] = null;
        sync();
        inputs[k].select();
      });
    step("day", 1, (n) => setDay(when[target] ? addDays(when[target], n) : now));
    // Tab goes on to the time, so the calendar is reached from the day field as a date field's
    // popup is: Alt+↓. PgUp and PgDn turn the month from the field as they do in the calendar.
    inputs.day.addEventListener("keydown", (e) => {
      const months = { PageUp: -1, PageDown: 1 }[e.key];
      if (e.altKey && e.key === "ArrowDown") {
        e.preventDefault();
        grid.querySelector("[data-cursor]")?.focus();
      } else if (months) {
        e.preventDefault();
        setDay(addMonths(when[target] ?? now, months));
        typed.day = null;
        sync();
        inputs.day.select();
      }
    });
    step("every", 1, (n) => (when = { ...when, rule: { ...when.rule, every: Math.max(1, when.rule.every + n) } }));

    const typeDay = (words) => {
      inputs.day.value = words;
      typed.day = words;
      const day = dayFrom(words, now);
      if (day != null) setDay(day);
      inputs.day.focus();
      sync();
    };

    /** Puts `kids` in `box`, keeping focus on the same part of it when it had focus. */
    const refill = (box, kids) => {
      const had = box.contains(document.activeElement) ? document.activeElement.dataset.k : undefined;
      box.replaceChildren(...kids);
      if (had !== undefined) box.querySelector(`[data-k="${had}"]`)?.focus();
    };
    /** ← and → (↑ and ↓ too) pick the radio before or after in the group, as a radio group's keys do. */
    const arrows = (group, move) =>
      group.addEventListener("keydown", (e) => {
        const by = { ArrowLeft: -1, ArrowUp: -1, ArrowRight: 1, ArrowDown: 1 }[e.key];
        if (!by) return;
        e.preventDefault();
        move(by);
        sync();
        root.querySelector(`[data-g="${group.dataset.g}"] [aria-checked="true"]`)?.focus();
      });
    const radio = (k, checked, text, pick, ...kids) =>
      h(
        "button",
        { type: "button", role: "radio", "aria-checked": String(checked), tabindex: checked ? "0" : "-1", data: { k }, text, onclick: () => (pick(), sync()) },
        kids,
      );

    const targets = h("div", { class: "seg targets", role: "radiogroup", "aria-label": "Which day", data: { g: "targets" } });
    const setTarget = (field) => {
      target = field;
      typed.day = null;
      month = (when[field] ?? now).slice(0, 7);
    };
    arrows(targets, (by) => {
      const all = Object.keys(DAY_WORDS);
      setTarget(all[(all.indexOf(target) + by + all.length) % all.length]);
    });
    const drawTargets = () =>
      Object.entries(DAY_WORDS).map(([field, word]) =>
        radio(
          field,
          field === target,
          null,
          () => setTarget(field),
          h("span", { class: "day" }, h("span", { text: word }), h("span", { class: "mono", text: when[field] ? shortDate(when[field], now) : "none" })),
          h("span", { class: "means", text: DAY_MEANS[field] }),
        ),
      );

    const daySaid = h("div", { class: "said" });
    const saidDay = () => {
      if (typed.day?.trim() === "+") return [h("span", { class: "hint", text: "How many? +3 days, +2w weeks, +1m months" })];
      if (wrong("day")) return [h("span", { class: "bad", text: "Not a day: type tod, tom, fri, +3 or 2026-12-24" })];
      const iso = when[target];
      if (!iso) return [NO_DAY[target]];
      const n = daysFrom(now, iso);
      const near = n === 0 ? "today" : n === 1 ? "tomorrow" : n === -1 ? "yesterday" : n > 0 ? `in ${n} days` : `${-n} days ago`;
      return [longDate(iso), h("span", { class: "muted", text: ` · ${near}` })];
    };
    const quick = h(
      "ul",
      { class: "quick", "aria-label": "Quick picks" },
      QUICK.map(([label, words, hint = words]) => {
        const day = words.length > 1 ? dayFrom(words, now) : null;
        return h(
          "li",
          {},
          h(
            "button",
            { type: "button", tabindex: "-1", onclick: () => typeDay(words) },
            h("span", { text: label }),
            h("span", { class: "as mono", text: hint }),
            h("span", { class: "on mono", text: day ? shortDate(day, now) : "" }),
          ),
        );
      }),
    );

    const calTitle = h("span", { class: "t" });
    const grid = h("div", { class: "cal-days", role: "grid", "aria-label": "Days" });
    const turn = (by, word, key, glyph) => {
      const go = () => {
        month = addMonths(`${month}-01`, by).slice(0, 7);
        sync();
      };
      const said = `Month ${word}`;
      return h("button", { class: "btn ghost", type: "button", tabindex: "-1", title: `${said} (${key})`, "aria-label": said, onclick: go }, icon(glyph, "sm"));
    };
    const cal = h(
      "div",
      { class: "cal" },
      h("div", { class: "cal-head" }, calTitle, turn(-1, "before", "PgUp", "left"), turn(1, "after", "PgDn", "right")),
      h(
        "div",
        { class: "cal-wd", "aria-hidden": "true" },
        WEEKDAYS.map((name) => h("span", { text: name.slice(0, 2) })),
      ),
      grid,
    );
    grid.addEventListener("keydown", (e) => {
      const by = { ArrowLeft: -1, ArrowRight: 1, ArrowUp: -7, ArrowDown: 7 }[e.key];
      const months = { PageUp: -1, PageDown: 1 }[e.key];
      if (!by && !months) return;
      e.preventDefault();
      const from = e.target.dataset.k ?? when[target] ?? now;
      setDay(by ? addDays(from, by) : addMonths(from, months));
      typed.day = null;
      sync();
      grid.querySelector('[aria-selected="true"]')?.focus();
    });
    const drawGrid = () => {
      const picked = when[target];
      const others = new Set(Object.keys(DAY_WORDS).flatMap((field) => (field !== target && when[field] ? [when[field]] : [])));
      const cursor = [picked, now].find((d) => d?.slice(0, 7) === month) ?? `${month}-01`;
      const weeks = [];
      let day = weekStart(`${month}-01`);
      for (let week = 0; week < 6; week++) {
        const cells = [];
        for (let i = 0; i < 7; i++, day = addDays(day, 1)) {
          const iso = day;
          const look = [iso.slice(0, 7) !== month && "out", iso === now && "today", others.has(iso) && "other"].filter(Boolean).join(" ");
          const pick = () => {
            setDay(iso);
            typed.day = null;
            sync();
          };
          cells.push(
            h("button", {
              type: "button",
              role: "gridcell",
              class: look || null,
              "aria-selected": String(iso === picked),
              "aria-label": longDate(iso),
              tabindex: "-1",
              "data-cursor": iso === cursor,
              data: { k: iso },
              text: dayOf(iso).getDate(),
              onclick: pick,
            }),
          );
        }
        weeks.push(h("div", { role: "row" }, cells));
      }
      return weeks;
    };

    const timeSaid = h("div", { class: "said" });
    const saidTime = () => {
      if (wrong("time")) return [h("span", { class: "bad", text: "Not a time: type 9, 9:30, 9-10:15 or 9, 21" })];
      const times = when.times;
      if (!times.length) return ["No time of day"];
      const one = times[0];
      const overnight = one.end < one.start ? " the next day" : "";
      if (times.length === 1) return [one.end ? `From ${one.start} to ${one.end}${overnight} · ${lasting(one)}` : `At ${one.start}`];
      return [`${MANY[times.length] ?? `${times.length} times`} a day: ${and(times.map((t) => (t.end ? `${t.start}–${t.end}` : t.start)))}`];
    };

    const units = h("div", { class: "seg units", role: "radiogroup", "aria-label": "Repeat", data: { g: "units" } });
    const unitOf = () => (when.rule ? (when.rule.text ? undefined : when.rule.unit) : null);
    const setUnit = (unit) => {
      if (unit === unitOf()) return;
      typed.every = null;
      const every = unit !== "weekday" && when.rule?.every > 1 ? when.rule.every : 1;
      when = { ...when, rule: unit ? { unit, every, days: [], on: null } : null };
    };
    arrows(units, (by) => {
      const at = UNITS.findIndex(([unit]) => unit === unitOf());
      setUnit(UNITS[(Math.max(at, 0) + by + UNITS.length) % UNITS.length][0]);
    });
    const drawUnits = () => {
      const picked = unitOf();
      return UNITS.map(([unit, label], i) => {
        const button = radio(`u${i}`, unit === picked, label, () => setUnit(unit));
        if (picked === undefined && i === 0) button.tabIndex = 0;
        return button;
      });
    };

    const unitWord = h("span", { class: "muted" });
    const on = h("div", { class: "line" });
    const drawOn = () => {
      const rule = when.rule;
      if (rule?.unit === "week") {
        const own = weekdayOf(anchor());
        const shown = rule.days.length ? rule.days : [own];
        const toggle = (d) => {
          const next = shown.includes(d) ? shown.filter((x) => x !== d) : [...shown, d].sort((a, b) => a - b);
          if (!next.length) return;
          when = { ...when, rule: { ...rule, days: next.length === 1 && next[0] === own ? [] : next } };
          sync();
        };
        const days = h(
          "div",
          { class: "weekdays", role: "group", "aria-label": "On the days" },
          WEEKDAYS.map((name, d) =>
            h("button", {
              type: "button",
              "aria-pressed": String(shown.includes(d)),
              "aria-label": name,
              title: name,
              tabindex: d === shown[0] ? "0" : "-1",
              data: { k: `d${d}` },
              text: name.slice(0, 2),
              onclick: () => toggle(d),
            }),
          ),
        );
        days.addEventListener("keydown", (e) => {
          const by = { ArrowLeft: -1, ArrowRight: 1 }[e.key];
          if (!by) return;
          e.preventDefault();
          const all = [...days.children];
          all[(all.indexOf(e.target) + by + all.length) % all.length].focus();
        });
        return [h("span", { class: "muted", text: "on" }), days];
      }
      if (rule?.unit === "month") {
        const date = dayOf(anchor());
        const day = date.getDate();
        const own = { day };
        const nth = Math.ceil(day / 7);
        const weekday = weekdayOf(anchor());
        const last = day + 7 > new Date(date.getFullYear(), date.getMonth() + 1, 0).getDate();
        const options = [own, ...(nth < 5 ? [{ nth, weekday }] : []), ...(last ? [{ nth: -1, weekday }] : [])];
        const shown = rule.on ?? own;
        if (!options.some((o) => same(o, shown))) options.push(shown);
        const pick = (o) => (when = { ...when, rule: { ...rule, on: same(o, own) ? null : o } });
        const group = h(
          "div",
          { class: "seg months", role: "radiogroup", "aria-label": "On", data: { g: "months" } },
          options.map((o, i) => radio(`m${i}`, same(o, shown), `the ${monthDay(o)}`, () => pick(o))),
        );
        arrows(group, (by) => pick(options[(options.findIndex((o) => same(o, shown)) + by + options.length) % options.length]));
        return [h("span", { class: "muted", text: "on" }), group];
      }
      return [];
    };

    const raw = h("p", { class: "raw" });
    const done = h("input", { type: "checkbox", id: "when-done" });
    done.addEventListener("change", () => {
      when = { ...when, whenDone: done.checked };
      sync();
    });
    const untilSaid = h("div", { class: "said" });
    const saidUntil = () => {
      if (wrong("until")) return [h("span", { class: "bad", text: "Not a day: type +4w, 2027-03-31 or a weekday" })];
      if (!when.until) return ["No end"];
      return [`The last one by ${longDate(when.until)}`];
    };
    const part = (label, ...content) => h("div", {}, h("span", { class: "k", text: label }), ...content);
    const everyPart = part("Every", h("div", { class: "line" }, inputs.every, unitWord, on));
    const rawPart = part("", raw);
    const donePart = part("", h("label", { class: "check-line" }, done, "Count the next one from the day it's done, not from its date"));
    const untilPart = part("Until", h("div", { class: "line" }, inputs.until, untilSaid));

    const next = h("div", { class: "next" });
    const showNext = (days) => {
      const kept = days.filter((d) => !when.until || d.slice(0, 10) <= when.until);
      const shown = kept.map((d) => h("span", { class: "mono", text: `${shortDate(d.slice(0, 10), now)}${d.slice(10)}` }));
      if (when.until) shown.push(h("span", { class: "muted", text: kept.length < days.length ? "then no more" : `until ${shortDate(when.until, now)}` }));
      next.className = "next";
      next.replaceChildren(...(shown.length ? shown : [h("span", { class: "muted", text: "None: it ends first" })]));
    };
    const preview = () => {
      const rule = fieldsOf(when).find(([name]) => name === "recurrence")[1];
      const from = anchor();
      const key = rule && JSON.stringify([rule, when.times, from, when.until]);
      if (key === previewed) return;
      previewed = key;
      clearTimeout(previewing);
      if (!rule) return;
      previewing = setTimeout(async () => {
        const mine = ++asked;
        try {
          const days = await api.previewRepeat(rule, when.times, from, 4);
          if (mine === asked) showNext(days);
        } catch (error) {
          if (mine !== asked) return;
          next.className = "next warn";
          next.replaceChildren(icon("alert", "sm"), h("span", { text: `Can't show the next ones: ${api.problem(error)}` }));
        }
      }, 120);
    };

    const writes = h("div", { class: "writes", "aria-live": "polite" });
    const tokens = (list, look = "") =>
      h(
        "span",
        { class: "toks" },
        list.map((text) => h("span", { class: `tok mono ${look}`, text })),
      );
    /** The fields as the note will hold them, for whoever reads the file too: folded away until asked for. */
    const asWritten = h("details", { class: "as-written", ontoggle: () => (showWritten = asWritten.open) });
    const drawWrites = () => {
      const { set, out } = texts(edits(item, item ? was : NONE, when));
      if (!set.length && !out.length) {
        const nothing = item ? "No change yet: change a day, a time or the repeat" : "Nothing yet: pick a day, a time or a repeat";
        return [part("Saves", h("span", { class: "muted", text: nothing })), when.rule ? part("Next", next) : null].filter(Boolean);
      }
      asWritten.open = showWritten;
      asWritten.replaceChildren(
        h("summary", { text: "As written in the note" }),
        h(
          "div",
          { class: "toks-lines" },
          set.length ? part("Writes", tokens(set)) : null,
          out.length ? part("Takes out", tokens(out, "gone")) : null,
        ),
      );
      return [
        part("Saves", h("span", { class: "plain", text: summary(when) || "No date, time or repeat" })),
        when.rule ? part("Next", next) : null,
        part("", asWritten),
      ].filter(Boolean);
    };

    function sync() {
      refill(targets, drawTargets());
      for (const [k, input] of Object.entries(inputs)) {
        if (typed[k] == null) input.value = FIELD[k].show();
        input.setAttribute("aria-invalid", String(wrong(k)));
      }
      daySaid.replaceChildren(...saidDay());
      calTitle.textContent = monthOf(`${month}-01`);
      refill(grid, drawGrid());
      timeSaid.replaceChildren(...saidTime());
      refill(units, drawUnits());
      const rule = when.rule;
      everyPart.hidden = !rule || Boolean(rule.text) || rule.unit === "weekday";
      unitWord.textContent = rule?.unit ? `${rule.unit}${rule.every > 1 ? "s" : ""}` : "";
      refill(on, drawOn());
      rawPart.hidden = !rule?.text;
      raw.textContent = rule?.text ? `Repeats “${rule.text}”, as written. Pick how it repeats to change it.` : "";
      donePart.hidden = untilPart.hidden = !rule;
      done.checked = when.whenDone;
      untilSaid.replaceChildren(...saidUntil());
      refill(writes, drawWrites());
      preview();
    }

    const finish = (value) => {
      clearTimeout(previewing);
      asked += 1;
      close(root);
      resolve(value);
    };
    const save = () => {
      const bad = Object.keys(inputs).find((k) => wrong(k) && !inputs[k].closest("[hidden]"));
      if (!bad) return finish(when);
      inputs[bad].focus();
      inputs[bad].classList.remove("shake");
      void inputs[bad].offsetWidth;
      inputs[bad].classList.add("shake");
    };
    const root = h(
      "div",
      { class: "overlay" },
      h(
        "div",
        { class: "dialog when", role: "dialog", "aria-modal": "true", "aria-label": "Dates and repeat" },
        head("Dates and repeat", () => finish(null)),
        h("p", { class: "lead", text: words ? `“${words}”` : "The new task" }),
        targets,
        h("div", { class: "days" }, h("div", { class: "typed" }, inputs.day, daySaid, quick), cal),
        h(
          "div",
          { class: "parts" },
          part("Time", h("div", { class: "line" }, inputs.time, timeSaid)),
          part("Repeat", units),
          everyPart,
          rawPart,
          donePart,
          untilPart,
        ),
        writes,
        h(
          "div",
          { class: "foot" },
          h(
            "div",
            { class: "hints" },
            h("span", {}, kbd("Tab"), "next part"),
            h("span", {}, kbd("↑", "↓"), "day"),
            h("span", {}, kbd("Alt", "↓"), "calendar"),
            h("span", {}, kbd("Enter"), item ? "save" : "done"),
            h("span", {}, kbd("Esc"), "close"),
          ),
          h("button", { class: "btn primary", type: "button", onclick: save }, item ? "Save" : "Done", kbd("Enter")),
        ),
      ),
    );
    keys(root, {
      Escape: () => finish(null),
      Enter: (e) => {
        const button = e.target.closest?.("button");
        if (button && !e.ctrlKey && !e.metaKey && !button.matches('[role="radio"], [role="gridcell"]')) return false;
        if (button?.matches('[role="gridcell"]')) button.click();
        save();
      },
    });
    root.addEventListener("mousedown", (e) => {
      if (e.target === root) finish(null);
      else if (e.target.closest("button")) e.preventDefault();
    });
    open(root);
    sync();
    inputs.day.focus();
    inputs.day.select();
  });
}
