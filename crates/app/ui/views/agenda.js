// The agenda: every open task, by when it is due.

import * as api from "../api.js";
import { fill, h } from "../dom.js";
import { addDays, byText, count, isoDate, priorityRank, relative, shortDate, today } from "../format.js";
import { itemMeta, itemText, taskBox } from "../items.js";
import { stale, ws } from "../workspace.js";

// A dated task goes in the first group that holds its due date, so the order matters.
const DATED = [
  { key: "overdue", name: "Overdue", holds: (due, day) => due < day.today },
  { key: "today", name: "Today", holds: (due, day) => due === day.today },
  { key: "soon", name: "Next 7 days", holds: (due, day) => due <= day.week },
  { key: "later", name: "Later", holds: () => true },
];
const UNDATED = { key: "undated", name: "No date" };

const dueOf = (task) => isoDate(task.fields?.due);

function groupOf(task, day) {
  const due = dueOf(task);
  return due ? DATED.find((group) => group.holds(due, day)) : UNDATED;
}

const byDue = (a, b) =>
  byText(dueOf(a) ?? "~", dueOf(b) ?? "~") ||
  priorityRank(a) - priorityRank(b) ||
  byText(a.path, b.path) ||
  a.line - b.line;

const calm = matchMedia("(prefers-reduced-motion: reduce)");

export function agenda(main) {
  const lede = h("p", { class: "lede" });
  const body = h("div");
  main.append(h("div", { class: "page" }, h("header", { class: "view-head" }, h("h1", {}, "Agenda"), lede), body));

  async function refresh() {
    const tasks = await api.query({ kind: "task", done: false });
    const day = { today: today() };
    day.week = addDays(day.today, 7);
    const groups = [...DATED, UNDATED]
      .map((group) => ({ ...group, tasks: tasks.filter((task) => groupOf(task, day) === group).sort(byDue) }))
      .filter((group) => group.tasks.length > 0);
    lede.textContent = summary(tasks.length, groups);
    fill(body, tasks.length ? groups.map((group) => section(group, day)) : nothingOpen());
  }
  return { refresh };
}

function summary(open, groups) {
  if (!open) return "Nothing is open.";
  const many = (key) => groups.find((group) => group.key === key)?.tasks.length ?? 0;
  const parts = [count(open, "open task")];
  if (many("overdue")) parts.push(`${many("overdue")} overdue`);
  if (many("today")) parts.push(`${many("today")} due today`);
  return `${parts.join(", ")}.`;
}

function section(group, day) {
  return h(
    "section",
    { class: `group ${group.key}` },
    h("h2", {}, group.name, h("span", { class: "n" }, group.tasks.length)),
    h("ol", { class: "tasks" }, group.tasks.map((task) => row(task, day))),
  );
}

function row(task, day) {
  const due = dueOf(task);
  const when = due && [
    h("span", { class: "date" }, shortDate(due, day.today)),
    h("span", { class: "rel" }, relative(due, day.today)),
  ];
  const li = h(
    "li",
    { class: "task", "data-path": task.path },
    h("div", { class: "when" }, when),
    taskBox(task, (after) => (after.done ? crossOut(li) : stale())),
    h("div", {}, h("p", { class: "text" }, itemText(task)), itemMeta(task, { due: !due })),
  );
  return li;
}

/** Strikes the task through, lets it go, then reads the agenda again. */
function crossOut(li) {
  li.classList.add("crossed");
  setTimeout(() => li.classList.add("leaving"), calm.matches ? 0 : 700);
  setTimeout(stale, calm.matches ? 0 : 950);
}

function nothingOpen() {
  const filter = ws.settings.global_filter ? `${ws.settings.global_filter} ` : "";
  return h(
    "div",
    { class: "empty" },
    h("h2", {}, "Nothing to do"),
    h(
      "p",
      {},
      "A task is a checkbox line in a note, like ",
      h("code", {}, `- [ ] ${filter}Call the plumber 📅 ${today()}`),
      ". Write one in Obsidian or your editor and it shows up here.",
    ),
  );
}
