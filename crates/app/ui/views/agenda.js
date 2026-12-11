// The agenda: every open task that has started, by the day it is planned for. Tasks that start
// after today wait out of sight until asked for.

import { S, emptyWorkspace, render } from "../app.js";
import { emptyState, h, hints, plural, viewHead } from "../dom.js";
import { GROUPS, longDate, readSections, showAll, someOf, taskRow } from "../items.js";

export const load = readSections;

export function draw(main) {
  const now = S.agenda.today;
  const head = viewHead(
    "Agenda",
    longDate(now),
    hints([["j", "k"], "move"], [["x"], "tick"], [["n"], "new"], [["Enter"], "open note"], [["?"], "all keys"]),
  );
  main.append(head);
  if (!S.summary.notes) return main.append(h("div", { class: "scroll" }, emptyWorkspace()));
  const n = S.agenda.tally;
  const waiting = new Set(S.agenda.waiting ?? []);
  const waits = (task) => waiting.has(task.id);
  const shownOf = (items) => (S.showUnstarted ? items : items.filter((task) => !waits(task)));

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
  else if (!n.open && !S.showUnstarted) body.append(nothingStarted(n.waiting, reveal));
  for (const { group, items } of S.agenda.groups) {
    const tasks = shownOf(items);
    if (!tasks.length) continue;
    const bucket = GROUPS.find((g) => g.key === group);
    const later = tasks.filter(waits).length;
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
