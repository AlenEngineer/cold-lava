// History: how the writing went over the last year, as a calendar of days coloured by how much
// was written on each, with its totals and streaks; then the notes that have gone quiet, oldest
// first, and the notes written in most.

import { BANDS, QUIET_DAYS, ago, bandOf, daysOf, lastTouch, levels, localDay, streaks, weight } from "../activity.js";
import * as api from "../api.js";
import { S, emptyWorkspace, go, openNote, refresh, select } from "../app.js";
import { h, hints, icon, kbd, plural, toast, viewHead } from "../dom.js";
import { addDays, dayOf, failed, longDate, shortDate, titleOf, today, weekStart } from "../items.js";

const WEEKS = 53;
const MO = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
const QUIET_SHOWN = 10;

export async function load() {
  S.history = await api.history();
}

export const keys = {
  ArrowLeft: () => pickDay(addDays(picked(), -7)),
  ArrowRight: () => pickDay(addDays(picked(), 7)),
  ArrowUp: () => pickDay(addDays(picked(), -1)),
  ArrowDown: () => pickDay(addDays(picked(), 1)),
  t: () => pickDay(today()),
  b: () => offersBackfill() && backfill(),
};

const picked = () => S.histDay ?? today();

/** The days the calendar shows: from the Monday 52 weeks before this week's to today. */
function shownDays(now) {
  const first = addDays(weekStart(now), -(WEEKS - 1) * 7);
  const days = [];
  for (let d = first; d <= now; d = addDays(d, 1)) days.push(d);
  return days;
}

let shown = null;

export function draw(main) {
  main.append(viewHead("History", "How your writing went this past year", hints([["←", "→", "↑", "↓"], "days"], [["j", "k"], "notes"], [["Enter"], "open"])));
  if (!S.summary.notes || !S.history) return main.append(h("div", { class: "scroll" }, emptyWorkspace()));
  const now = today();
  const { byDate, estimated } = daysOf(S.history);
  const days = shownDays(now);
  const level = levels(days.map((d) => weight(byDate.get(d))));
  shown = { byDate, estimated, days, now, first: days[0] };
  main.append(
    h(
      "div",
      { class: "scroll" },
      h(
        "div",
        { class: "history" },
        unread(S.history.problems ?? []),
        stats(byDate, days, now),
        calendar(byDate, days, level, estimated),
        h("div", { class: "hcols" }, quiet(), busiest()),
      ),
    ),
  );
  pickDay(picked());
}

/** What lode couldn't read of the logs or write to its own, above the counts it makes short. */
function unread(problems) {
  if (!problems.length) return null;
  const text = h("div", { class: "grow" }, h("b", { text: "Some of the history is missing" }), problems.map((why) => h("p", { text: why })));
  return h("div", { class: "early" }, icon("alert"), text);
}

const total = (byDate, days, what) => days.reduce((n, d) => n + (byDate.get(d)?.[what] ?? 0), 0);

function stats(byDate, days, now) {
  const written = days.filter((d) => weight(byDate.get(d)) > 0).length;
  const { current, longest } = streaks(byDate, now);
  const card = (title, big, small) => h("div", { class: "card stat" }, h("h3", { text: title }), h("div", { class: "big" }, big, small ? h("small", { text: small }) : null));
  return h(
    "div",
    { class: "stats" },
    card("Days written", written.toLocaleString(), `of ${days.length}`),
    card("Notes made", total(byDate, days, "created").toLocaleString()),
    card("Changes", total(byDate, days, "changed").toLocaleString(), "note-days"),
    card("Tasks done", total(byDate, days, "tasks_done").toLocaleString()),
    card("Streak", plural(current, "day"), `longest ${longest}`),
  );
}

function calendar(byDate, days, level, estimated) {
  const grid = h("div", { class: "year", role: "grid", "aria-label": "Writing by day, a column a week" });
  const place = (el, col, row) => {
    el.style.setProperty("grid-column", String(col));
    el.style.setProperty("grid-row", String(row));
    return el;
  };
  ["Mon", "", "Wed", "", "Fri", "", ""].forEach((name, i) => name && grid.append(place(h("span", { class: "wd", text: name }), 1, i + 2)));
  let month = null;
  days.forEach((date, i) => {
    const col = Math.floor(i / 7) + 2;
    const m = dayOf(date).getMonth();
    if (i % 7 === 0 && m !== month && i / 7 < WEEKS - 2) grid.append(place(h("span", { class: "mo", text: MO[m] }), col, 1));
    if (i % 7 === 0) month = m;
    const w = weight(byDate.get(date));
    grid.append(place(h("div", { class: `cell lv${level(w)}`, data: { date }, "aria-hidden": "true" }), col, (i % 7) + 2));
  });
  grid.addEventListener("mouseover", (e) => e.target.dataset?.date && pickDay(e.target.dataset.date));
  const scale = h("div", { class: "scale", "aria-hidden": "true" }, "Less", [0, 1, 2, 3, 4].map((n) => h("i", { class: `cell lv${n}` })), "More");
  return h(
    "section",
    { class: "card calcard", "aria-label": "Calendar" },
    estimated || offersBackfill() ? early(estimated) : null,
    grid,
    h("div", { class: "calfoot" }, h("div", { class: "detail", id: "day-detail", role: "status" }), scale),
  );
}

/** Whether to offer reading the git history: the folder is a git repository and the history doesn't fill the calendar. */
function offersBackfill() {
  if (!S.history.git || S.backfilled) return false;
  const first = S.history.days[0]?.date;
  return !first || first > (shown?.first ?? addDays(today(), -365));
}

function early(estimated) {
  const first = S.history.days[0]?.date;
  const text = estimated
    ? "lode keeps a log of your writing from now on. Until it has one, this calendar is drawn from your files: the day each note was made and the day it last changed."
    : `Your history starts on ${longDate(first)}.`;
  const offer = offersBackfill()
    ? h(
        "button",
        { class: "btn", type: "button", id: "backfill", onclick: backfill },
        icon("back", "sm"),
        "Read the git history",
        kbd("b"),
      )
    : null;
  const more = offer ? " This folder is a git repository: its commits can fill in the days before." : "";
  return h("div", { class: "early" }, icon("clock"), h("div", { class: "grow" }, h("b", { text: estimated ? "No history yet" : "A short history" }), h("p", { text: text + more })), offer);
}

let backfilling = false;

async function backfill() {
  if (backfilling) return;
  backfilling = true;
  const button = document.getElementById("backfill");
  if (button) {
    button.disabled = true;
    button.lastChild.replaceWith("Reading…");
  }
  try {
    await api.historyBackfill();
    S.backfilled = true;
    toast({ glyph: "check", title: "Read the git history", detail: "The calendar now goes back as far as the commits do.", timeout: 4000 });
    await refresh();
  } catch (error) {
    failed(error);
    if (button) button.disabled = false;
  } finally {
    backfilling = false;
  }
}

/** Shows what happened on `date`, and marks its cell. */
function pickDay(date) {
  if (!shown) return;
  const day = date < shown.first ? shown.first : date > shown.now ? shown.now : date;
  S.histDay = day === shown.now ? null : day;
  for (const cell of document.querySelectorAll("#main .year .picked")) cell.classList.remove("picked");
  document.querySelector(`#main .year .cell[data-date="${day}"]`)?.classList.add("picked");
  const detail = document.getElementById("day-detail");
  if (detail) detail.replaceChildren(...said(day));
}

function said(date) {
  const d = shown.byDate.get(date);
  const parts = d
    ? [
        d.changed && plural(d.changed, "note") + " changed",
        d.created && plural(d.created, "note") + " made",
        d.tasks_done && plural(d.tasks_done, "task") + " done",
        d.tasks_added && plural(d.tasks_added, "task") + " added",
        d.opened && plural(d.opened, "note") + " opened",
      ].filter(Boolean)
    : [];
  const made = S.history.notes.filter((n) => localDay(n.first) === date).map((n) => titleOf(n.path));
  const when = h("b", { text: date === shown.now ? `Today, ${shortDate(date)}` : longDate(date) });
  const what = parts.length ? parts.join(", ") : "Nothing written";
  const named = made.length ? h("span", { class: "made", text: `New: ${made.slice(0, 3).join(", ")}${made.length > 3 ? ` and ${made.length - 3} more` : ""}` }) : null;
  return [when, h("span", { text: what }), named].filter(Boolean);
}

const swatch = (days) => h("i", { class: `band b${bandOf(days)}`, title: BANDS[bandOf(days)].name });

function noteRow(note, right) {
  const folder = note.path.includes("/") ? note.path.slice(0, note.path.lastIndexOf("/")) : "";
  const li = h(
    "li",
    { class: "qrow", data: { key: note.path, path: note.path }, title: `${note.path}. Open the note (Enter)` },
    swatch(lastTouch(note).days),
    h("span", { class: "title", text: titleOf(note.path) }),
    h("span", { class: "folder", text: folder }),
    h("span", { class: "ago", text: right }),
  );
  li.addEventListener("click", () => {
    select(li);
    openNote(note.path);
  });
  return li;
}

function quiet() {
  const gone = S.history.notes
    .map((note) => ({ note, touch: lastTouch(note) }))
    .filter(({ touch }) => touch.days >= QUIET_DAYS)
    .sort((a, b) => a.touch.at.localeCompare(b.touch.at));
  const rows = (S.quietAll ? gone : gone.slice(0, QUIET_SHOWN)).map(({ note, touch }) => noteRow(note, `${touch.how} ${ago(touch.days)}`));
  const more =
    gone.length > QUIET_SHOWN
      ? h("button", { class: "btn ghost more", type: "button", onclick: () => ((S.quietAll = !S.quietAll), refresh()) }, S.quietAll ? "Show fewer" : `Show all ${gone.length}`)
      : null;
  const body = gone.length
    ? [h("ul", { class: "qrows", "aria-label": "Gone quiet" }, rows), more]
    : h("p", { class: "muted", text: `Nothing has gone quiet: every note was changed or opened in the last three months.` });
  return h(
    "section",
    { class: "card" },
    h(
      "div",
      { class: "chead" },
      h("h3", {}, "Gone quiet", h("span", { class: "n", text: gone.length })),
      h("button", { class: "btn ghost", type: "button", onclick: () => go("map"), title: "See every note by how recently it was touched" }, "Map", kbd("g"), kbd("m")),
    ),
    h("p", { class: "hint", text: "Not changed or opened in lode for three months, the longest first." }),
    body,
  );
}

function busiest() {
  const top = [...S.history.notes].filter((n) => n.days_changed > 1).sort((a, b) => b.days_changed - a.days_changed || a.path.localeCompare(b.path)).slice(0, 8);
  const body = top.length
    ? h("ul", { class: "qrows", "aria-label": "Written in most" }, top.map((note) => noteRow(note, `${plural(note.days_changed, "day")}`)))
    : h("p", { class: "muted", text: "No note has been changed on more than one day yet." });
  return h("section", { class: "card" }, h("div", { class: "chead" }, h("h3", {}, "Written in most")), h("p", { class: "hint", text: "The days each note was changed on." }), body);
}
