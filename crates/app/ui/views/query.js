// The query: filters over every item, counts by a grouping, and the items themselves.

import * as api from "../api.js";
import { fill, h } from "../dom.js";
import { PRIORITIES, count, dateWords, isoDate, monthEnd, monthName } from "../format.js";
import { failed, itemText, noteLink, taskBox } from "../items.js";
import { stale, titleOf, ws } from "../workspace.js";

const KINDS = { task: ["task", "tasks"], heading: ["heading", "headings"], listitem: ["list item", "list items"] };
const capital = (words) => words.charAt(0).toUpperCase() + words.slice(1);

// Each filter: its name in the address, its control, and what it sets in the engine's Query.
const FILTERS = [
  {
    name: "kind",
    label: "Kind",
    options: [["", "Any kind"], ...Object.entries(KINDS).map(([kind, [, many]]) => [kind, capital(many)])],
    apply: (q, v) => (q.kind = v),
  },
  {
    name: "done",
    label: "Status",
    options: [["", "Open or done"], ["false", "Open"], ["true", "Done"]],
    apply: (q, v) => (q.done = v === "true"),
  },
  {
    name: "priority",
    label: "Priority",
    options: [["", "Any priority"], ...Object.entries(PRIORITIES).map(([name, p]) => [name, p.label])],
    apply: (q, v) => (q.fields = { priority: v }),
  },
  { name: "tag", label: "Tag", list: "query-tags", apply: (q, v) => (q.tag = v.replace(/^#/, "")) },
  {
    name: "in",
    label: "In folder or note",
    list: "query-places",
    wide: true,
    apply: (q, v) => (q.path = v.replace(/^\/+|\/+$/g, "")),
  },
  { name: "text", label: "Words", wide: true, search: true, apply: (q, v) => (q.text = v) },
  { name: "from", label: "Due from", type: "date", apply: (q, v) => (q.due_after = v) },
  { name: "to", label: "Due until", type: "date", apply: (q, v) => (q.due_before = v) },
];

function toQuery(params) {
  const q = {};
  for (const filter of FILTERS) {
    const value = params.get(filter.name)?.trim();
    if (value) filter.apply(q, value);
  }
  return q;
}

const NONE = "";

// Each grouping: an item's keys (an item may count in several groups), a key's name, the filters
// that narrow the query to that group (none when the query can't say it), and the order of groups
// when they have one of their own.
const GROUPINGS = {
  note: { label: "Note", keys: (item) => [item.path], name: titleOf, narrow: (key) => ({ in: key }) },
  folder: {
    label: "Folder",
    keys: (item, params) => [subfolder(item.path, params.get("in")?.trim())],
    name: (key, params) => key || (params.get("in") ? `Directly in ${params.get("in")}` : "Top level"),
    narrow: (key) => key && { in: key },
  },
  tag: { label: "Tag", keys: tagKeys, name: (key) => (key ? `#${key}` : "No tag"), narrow: (key) => key && { tag: key } },
  done: {
    label: "Open or done",
    keys: (item) => [item.done == null ? NONE : String(item.done)],
    name: (key) => ({ false: "Open", true: "Done" })[key] ?? "Not a task",
    narrow: (key) => key && { done: key },
    order: ["false", "true", NONE],
  },
  kind: { label: "Kind", keys: (item) => [item.kind], name: (key) => capital(KINDS[key]?.[1] ?? key), narrow: (key) => ({ kind: key }) },
  priority: {
    label: "Priority",
    keys: (item) => [item.fields?.priority ?? NONE],
    name: (key) => PRIORITIES[key]?.label ?? (key || "No priority"),
    narrow: (key) => key && { priority: key },
    order: [...Object.keys(PRIORITIES), NONE],
  },
  month: {
    label: "Due month",
    keys: (item) => [isoDate(item.fields?.due)?.slice(0, 7) ?? NONE],
    name: (key) => (key ? monthName(key) : "No due date"),
    narrow: (key) => key && { from: `${key}-01`, to: monthEnd(key) },
    byKey: true,
  },
};

/** The folder right under `under` (the whole workspace without it) that holds `path`. */
function subfolder(path, under) {
  const base = under ? `${under}/` : "";
  if (!path.startsWith(base)) return NONE;
  const rest = path.slice(base.length);
  const cut = rest.indexOf("/");
  return cut < 0 ? NONE : base + rest.slice(0, cut);
}

/** The item's tags and its note's, as the tag filter matches them: `a/b` counts for `a` too. */
function tagKeys(item) {
  const keys = new Set();
  for (const tag of [...(item.tags ?? []), ...(ws.notes.get(item.path)?.tags ?? [])]) {
    const parts = tag.split("/");
    parts.forEach((_, i) => keys.add(parts.slice(0, i + 1).join("/")));
  }
  return keys.size ? [...keys] : [NONE];
}

function groupOrder(grouping, params) {
  if (grouping.order) return ([a], [b]) => grouping.order.indexOf(a) - grouping.order.indexOf(b);
  if (grouping.byKey) return ([a], [b]) => (a === NONE) - (b === NONE) || (a < b ? -1 : a > b ? 1 : 0);
  return ([a, n], [b, m]) => m - n || grouping.name(a, params).localeCompare(grouping.name(b, params));
}

const SOME_GROUPS = 12;
const SOME_ROWS = 200;

export function query(main, route) {
  const params = route.params;
  if (![...params.keys()].length) params.set("kind", "task");
  const controls = new Map(FILTERS.map((filter) => [filter.name, control(filter)]));
  const by = h(
    "select",
    { "aria-label": "Count by" },
    Object.entries(GROUPINGS).map(([key, grouping]) => h("option", { value: key }, grouping.label)),
  );
  const lists = h("div");
  const statsBox = h("div");
  const barsBox = h("div", { class: "counts" });
  const itemsBox = h("div");
  main.append(
    h(
      "div",
      { class: "page wide" },
      h("header", { class: "view-head" }, h("h1", {}, "Query"), h("p", { class: "lede" }, "Count and find the items in your notes.")),
      h("div", { class: "filters" }, [...controls.values()].map((c) => c.label)),
      lists,
      statsBox,
      h("h2", { class: "counted" }, "Counted by", by),
      barsBox,
      itemsBox,
    ),
  );

  let items = [];
  let asked = 0;
  let allGroups = false;
  let allRows = false;

  function showParams() {
    for (const [name, { input }] of controls) setValue(input, params.get(name) ?? "");
    setValue(by, GROUPINGS[params.get("by")] ? params.get("by") : "note");
  }

  function readControls() {
    for (const [name, { input }] of controls) {
      if (input.value.trim()) params.set(name, input.value.trim());
      else params.delete(name);
    }
    params.set("by", by.value);
  }

  const address = () => `#/query?${params}`;

  async function refresh() {
    const mine = ++asked;
    const found = await api.query(toQuery(params));
    if (mine !== asked) return;
    items = found;
    fill(lists, datalists());
    draw();
  }

  function changed() {
    readControls();
    history.replaceState(null, "", address());
    allGroups = allRows = false;
    refresh().catch(failed);
  }

  /** Narrows the query to one group, as a step Back undoes. */
  function narrow(filters) {
    for (const [name, value] of Object.entries(filters)) params.set(name, value);
    showParams();
    history.pushState(null, "", address());
    allGroups = allRows = false;
    refresh().catch(failed);
  }

  function draw() {
    const grouping = GROUPINGS[by.value];
    fill(statsBox, stats(items, params.get("kind")));
    fill(barsBox, bars(grouping));
    fill(itemsBox, table());
  }

  function bars(grouping) {
    const counts = new Map();
    for (const item of items) {
      for (const key of grouping.keys(item, params)) counts.set(key, (counts.get(key) ?? 0) + 1);
    }
    const groups = [...counts].sort(groupOrder(grouping, params));
    if (!groups.length) return [];
    const most = Math.max(...groups.map(([, n]) => n));
    const shown = allGroups ? groups : groups.slice(0, SOME_GROUPS);
    const showAll = () => {
      allGroups = true;
      draw();
    };
    return [
      h("ol", { class: "bars" }, shown.map(([key, n]) => bar(grouping, key, n, most))),
      groups.length > shown.length
        ? h("button", { class: "more", type: "button", onclick: showAll }, `Show all ${groups.length} groups`)
        : null,
    ];
  }

  function bar(grouping, key, n, most) {
    const filters = grouping.narrow(key);
    const filled = h("span", { class: "bar-fill" });
    filled.style.setProperty("--share", n / most);
    const share = Math.round((100 * n) / items.length);
    const row = h(
      filters ? "button" : "div",
      {
        class: "bar-row",
        type: filters ? "button" : null,
        title: `${count(n, "item")}, ${share}% of ${items.length.toLocaleString()}`,
        onclick: filters ? () => narrow(filters) : null,
      },
      h("span", { class: "bar-name" }, grouping.name(key, params)),
      h("span", { class: "bar-track" }, filled, h("span", { class: "bar-n" }, n.toLocaleString())),
    );
    return h("li", {}, row);
  }

  function table() {
    if (!items.length) {
      return [h("div", { class: "empty" }, h("h2", {}, "No items match"), h("p", {}, "Loosen a filter to see more."))];
    }
    const shown = allRows ? items : items.slice(0, SOME_ROWS);
    const showAll = () => {
      allRows = true;
      draw();
    };
    const head = ["Item", "Note", "Due", "Priority"].map((name) => h("th", {}, name));
    return [
      h(
        "table",
        { class: "items" },
        h("thead", {}, h("tr", {}, h("th", { class: "c-box" }), head)),
        h("tbody", {}, shown.map(itemRow)),
      ),
      items.length > shown.length
        ? h("button", { class: "more", type: "button", onclick: showAll }, `Show all ${count(items.length, "item")}`)
        : null,
    ];
  }

  let wait = 0;
  for (const { input } of controls.values()) {
    const typed = input.tagName === "INPUT" && input.type !== "date";
    input.addEventListener(typed ? "input" : "change", () => {
      clearTimeout(wait);
      wait = setTimeout(changed, typed ? 160 : 0);
    });
  }
  by.addEventListener("change", changed);
  showParams();
  history.replaceState(null, "", address());
  return { refresh };
}

function control(filter) {
  const input = filter.options
    ? h("select", {}, filter.options.map(([value, text]) => h("option", { value }, text)))
    : h("input", {
        type: filter.type ?? "text",
        list: filter.list,
        spellcheck: "false",
        placeholder: filter.type === "date" ? "YYYY-MM-DD" : null,
        "data-search": filter.search,
      });
  return { input, label: h("label", { class: filter.wide ? "field wide" : "field" }, filter.label, input) };
}

/** Sets a control's value; a select gets the value as an option when it hasn't one for it. */
function setValue(input, value) {
  if (input.tagName === "SELECT" && ![...input.options].some((o) => o.value === value)) {
    input.append(h("option", { value }, value));
  }
  input.value = value;
}

/** The workspace's tags and folders, offered as the tag and place filters are typed. */
function datalists() {
  const tags = new Set();
  const places = new Set();
  for (const row of ws.notes.values()) {
    row.tags.forEach((tag) => tags.add(tag));
    const parts = (row.folder ?? "").split("/").filter(Boolean);
    parts.forEach((_, i) => places.add(parts.slice(0, i + 1).join("/")));
  }
  const list = (id, values) => h("datalist", { id }, [...values].sort().map((value) => h("option", { value })));
  return [list("query-tags", tags), list("query-places", places)];
}

function stats(items, kind) {
  const tasks = items.filter((item) => item.kind === "task");
  const done = tasks.filter((item) => item.done).length;
  const [one, many] = KINDS[kind] ?? ["item", "items"];
  const onlyTasks = kind === "task";
  const share = tasks.length ? done / tasks.length : 0;
  const meter = h("div", { class: "meter", role: "img", "aria-label": `${Math.round(share * 100)}% done` }, h("i"));
  meter.style.setProperty("--share", share);
  return h(
    "div",
    { class: "stats" },
    stat(items.length, items.length === 1 ? one : many),
    tasks.length > 0
      ? [
          stat(tasks.length - done, onlyTasks ? "open" : "open tasks"),
          stat(done, onlyTasks ? "done" : "done tasks"),
          h("div", { class: "stat" }, h("b", {}, `${Math.round(share * 100)}%`), meter, h("span", {}, "done")),
        ]
      : null,
  );
}

const stat = (n, label) => h("div", { class: "stat" }, h("b", {}, n.toLocaleString()), h("span", {}, label));

function itemRow(item) {
  const fields = item.fields ?? {};
  const tr = h("tr", { class: item.done ? "done" : null, "data-path": item.path });
  const ticked = (after) => {
    tr.classList.toggle("done", Boolean(after.done));
    setTimeout(stale, 450);
  };
  const mark = item.kind === "task" ? taskBox(item, ticked) : kindMark(item);
  tr.append(
    h("td", { class: "c-box" }, mark),
    h("td", {}, itemText(item)),
    h("td", {}, noteLink(item.path)),
    h("td", { class: "num" }, fields.due ? dateWords(fields.due) : ""),
    h("td", {}, PRIORITIES[fields.priority]?.label ?? fields.priority ?? ""),
  );
  return tr;
}

const kindMark = (item) =>
  h("span", { class: "kind-mark", title: capital(KINDS[item.kind]?.[0] ?? item.kind) }, item.kind === "heading" ? `H${item.level}` : "•");
