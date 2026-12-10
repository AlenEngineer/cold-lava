// The agenda: every open task, by the day it happens.

import * as api from "../api.js";
import { S, emptyWorkspace } from "../app.js";
import { emptyState, h, hints, viewHead } from "../dom.js";
import { BUCKETS, UNDATED, bucketOf, dateOf, longDate, priorityRank, taskRow, today } from "../items.js";

const byDay = (a, b) => dateOf(a).iso.localeCompare(dateOf(b).iso) || priorityRank(a) - priorityRank(b);
const byPriority = (a, b) => priorityRank(a) - priorityRank(b);
const ORDER = { overdue: byDay, today: byPriority, week: byDay, later: byDay, none: byPriority };

export async function load() {
  S.sections = new Map((await api.query({ kind: "heading" })).map((heading) => [heading.id, heading.text]));
}

export function draw(main) {
  const now = today();
  const head = viewHead(
    "Agenda",
    longDate(now),
    hints([["j", "k"], "move"], [["x"], "tick"], [["n"], "new"], [["Enter"], "open note"], [["?"], "all keys"]),
  );
  main.append(head);
  if (!S.summary.notes) return main.append(h("div", { class: "scroll" }, emptyWorkspace()));
  const groups = new Map([...BUCKETS, UNDATED].map((bucket) => [bucket, []]));
  for (const task of S.open) groups.get(bucketOf(task, now)).push(task);
  const size = (key) => [...groups].find(([bucket]) => bucket.key === key)[1].length;

  const body = h("div", { class: "agenda" });
  const jump = (key) => () => (body.querySelector(`#g-${key}`) ?? body).scrollIntoView({ block: "start", behavior: "smooth" });
  const pill = (n, label, key, cls = "") =>
    h("button", { class: `pill ${cls}`, type: "button", onclick: jump(key) }, h("b", { text: n }), label);
  head
    .querySelector(".grow")
    .append(
      h(
        "div",
        { class: "summary" },
        size("overdue") ? pill(size("overdue"), "overdue", "overdue", "overdue") : null,
        pill(size("today"), "today", "today"),
        pill(size("week"), "in the next 7 days", "week"),
        pill(S.open.length, "open in all", "top"),
      ),
    );

  if (!S.open.length) body.append(nothingOpen(now));
  for (const [bucket, tasks] of groups) {
    if (!tasks.length) continue;
    tasks.sort(ORDER[bucket.key]);
    body.append(
      h(
        "section",
        { class: `group ${bucket.key}`, id: `g-${bucket.key}`, "aria-label": bucket.name },
        h(
          "div",
          { class: "group-head" },
          h("h2", { text: bucket.name }),
          h("span", { class: "n", text: tasks.length }),
          h("span", { class: "range", text: bucket.range(now) }),
        ),
        h(
          "ul",
          { class: "rows" },
          tasks.map((task) => taskRow(task, { where: true, group: bucket.key })),
        ),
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
