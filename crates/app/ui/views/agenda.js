// The agenda: every open task that has started, by the day it is planned for. Tasks that start
// after today wait out of sight until asked for.

import { S, emptyWorkspace, render } from "../app.js";
import { emptyState, h, hints, plural, viewHead } from "../dom.js";
import { BUCKETS, UNDATED, bucketOf, longDate, planned, priorityRank, readSections, showAll, someOf, startedIds, tally, taskRow, today } from "../items.js";

const byDay = (a, b) => planned(a).iso.localeCompare(planned(b).iso) || priorityRank(a) - priorityRank(b);
const byPriority = (a, b) => priorityRank(a) - priorityRank(b);
const ORDER = { overdue: byDay, today: byPriority, week: byDay, later: byDay, none: byPriority };
const last = (yes) => (yes ? 1 : 0);

export const load = readSections;

export function draw(main) {
  const now = today();
  const head = viewHead(
    "Agenda",
    longDate(now),
    hints([["j", "k"], "move"], [["x"], "tick"], [["n"], "new"], [["Enter"], "open note"], [["?"], "all keys"]),
  );
  main.append(head);
  if (!S.summary.notes) return main.append(h("div", { class: "scroll" }, emptyWorkspace()));
  const started = startedIds();
  const n = tally(S.open, started, now);
  const shown = S.showUnstarted ? S.open : S.started;
  const groups = new Map([...BUCKETS, UNDATED].map((bucket) => [bucket, []]));
  for (const task of shown) groups.get(bucketOf(task, now)).push(task);

  const body = h("div", { class: "agenda" });
  // The chips go to a group and mark it for a moment, so the jump is seen even when it barely scrolls.
  const jump = (key) => () => {
    const group = body.querySelector(`#g-${key}`);
    (group ?? body).scrollIntoView({ block: "start", behavior: "smooth" });
    group?.classList.remove("jumped");
    void group?.offsetWidth;
    group?.classList.add("jumped");
  };
  const pill = (count, label, key, cls = "") =>
    h("button", { class: `pill ${cls}`, type: "button", title: `Go to ${label}`, onclick: jump(key) }, h("b", { text: count }), label);
  const reveal = () => {
    S.showUnstarted = !S.showUnstarted;
    render();
  };
  head
    .querySelector(".grow")
    .append(
      h(
        "div",
        { class: "summary" },
        n.overdue ? pill(n.overdue, "overdue", "overdue", "overdue") : null,
        pill(n.today, "today", "today"),
        pill(n.week, "in the next 7 days", "week"),
        h("span", { class: "pill flat", title: "Every open task that has started: the groups below add up to it" }, h("b", { text: n.open }), "open"),
        n.waiting
          ? h(
              "button",
              {
                class: "pill quiet",
                type: "button",
                "aria-pressed": String(S.showUnstarted),
                title: S.showUnstarted ? "Hide the tasks that start after today" : "Show the tasks that start after today",
                onclick: reveal,
              },
              h("b", { text: n.waiting }),
              "more not started yet",
            )
          : null,
      ),
    );

  if (!S.open.length) body.append(nothingOpen(now));
  else if (!shown.length) body.append(nothingStarted(n.waiting, reveal));
  for (const [bucket, tasks] of groups) {
    if (!tasks.length) continue;
    const waits = (task) => !started.has(task.id);
    const later = tasks.filter(waits).length;
    tasks.sort((a, b) => last(waits(a)) - last(waits(b)) || last(a.blocked) - last(b.blocked) || ORDER[bucket.key](a, b));
    body.append(
      h(
        "section",
        { class: `group ${bucket.key}`, id: `g-${bucket.key}`, "aria-label": bucket.name },
        h(
          "div",
          { class: "group-head" },
          h("h2", { text: bucket.name }),
          h("span", { class: "n", text: n[bucket.key] }),
          later ? h("span", { class: "n", text: `+ ${later} not started` }) : null,
          h("span", { class: "range", text: bucket.range(now) }),
        ),
        h(
          "ul",
          { class: "rows" },
          someOf(`agenda ${bucket.key}`, tasks).map((task) => taskRow(task, { where: true, group: bucket.key, unstarted: waits(task) })),
        ),
        showAll(`agenda ${bucket.key}`, tasks, "task"),
      ),
    );
  }
  main.append(h("div", { class: "scroll" }, body));
}

function nothingOpen(now) {
  const filter = S.ws.settings.global_filter ? `${S.ws.settings.global_filter} ` : "";
  const line = `“- [ ] ${filter}Call the observatory 📅 ${now}”`;
  return S.summary.tasks
    ? emptyState(
        "check",
        "Nothing open",
        `Every task in this workspace is done or cancelled. New tasks show up here as soon as you write them: a line like ${line} in any note.`,
      )
    : emptyState(
        "check",
        "No tasks yet",
        `A task is a checkbox line in a note, like ${line}. Write one in Obsidian or any editor and it shows up here.`,
      );
}

const nothingStarted = (n, reveal) =>
  emptyState(
    "check",
    "Nothing has started yet",
    `${plural(n, "open task")} ${n === 1 ? "starts" : "start"} after today and ${n === 1 ? "shows" : "show"} up here on that day.`,
    h("button", { class: "btn", type: "button", onclick: reveal }, "Show them now"),
  );
