// Query: items found by the conditions of the engine's `Query`, counted, and listed.

import { menu, rewriting } from "../actions.js";
import * as api from "../api.js";
import { CANCELLED, FIRST_QUERY, S, emptyWorkspace, openNote, refresh, render, select } from "../app.js";
import { emptyState, h, hints, icon, mono, plural, toast, viewHead } from "../dom.js";
import {
  BUCKETS,
  UNDATED,
  addDays,
  checkbox,
  dateCell,
  dateOf,
  itemText,
  priorityIcon,
  priorityRank,
  statusOf,
  tally,
  titleOf,
  today,
  weekStart,
} from "../items.js";

const isMap = (v) => v?.constructor === Object;

/** The engine's `Query` from the builder's values, blank ones left out, inside `dates` too. */
const wire = (q) =>
  Object.fromEntries(
    Object.entries(q)
      .map(([k, v]) => [k, typeof v === "string" ? v.trim() : isMap(v) ? wire(v) : v])
      .filter(([, v]) => v !== undefined && v !== "" && !(isMap(v) && !Object.keys(v).length)),
  );

export async function load() {
  S.found = await api.query(wire(S.q));
}

function replace(q) {
  S.q = { ...q };
  S.allRows = false;
  S.sel.query = undefined;
  refresh();
}

/** Sets conditions; `undefined` or "" takes one off. */
const set = (conditions) => replace({ ...S.q, ...conditions });

const KINDS = {
  task: { one: "task", label: "Tasks", look: "s-done" },
  heading: { one: "heading", label: "Headings", look: "s-open" },
  listitem: { one: "list item", label: "List items", look: "s-prog" },
};

/** The split bar's look for each kind of status, in the order the bar shows them. */
const LOOK = { todo: "s-open", "in-progress": "s-prog", done: "s-done", cancelled: "s-canc", "non-task": "s-canc" };

const SORTS = {
  text: { word: "text", cmp: (a, b) => a.text.localeCompare(b.text, undefined, { sensitivity: "base" }) },
  note: { word: "note", cmp: (a, b) => a.path.localeCompare(b.path) || a.line - b.line },
  due: {
    word: "date",
    cmp: (a, b) => (dateOf(a)?.iso ?? "9999").localeCompare(dateOf(b)?.iso ?? "9999") || priorityRank(a) - priorityRank(b),
  },
  prio: { word: "priority", cmp: (a, b) => priorityRank(a) - priorityRank(b) },
};

/** The Status buttons and the conditions each sets: a done task and a cancelled one are both no longer open. */
const STATUSES = [
  ["Any", {}],
  ["Open", { done: false }],
  ["Done", { state: "done" }],
  ["Cancelled", { state: "cancelled" }],
];

const SOME_ROWS = 200;
const NO_TAG = "(no tag)";
let typing = 0;

export function draw(main) {
  main.append(
    viewHead(
      "Query",
      "Find items across the workspace and count them. Every condition must hold.",
      hints([["/"], "text"], [["j", "k"], "move"], [["x"], "tick"], [["n"], "new"], [["Enter"], "open note"]),
    ),
  );
  if (!S.summary.notes) return main.append(h("div", { class: "scroll" }, emptyWorkspace()));
  main.append(
    h(
      "div",
      { class: "scroll" },
      h("div", { class: "query" }, presets(), builder(), S.found.length ? [metrics(S.found), table(S.found)] : noneFound()),
    ),
  );
}

function presets() {
  const now = today();
  const tagged = new Map();
  for (const task of S.open) for (const tag of task.tags ?? []) tagged.set(tag, (tagged.get(tag) ?? 0) + 1);
  const [tag] = [...tagged].sort(([a, n], [b, m]) => m - n || a.localeCompare(b))[0] ?? [];
  const all = [
    ["Open tasks", FIRST_QUERY],
    ["Overdue", { ...FIRST_QUERY, started: now, dates: { day: { before: addDays(now, -1) } } }],
    ["Due this week", { kind: "task", done: false, dates: { due: { after: now, before: addDays(now, 7) } } }],
    ["Done this week", { kind: "task", state: "done", dates: { done: { after: weekStart(now), before: now } } }],
    ["Cancelled", CANCELLED],
    tag && [`#${tag}`, { kind: "task", tag }],
  ];
  return h(
    "div",
    { class: "presets" },
    "Start from:",
    all.filter(Boolean).map(([label, q]) => h("button", { type: "button", text: label, onclick: () => replace({ ...q }) })),
  );
}

function builder() {
  const seg = (field, options) =>
    h(
      "div",
      { class: "seg", role: "group" },
      options.map(([value, label]) =>
        h("button", { type: "button", "aria-pressed": String(S.q[field] === value), text: label, onclick: () => set({ [field]: value }) }),
      ),
    );
  const choose = (field, label, all, options) => {
    if (S.q[field] && !options.some(([value]) => value === S.q[field])) options.push([S.q[field], S.q[field]]);
    const select = h(
      "select",
      { id: `q-${field}`, "aria-label": label },
      [["", all], ...options].map(([value, text]) => h("option", { value, text })),
    );
    select.value = S.q[field] ?? "";
    select.addEventListener("change", () => set({ [field]: select.value }));
    return h("label", { class: "cell" }, label, select);
  };
  const text = h("input", {
    id: "q-text",
    type: "search",
    placeholder: "Words in the item, accents ignored",
    value: S.q.text ?? "",
    spellcheck: "false",
  });
  text.addEventListener("input", () => {
    S.q.text = text.value;
    clearTimeout(typing);
    typing = setTimeout(() => set({}), 160);
  });
  const day = (field, end, label) => {
    const input = h("input", {
      id: `q-${field}-${end}`,
      class: "mono",
      type: "text",
      value: S.q.dates?.[field]?.[end] ?? "",
      "aria-label": label,
      title: label,
      placeholder: "YYYY-MM-DD",
      maxlength: "10",
      spellcheck: "false",
    });
    input.addEventListener("change", () => {
      const v = input.value.trim();
      const ok = !v || /^\d{4}-\d{2}-\d{2}$/.test(v);
      input.setAttribute("aria-invalid", String(!ok));
      if (ok) set({ dates: { ...S.q.dates, [field]: { ...S.q.dates?.[field], [end]: v } } });
    });
    return input;
  };
  const q = wire(S.q);
  const json = JSON.stringify(q);
  const copied = () => toast({ glyph: "copy", title: "Copied the query as JSON", detail: mono(json), timeout: 3000 });
  const notCopied = () => toast({ kind: "warn", glyph: "alert", title: "Couldn't copy the query", detail: mono(json) });
  const copy = () =>
    Promise.resolve()
      .then(() => navigator.clipboard.writeText(json))
      .then(copied, notCopied);
  const shown = Object.entries(q).flatMap(([k, v], i) => [i ? ", " : "", h("span", { class: "k", text: `${k}: ` }), JSON.stringify(v)]);
  return h(
    "div",
    { class: "builder" },
    h("div", { class: "cell" }, "Kind", seg("kind", [[undefined, "Any"], ...Object.entries(KINDS).map(([kind, k]) => [kind, k.label])])),
    h(
      "div",
      { class: "cell" },
      "Status",
      h(
        "div",
        { class: "seg", role: "group" },
        STATUSES.map(([label, status]) =>
          h("button", {
            type: "button",
            "aria-pressed": String(S.q.done === status.done && S.q.state === status.state),
            text: label,
            onclick: () => set({ done: undefined, state: undefined, ...status }),
          }),
        ),
      ),
    ),
    choose(
      "tag",
      "Tag",
      "Any tag",
      S.summary.tags.map(({ tag, notes }) => [tag, `#${tag} · ${plural(notes, "note")}`]),
    ),
    choose(
      "path",
      "Folder",
      "Whole workspace",
      S.summary.folders.map((folder) => [folder, folder]),
    ),
    h("label", { class: "cell wide" }, "Text", text),
    h(
      "div",
      { class: "cell" },
      "Due between",
      h("span", { class: "pair" }, day("due", "after", "Due on or after"), day("due", "before", "Due on or before")),
    ),
    h(
      "div",
      { class: "cell" },
      "Done between",
      h("span", { class: "pair" }, day("done", "after", "Done on or after"), day("done", "before", "Done on or before")),
    ),
    h(
      "div",
      { class: "qfoot" },
      h("span", { class: "qjson mono", title: json }, shown.length ? shown : "{} every item"),
      h(
        "button",
        { class: "btn ghost", type: "button", title: "Copy this query as JSON, for the CLI or a script", onclick: copy },
        icon("copy", "sm"),
        "Copy JSON",
      ),
      h("button", { class: "btn ghost", type: "button", onclick: () => replace(FIRST_QUERY) }, "Reset"),
    ),
  );
}

/** How many items have each key (an item may have several), most first. */
function counts(found, keysOf) {
  const n = new Map();
  for (const item of found) for (const key of keysOf(item)) n.set(key, (n.get(key) ?? 0) + 1);
  return [...n].sort(([a, i], [b, j]) => j - i || a.localeCompare(b));
}

/** Tasks by status name, in the order of the kinds in `LOOK`; other items by kind. */
function parts(found) {
  if (!found.every((item) => item.kind === "task")) {
    return Object.entries(KINDS).map(([kind, k]) => ({
      label: k.label,
      look: k.look,
      n: found.filter((item) => item.kind === kind).length,
    }));
  }
  const byName = new Map();
  for (const kind of Object.keys(LOOK)) {
    for (const s of S.summary.statuses)
      if (s.kind === kind && !byName.has(s.name)) byName.set(s.name, { label: s.name, look: LOOK[kind], n: 0 });
  }
  for (const item of found) {
    const name = statusOf(item.status)?.name ?? `[${item.status}]`;
    if (!byName.has(name)) byName.set(name, { label: name, look: "s-open", n: 0 });
    byName.get(name).n += 1;
  }
  return [...byName.values()];
}

function metrics(found) {
  const shares = parts(found).filter((part) => part.n);
  const split = h("div", { class: "split", role: "img", "aria-label": shares.map((p) => `${p.n} ${p.label}`).join(", ") });
  for (const part of shares) {
    const bar = h("span", { class: part.look });
    bar.style.setProperty("width", `${(100 * part.n) / found.length}%`);
    split.append(bar);
  }
  const legend = h(
    "div",
    { class: "legend" },
    shares.map((p) => h("span", {}, h("i", { class: p.look }), h("b", { text: p.n }), p.label)),
  );
  const byNote = counts(found, (item) => [item.path]);
  const one = KINDS[S.q.kind]?.one ?? "item";
  return h(
    "div",
    { class: "metrics" },
    h(
      "div",
      { class: "card" },
      h("h3", { text: "Matching" }),
      h(
        "div",
        { class: "big" },
        found.length.toLocaleString(),
        h("small", { text: `${found.length === 1 ? one : `${one}s`} in ${plural(byNote.length, "note")}` }),
      ),
      split,
      legend,
      dueLine(found),
    ),
    h(
      "div",
      { class: "card" },
      h("h3", { text: "By tag" }),
      bars(
        counts(found, (item) => (item.tags?.length ? item.tags : [NO_TAG])),
        (tag) => tag !== NO_TAG && set({ tag }),
        (tag) => (tag === NO_TAG ? tag : `#${tag}`),
      ),
    ),
    h(
      "div",
      { class: "card" },
      h("h3", { text: "By note" }),
      bars(byNote, (path) => set({ path }), titleOf),
    ),
  );
}

/** Open tasks among the items, counted into the agenda's groups as the agenda counts them. */
function dueLine(found) {
  const open = found.filter((item) => item.kind === "task" && !item.done);
  if (!open.length) return null;
  const n = tally(open);
  const span = (b) => h("span", { class: b.key === "overdue" && n[b.key] ? "late" : null }, h("b", { text: n[b.key] }), b.name.toLowerCase());
  const waiting = n.waiting ? h("span", { title: "Tasks that start after today" }, h("b", { text: n.waiting }), "not started yet") : null;
  return h("div", { class: "dueline" }, [...BUCKETS, UNDATED].map(span), waiting);
}

function bars(rows, pick, label) {
  if (!rows.length) return h("p", { class: "muted", text: "None" });
  const most = rows[0][1];
  const bar = ([key, n]) => {
    const fill = h("span", { class: "fill" });
    fill.style.setProperty("width", `${Math.max(4, (100 * n) / most)}%`);
    return h(
      "li",
      {},
      h(
        "button",
        { type: "button", title: `Only ${label(key)}`, onclick: () => pick(key) },
        h("span", { class: `lab${key === NO_TAG ? " none" : ""}`, text: label(key) }),
        h("span", { class: "track" }, fill),
        h("span", { class: "v", text: n }),
      ),
    );
  };
  return h(
    "div",
    {},
    h("ul", { class: "bars" }, rows.slice(0, 6).map(bar)),
    rows.length > 6 ? h("p", { class: "more", text: `and ${rows.length - 6} more` }) : null,
  );
}

function table(found) {
  const sort = SORTS[S.sort.key];
  const sorted = [...found].sort((a, b) => S.sort.dir * sort.cmp(a, b));
  const shown = S.allRows ? sorted : sorted.slice(0, SOME_ROWS);
  const mixed = !S.q.kind;
  const th = (key, label) => {
    const on = S.sort.key === key;
    const flip = () => {
      S.sort = { key, dir: on ? -S.sort.dir : 1 };
      render();
    };
    return h(
      "th",
      { "aria-sort": on ? (S.sort.dir > 0 ? "ascending" : "descending") : null },
      h("button", { type: "button", onclick: flip }, label, on ? icon("sort", "sm") : null),
    );
  };
  const showAll = () => {
    S.allRows = true;
    render();
  };
  return [
    h(
      "div",
      { class: "results-head" },
      h("h2", { text: "Items" }),
      h("span", { class: "muted", text: `${found.length.toLocaleString()}, sorted by ${sort.word}` }),
    ),
    h(
      "div",
      { class: "table-wrap" },
      h(
        "table",
        { class: "results" },
        h(
          "colgroup",
          {},
          h("col", { class: "col-c" }),
          h("col", {}),
          h("col", { class: "col-note" }),
          h("col", { class: "col-due" }),
          h("col", { class: "col-p" }),
          mixed ? h("col", { class: "col-kind" }) : null,
        ),
        h(
          "thead",
          {},
          h(
            "tr",
            {},
            h("th", { class: "c", "aria-label": "Status" }),
            th("text", "Text"),
            th("note", "Note"),
            th("due", "Date"),
            th("prio", "Priority"),
            mixed ? h("th", { class: "k", text: "Kind" }) : null,
          ),
        ),
        h(
          "tbody",
          {},
          shown.map((item) => row(item, mixed)),
        ),
      ),
    ),
    found.length > shown.length
      ? h("button", { class: "btn more-rows", type: "button", onclick: showAll }, `Show all ${plural(found.length, "item")}`)
      : null,
  ];
}

function row(item, mixed) {
  const goNote = (e) => {
    e.stopPropagation();
    openNote(item.path, item.id);
  };
  const tr = h(
    "tr",
    { data: { key: item.id, item: item.id, path: item.path } },
    h(
      "td",
      { class: "c" },
      item.kind === "task" ? checkbox(item) : h("span", { class: "kindtag", text: item.kind === "heading" ? `H${item.level}` : "•" }),
    ),
    h("td", { class: `t-text${item.done ? " done-text" : ""}` }, rewriting(item) ?? itemText(item)),
    h(
      "td",
      { class: "t-note" },
      h("button", { class: "notelink", type: "button", title: item.path, onclick: goNote }, h("span", { text: titleOf(item.path) })),
    ),
    h("td", {}, dateCell(item)),
    h("td", {}, item.fields?.priority ? h("span", { class: "field" }, priorityIcon(item), item.fields.priority) : null),
    mixed ? h("td", { class: "k" }, h("span", { class: "kindtag", text: item.kind })) : null,
  );
  tr.addEventListener("click", () => select(tr));
  tr.addEventListener("dblclick", () => openNote(item.path, item.id));
  tr.addEventListener("contextmenu", (e) => menu(e, item));
  return tr;
}

function noneFound() {
  const { kind, dates = {}, ...rest } = wire(S.q);
  const conditions = [
    ...Object.entries(rest).map(([k, v]) => [`${k}: ${v}`, { [k]: undefined }]),
    ...Object.entries(dates).map(([f, r]) => [`${f}: ${r.after ?? ""}..${r.before ?? ""}`, { dates: { ...S.q.dates, [f]: undefined } }]),
  ];
  const drop = ([label, off]) =>
    h("button", { class: "chip", type: "button", title: "Take this condition off", onclick: () => set(off) }, `${label} ×`);
  return [
    h("div", { class: "results-head" }, h("h2", { text: "Items" })),
    h(
      "div",
      { class: "table-wrap" },
      emptyState(
        "search",
        "No items match",
        conditions.length ? "Every condition must hold. Take one off:" : "This workspace has no items of this kind.",
        h("div", { class: "conds" }, conditions.map(drop)),
        h("button", { class: "btn", type: "button", onclick: () => replace({ kind: S.q.kind ?? "task" }) }, "Clear every condition"),
      ),
    ),
  ];
}
