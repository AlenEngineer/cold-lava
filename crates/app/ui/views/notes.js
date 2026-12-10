// Notes: every note, found by its title, path, aliases, tags and words, and the note picked.

import * as api from "../api.js";
import { S, back, emptyWorkspace, external, keep, openNote, openPath, paintSel, queryTag, refresh, select } from "../app.js";
import { emptyState, h, hints, icon, kbd, mono, plural, viewHead } from "../dom.js";
import { failed, itemText, taskRow, titleOf } from "../items.js";

const VIEW_NAMES = { agenda: "Agenda", query: "Query" };

/** The list's rows in order: every note, or when searching, the notes found by name, then the lines found by their words. */
export function rows() {
  const note = (n) => ({ key: n.path, path: n.path, note: n });
  if (!S.search.trim()) return S.list.map(note);
  return [...S.matches.map(note), ...S.hits.map((hit) => ({ key: `${hit.path}:${hit.line}`, path: hit.path, hit }))];
}

const picked = () => rows().find((row) => row.key === S.sel.notes?.key);

let asked = 0;

/** Reads the picked row's note; false when a later read started meanwhile. */
async function loadPage() {
  const mine = ++asked;
  const path = picked()?.path;
  const page = path ? await api.note(path) : null;
  if (mine !== asked) return false;
  S.page = page;
  return true;
}

export async function load() {
  const words = S.search.trim();
  [S.list, S.matches, S.hits] = await Promise.all([api.notes(), words ? api.notes(words) : [], words ? api.search(words) : []]);
  keep(
    "notes",
    rows().map((row) => row.key),
  );
  await loadPage();
}

/** The picked note follows the list's selection. */
export async function showPage() {
  if (!(await loadPage())) return;
  drawPage();
  document.getElementById("note")?.scrollTo(0, 0);
}

let typing = 0;

export function draw(main) {
  const { notes, folders } = S.summary;
  const sub = notes ? `${plural(notes, "note")} in ${plural(folders.length, "folder")}` : "No notes";
  main.append(
    viewHead("Notes", sub, hints([["/"], "search"], [["j", "k"], "move"], [["Enter"], "tasks"], [["o"], "Obsidian"], [["e"], "editor"])),
  );
  if (!notes) return main.append(h("div", { class: "scroll" }, emptyWorkspace()));
  const words = S.search.trim();
  const input = h("input", {
    class: "input",
    id: "search",
    type: "search",
    placeholder: "Search titles, tags, text",
    value: S.search,
    "aria-label": "Search notes",
    spellcheck: "false",
  });
  input.addEventListener("input", () => {
    S.search = input.value;
    S.sel.notes = undefined;
    clearTimeout(typing);
    typing = setTimeout(refresh, 120);
  });
  const lines = S.hits.length >= 200 ? "200+ lines" : plural(S.hits.length, "line");
  const meta = words
    ? [h("span", { text: `${plural(S.matches.length, "note")}, ${lines}` }), h("span", {}, kbd("Esc"), " clear")]
    : h("span", { text: "By folder" });
  main.append(
    h(
      "div",
      { class: "notes", id: "notes" },
      h(
        "div",
        { class: "notes-list" },
        h("div", { class: "search" }, icon("search", "sm"), input, words ? null : kbd("/")),
        h("div", { class: "list-meta" }, meta),
        list(words),
      ),
      h("section", { class: "note", id: "note", "aria-label": "Note" }),
    ),
  );
  drawPage();
}

function list(words) {
  const ul = h("ul", { class: "nrows", id: "nrows", "aria-label": "Notes" });
  let group;
  for (const row of rows()) {
    const label = row.hit ? "In the text" : words ? null : (row.note.folder ?? "Top level");
    if (label && label !== group)
      ul.append(h("li", { class: "folder-label", "aria-hidden": "true" }, icon(row.hit ? "search" : "folder", "sm"), label));
    group = label ?? group;
    const li = row.note ? noteRow(row.note, words) : hitRow(row.hit, words);
    li.addEventListener("click", () => select(li));
    ul.append(li);
  }
  if (!ul.childElementCount) {
    const clear = () => {
      S.search = "";
      refresh();
    };
    ul.append(
      h(
        "li",
        {},
        emptyState(
          "search",
          "No notes match",
          `No note holds “${words}” in its title, path, aliases, tags or text. The search ignores case and accents.`,
          h("button", { class: "btn", type: "button", onclick: clear }, "Clear the search"),
        ),
      ),
    );
  }
  return ul;
}

const noteRow = (note, words) =>
  h(
    "li",
    { class: "nrow", data: { key: note.path, path: note.path } },
    h("span", { class: "title" }, highlight(note.title, words)),
    h("span", { class: "open", title: plural(note.open, "open task"), text: note.open ? `${note.open} open` : "" }),
    h(
      "span",
      { class: "where" },
      words && note.folder ? mono(`${note.folder}/`) : null,
      h("span", { class: "tags", text: note.tags.map((t) => `#${t}`).join("  ") }),
    ),
  );

const hitRow = (hit, words) =>
  h(
    "li",
    { class: "nrow", data: { key: `${hit.path}:${hit.line}`, path: hit.path } },
    h("span", { class: "title", text: titleOf(hit.path) }),
    h("span", { class: "open", text: `line ${hit.line + 1}` }),
    h("span", { class: "where" }, h("span", { class: "tags" }, highlight(hit.text, words))),
  );

const fold = (s) =>
  s
    .normalize("NFD")
    .replace(/[\u0300-\u036f\u02bb]/g, "")
    .toLowerCase();

/** `text` with the first word searched for marked, both folded as the engine's search_key folds them. */
function highlight(text, words) {
  const word = fold(words.split(/\s+/)[0] ?? "");
  if (!word) return text;
  let folded = "";
  const from = [];
  let at = 0;
  for (const ch of text) {
    const f = fold(ch);
    folded += f;
    from.push(...Array(f.length).fill(at));
    at += ch.length;
  }
  from.push(at);
  const hit = folded.indexOf(word);
  if (hit < 0) return text;
  const [start, end] = [from[hit], from[hit + word.length]];
  return [text.slice(0, start), h("mark", { text: text.slice(start, end) }), text.slice(end)];
}

function drawPage() {
  const pane = document.getElementById("note");
  if (!pane) return;
  const why = picked() ? "This note isn't in the workspace any more." : "Pick a note on the left, or move with j and k.";
  pane.replaceChildren(...(S.page ? page(S.page) : [h("p", { class: "pick", text: why })]));
  paintSel();
}

function page({ note, backlinks }) {
  const items = note.items ?? [];
  const headings = items.filter((i) => i.kind === "heading");
  const action = (glyph, label, key, where) =>
    h("button", { class: "btn", type: "button", onclick: () => external(where) }, icon(glyph, "sm"), label, kbd(key));
  const head = h(
    "div",
    { class: "note-head" },
    h(
      "div",
      { class: "grow" },
      S.back
        ? h("button", { class: "back", type: "button", onclick: back }, icon("back", "sm"), `Back to ${VIEW_NAMES[S.back]}`, kbd("Esc"))
        : null,
      h("h1", { text: note.title }),
      h("div", { class: "path mono", text: note.path }),
      note.aliases?.length ? h("div", { class: "aliases", text: `Also called ${note.aliases.join(", ")}` }) : null,
    ),
    h("div", { class: "acts" }, action("out", "Open in Obsidian", "o", "obsidian"), action("edit", "Open in editor", "e", "editor")),
  );
  const main = h(
    "div",
    { class: "main-col" },
    properties(note),
    tasks(
      items.filter((i) => i.kind === "task"),
      new Map(headings.map((i) => [i.id, i.text])),
    ),
    bullets(items.filter((i) => i.kind === "listitem")),
  );
  const side = h("div", { class: "side-col" }, outline(note, headings), linksOut(note), linksIn(backlinks));
  return [head, h("div", { class: "note-body" }, main, side)];
}

const sect = (title, n, ...content) =>
  h("section", { class: "sect" }, h("h3", {}, title, n == null ? null : h("span", { class: "n", text: n })), content);
const quiet = (text) => h("p", { class: "muted", text });
const tagChip = (tag) =>
  h("button", { class: "chip", type: "button", text: `#${tag}`, title: `Query #${tag}`, onclick: () => queryTag(tag) });

function shown(value) {
  if (value == null || value === "") return h("span", { class: "muted", text: "empty" });
  if (Array.isArray(value))
    return value.map((v) => h("span", { class: "chip", text: typeof v === "object" ? JSON.stringify(v) : String(v) }));
  if (typeof value === "object") return mono(JSON.stringify(value));
  return typeof value === "number" ? mono(String(value)) : String(value);
}

function properties(note) {
  const props = Object.entries(note.properties ?? {}).filter(([key]) => key !== "tags" && key !== "aliases");
  const tags = note.tags ?? [];
  if (!props.length && !tags.length) return null;
  const tr = (key, value) => h("tr", {}, h("th", { text: key }), h("td", {}, value));
  const rows = [tags.length ? tr("tags", tags.map(tagChip)) : null, ...props.map(([key, value]) => tr(key, shown(value)))];
  return sect("Properties", null, h("table", { class: "props" }, h("tbody", {}, rows)));
}

function tasks(list, headingText) {
  if (!list.length) return sect("Tasks", null, quiet("No tasks in this note."));
  const open = list.filter((task) => !task.done).length;
  const ul = h("ul", { class: "rows" });
  let section;
  for (const task of list) {
    if (task.section !== section && headingText.get(task.section))
      ul.append(h("li", { class: "sec-label", "aria-hidden": "true", text: headingText.get(task.section) }));
    section = task.section;
    ul.append(taskRow(task));
  }
  return sect("Tasks", `${open} open · ${list.length - open} done`, ul);
}

const bullets = (list) =>
  list.length
    ? sect(
        "List items",
        list.length,
        h(
          "ul",
          { class: "plain" },
          list.map((item) => h("li", {}, itemText(item))),
        ),
      )
    : null;

function outline(note, headings) {
  if (!headings.length) return null;
  const top = Math.min(...headings.map((x) => x.level));
  const edit = () => api.openInEditor(note.path).catch(failed);
  const li = (x) =>
    h(
      "li",
      { class: `l${x.level - top + 1}` },
      h(
        "button",
        { type: "button", title: `Line ${x.line + 1}. Open in your editor`, onclick: edit },
        h("span", { class: "lvl", text: `H${x.level}` }),
        h("span", { text: x.text }),
        h("span", { class: "ln", text: `line ${x.line + 1}` }),
      ),
    );
  return sect("Outline", null, h("ul", { class: "outline" }, headings.map(li)));
}

function linksOut(note) {
  const seen = new Set();
  const links = (note.links ?? []).filter((l) => !seen.has(`${l.target}#${l.subpath}`) && seen.add(`${l.target}#${l.subpath}`));
  const li = (l) =>
    h(
      "li",
      {},
      l.embed ? h("span", { class: "kind", title: "Embedded" }, icon("embed", "sm")) : null,
      l.resolved
        ? h("button", {
            class: "wikilink",
            type: "button",
            title: l.resolved,
            text: l.display || l.target,
            onclick: () => openPath(l.resolved),
          })
        : [
            h("span", { class: "unres", title: "No note by this name yet", text: l.target }),
            h("span", { class: "kind", text: "no note yet" }),
          ],
      h("span", { class: "ln", text: `line ${l.line + 1}` }),
    );
  const body = links.length ? h("ul", { class: "links" }, links.map(li)) : quiet("This note links to nothing.");
  return h("section", { class: "sect" }, h("h3", {}, icon("fwd", "sm"), "Links", h("span", { class: "n", text: links.length })), body);
}

function linksIn(backlinks) {
  const li = ([from, link]) =>
    h(
      "li",
      {},
      h("button", { class: "wikilink", type: "button", title: from, text: titleOf(from), onclick: () => openNote(from) }),
      h("span", { class: "ln", text: `line ${link.line + 1}` }),
    );
  const body = backlinks.length ? h("ul", { class: "links" }, backlinks.map(li)) : quiet("No note links here yet.");
  return h(
    "section",
    { class: "sect" },
    h("h3", {}, icon("back", "sm"), "Backlinks", h("span", { class: "n", text: backlinks.length })),
    body,
  );
}
