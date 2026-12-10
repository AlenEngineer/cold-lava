// One note: its properties, an outline of its items, and the links out of it and into it.

import * as api from "../api.js";
import { fill, h } from "../dom.js";
import { failed, itemMeta, itemText, noteHref, taskBox } from "../items.js";
import { isNote, stale, titleOf, ws } from "../workspace.js";

export function note(main, route) {
  const path = route.arg;
  const page = h("div", { class: "page wide" });
  main.append(page);
  async function refresh() {
    const found = path ? await api.note(path) : null;
    fill(page, found ? notePage(found) : gone(path));
  }
  return { refresh, path };
}

function notePage({ note, backlinks }) {
  const folder = ws.notes.get(note.path)?.folder;
  const aliases = note.aliases ?? [];
  const tags = note.tags ?? [];
  return [
    h(
      "div",
      { class: "note-bar" },
      h("button", { class: "quiet", type: "button", onclick: () => history.back() }, "Back"),
      h(
        "div",
        { class: "actions" },
        h("button", { class: "action", type: "button", title: "Shortcut: o", onclick: () => api.openInObsidian(note.path).catch(failed) }, "Open in Obsidian"),
        h("button", { class: "action", type: "button", title: "Shortcut: e", onclick: () => api.openInEditor(note.path).catch(failed) }, "Open in editor"),
      ),
    ),
    h(
      "header",
      { class: "note-head" },
      h("p", { class: "crumbs" }, folder ? h("a", { href: `#/notes?q=${encodeURIComponent(folder)}` }, folder) : "Top level"),
      h("h1", {}, note.title),
      aliases.length > 0 ? h("p", { class: "aka" }, `Also called ${aliases.join(", ")}`) : null,
      tags.length > 0 ? h("p", { class: "tag-list" }, tags.map(tagLink)) : null,
    ),
    h(
      "div",
      { class: "note-grid" },
      h("div", {}, properties(note), outline(note)),
      h("aside", {}, linksOut(note), linksIn(backlinks)),
    ),
  ];
}

const tagLink = (tag) => h("a", { class: "tag", href: `#/query?tag=${encodeURIComponent(tag)}` }, `#${tag}`);

function block(title, many, ...content) {
  return h("section", { class: "block" }, h("h2", {}, title, many > 0 ? h("span", { class: "n" }, many) : null), content);
}

// Shown under the title already.
const ABOVE = new Set(["tags", "aliases"]);

function properties(note) {
  const rows = Object.entries(note.properties ?? {}).filter(([key]) => !ABOVE.has(key));
  if (!rows.length) return null;
  const tr = ([key, value]) => h("tr", {}, h("th", { scope: "row" }, key), h("td", {}, shown(value)));
  return block("Properties", 0, h("table", { class: "props" }, h("tbody", {}, rows.map(tr))));
}

const scalar = (value) => (value === null ? "" : typeof value === "object" ? JSON.stringify(value) : String(value));
const shown = (value) => (Array.isArray(value) ? value.map((v) => h("span", { class: "pill" }, scalar(v))) : scalar(value));

function outline(note) {
  const items = note.items ?? [];
  if (!items.length) return block("Outline", 0, h("p", { class: "quiet-text" }, "No headings, tasks or lists in this note."));
  const byId = new Map(items.map((item) => [item.id, item]));
  const levels = items.filter((item) => item.kind === "heading").map((item) => item.level);
  const top = levels.length ? Math.min(...levels) : 1;
  const depth = (item) => {
    let d = 0;
    for (let up = byId.get(item.parent); up; up = byId.get(up.parent)) d += 1;
    return d;
  };
  const indent = (item) =>
    item.kind === "heading" ? item.level - top : (byId.get(item.section)?.level ?? top - 1) - top + 1 + depth(item);
  const rows = items.map((item) => {
    const li = (ROWS[item.kind] ?? ROWS.listitem)(item);
    li.style.setProperty("--indent", indent(item));
    return li;
  });
  return block("Outline", 0, h("ol", { class: "outline" }, rows));
}

const ROWS = {
  heading: (item) => h("li", { class: `ol-heading h${item.level}` }, itemText(item)),
  task(item) {
    const li = h("li", { class: item.done ? "done" : null, "data-path": item.path });
    const ticked = (after) => {
      li.classList.toggle("done", Boolean(after.done));
      setTimeout(stale, 450);
    };
    li.append(taskBox(item, ticked), itemText(item));
    const meta = itemMeta(item, { note: false });
    if (meta) li.append(meta);
    return li;
  },
  listitem: (item) => h("li", {}, h("span", { class: "bullet", "aria-hidden": "true" }), itemText(item)),
};

function linksOut(note) {
  const unique = new Map();
  for (const link of note.links ?? []) {
    const key = link.resolved ?? `?${link.target}`;
    if (!unique.has(key)) unique.set(key, link);
  }
  const links = [...unique.values()];
  if (!links.length) return block("Links", 0, h("p", { class: "quiet-text" }, "This note doesn't link anywhere."));
  return block("Links", links.length, h("ul", { class: "link-list" }, links.map(linkOut)));
}

function linkOut(link) {
  if (!link.resolved) return h("li", { class: "unresolved", title: "No note has this name yet" }, link.target);
  if (isNote(link.resolved)) {
    return h("li", {}, h("a", { href: noteHref(link.resolved), "data-nav": true }, titleOf(link.resolved)));
  }
  const open = () => api.openInEditor(link.resolved).catch(failed);
  return h("li", {}, h("button", { type: "button", title: "Open with its app", onclick: open }, link.resolved.split("/").pop()));
}

function linksIn(backlinks) {
  const from = new Map();
  for (const [path] of backlinks) from.set(path, (from.get(path) ?? 0) + 1);
  if (!from.size) return block("Linked from", 0, h("p", { class: "quiet-text" }, "No note links here yet."));
  const rows = [...from].sort(([a], [b]) => titleOf(a).localeCompare(titleOf(b)));
  const li = ([path, many]) =>
    h(
      "li",
      {},
      h(
        "a",
        { href: noteHref(path), "data-nav": true },
        titleOf(path),
        many > 1 ? h("span", { class: "times" }, `${many} links`) : null,
      ),
    );
  return block("Linked from", rows.length, h("ul", { class: "link-list" }, rows.map(li)));
}

function gone(path) {
  return [
    h(
      "header",
      { class: "view-head" },
      h("h1", {}, path ? titleOf(path) : "No note"),
      h("p", { class: "lede" }, "This note isn't in the workspace any more. It may have been renamed, moved or deleted."),
    ),
    h("a", { class: "action", href: "#/notes" }, "Find it in Notes"),
  ];
}
