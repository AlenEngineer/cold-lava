// Notes: the links to fix and every note, found by its title, path, tags and words, and the note
// picked, shown as a page to read.

import { menu, rewriting } from "../actions.js";
import * as api from "../api.js";
import { S, emptyWorkspace, external, keep, leftOut, openNote, openPath, paintSel, placeAt, placeName, queryTag, refresh, select, travel } from "../app.js";
import { emptyState, fold, h, hints, icon, kbd, mono, plural, viewHead } from "../dom.js";
import { checkbox, could, couldBe, failed, fieldChips, problems, titleOf } from "../items.js";

/**
 * The list's rows in order: the links to fix, then every note; or when searching, the notes found
 * by name, then the lines found by their words.
 */
export function rows() {
  const note = (n) => ({ key: n.path, path: n.path, note: n });
  if (!S.search.trim()) {
    // A link written twice on one line is one row: two rows with one key would hold j still.
    const fix = new Map(S.ambiguous.map(([path, link]) => [`${path}:${link.line}:${link.target}`, { path, link }]));
    return [...[...fix].map(([key, row]) => ({ key, ...row })), ...S.list.map(note)];
  }
  return [...S.matches.map(note), ...S.hits.map((hit) => ({ key: `${hit.path}:${hit.line}`, path: hit.path, hit }))];
}

const picked = () => rows().find((row) => row.key === S.sel.notes?.key);

let asked = 0;

/** The open note's images, each read once: its `data:` URL, or the read while it runs. */
const images = new Map();

/** Reads the picked row's note and its page; false when a later read started meanwhile. */
async function loadPage() {
  const mine = ++asked;
  const path = picked()?.path;
  const [page, rendered] = path ? await Promise.all([api.note(path), api.render(path)]) : [];
  if (mine !== asked) return false;
  if (path !== S.page?.note.path) {
    images.clear();
    if (page) opening(path);
  }
  S.page = page ? { ...page, rendered } : null;
  return true;
}

/** How long a note stays on screen before it counts as opened: passing it on the way down the list doesn't. */
const OPENED_AFTER = 1000;
let dwell = 0;

/** Tells the history the note was opened, once it has stayed on screen a moment. */
function opening(path) {
  clearTimeout(dwell);
  dwell = setTimeout(() => {
    // The history is a side record: failing to write it must not get in the way of reading.
    if (S.view === "notes" && S.page?.note.path === path) api.opened(path).catch(() => {});
  }, OPENED_AFTER);
}

export async function load() {
  const was = picked();
  const words = S.search.trim();
  [S.list, S.matches, S.hits, S.ambiguous] = await Promise.all([
    api.notes(),
    words ? api.notes(words) : [],
    words ? api.search(words) : [],
    words ? [] : api.ambiguous(),
  ]);
  const now = rows();
  // A picked row that goes while its note stays, as a link once it is fixed, hands the pick to
  // that note's first row: the page stays on the note instead of the row now in its place.
  const sel = S.sel.notes;
  if (was && sel?.key === was.key && !now.some((row) => row.key === was.key))
    sel.key = now.find((row) => row.path === was.path)?.key ?? sel.key;
  keep(
    "notes",
    now.map((row) => row.key),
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
  const counted = notes ? `${plural(notes, "note")} in ${plural(folders.length, "folder")}` : "No notes";
  const sub = [counted, leftOut()].filter(Boolean).join(" · ");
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
  const found = [
    S.matches.length || !S.hits.length ? `${S.matches.length.toLocaleString()} by name` : null,
    S.hits.length ? `${lines} in ${plural(new Set(S.hits.map((hit) => hit.path)).size, "note")}` : null,
  ];
  const meta = words
    ? [h("span", { text: found.filter(Boolean).join(" · ") }), h("span", {}, kbd("Esc"), " clear")]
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
    const label = row.hit ? "In the text" : row.link ? "Links to fix" : words ? null : (row.note.folder ?? "Top level");
    if (label && label !== group)
      ul.append(h("li", { class: "folder-label", "aria-hidden": "true" }, icon(row.hit ? "search" : row.link ? "alert" : "folder", "sm"), label));
    group = label ?? group;
    const li = row.note ? noteRow(row.note, words) : row.link ? linkRow(row) : hitRow(row.hit, words);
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
          `No note holds “${words}” in its title, path, tags or text. The search ignores case and accents.`,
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

/** A link to fix: the note it is in, its line, and the files it could mean. */
const linkRow = ({ key, path, link }) => {
  const text = could(link.target, link.ambiguous);
  return h(
    "li",
    { class: "nrow", data: { key, path } },
    h("span", { class: "title", text: titleOf(path) }),
    h("span", { class: "open", text: `line ${link.line + 1}` }),
    h("span", { class: "where", title: text }, h("span", { class: "tags", text })),
  );
};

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

function page({ note, backlinks, rendered }) {
  const items = note.items ?? [];
  const headings = items.filter((i) => i.kind === "heading");
  const action = (glyph, label, key, where) =>
    h("button", { class: "btn", type: "button", onclick: () => external(where) }, icon(glyph, "sm"), label, kbd(key));
  const before = placeAt(-1);
  const head = h(
    "div",
    { class: "note-head" },
    h(
      "div",
      { class: "grow" },
      before
        ? h("button", { class: "back", type: "button", onclick: () => travel(-1) }, icon("back", "sm"), `Back to ${placeName(before)}`, kbd("Alt", "←"))
        : null,
      h("h1", { text: note.title }),
      h("div", { class: "path mono", text: note.path }),
    ),
    h("div", { class: "acts" }, action("out", "Open in Obsidian", "o", "obsidian"), action("edit", "Open in editor", "e", "editor")),
  );
  const main = h("div", { class: "main-col" }, properties(note), article(items, rendered));
  const side = h("div", { class: "side-col" }, outline(headings), linksOut(note), linksIn(backlinks));
  return [head, h("div", { class: "note-body" }, main, side)];
}

/** Elements that start a block: a task's own line is what its `<li>` holds before the first. */
const BLOCK = /^(BLOCKQUOTE|DETAILS|DIV|DL|FIGURE|H[1-6]|HR|OL|P|PRE|TABLE|UL)$/;

/**
 * The note as the engine wrote it for reading (render.rs), made live: a task's checkbox ticks it,
 * its words are edited in its line and its menu opens on it as a row's are, and its links, tags
 * and images work as they do everywhere else.
 */
function article(items, rendered) {
  if (!rendered?.html.trim()) return quiet("Nothing is written in this note.");
  const parsed = document.createElement("template");
  // The one place HTML is parsed: the engine cleaned it, so no script, handler, style or frame is left.
  parsed.innerHTML = rendered.html;
  const page = h("article", { class: "page" }, parsed.content);
  const byId = new Map(items.map((item) => [item.id, item]));
  for (const box of page.querySelectorAll("input")) box.disabled = true;
  for (const box of page.querySelectorAll("input[data-item]")) {
    const task = byId.get(box.dataset.item);
    const li = box.closest("li");
    if (task?.kind !== "task" || li?.dataset.item !== task.id) continue;
    ownLine(li);
    const check = checkbox(task);
    box.replaceWith(check);
    const own = li.querySelector(":scope > .own");
    const editing = rewriting(task);
    if (editing) own.replaceChildren(check, ...editing);
    else if (own) {
      chips(own, task);
      const marks = problems(task);
      if (marks) own.append(marks);
    }
    li.classList.add("task");
    li.classList.toggle("done", Boolean(task.done));
    Object.assign(li.dataset, { key: task.id, path: task.path });
  }
  for (const a of page.querySelectorAll("a")) linked(a);
  for (const img of page.querySelectorAll("img[data-path]")) show(img);
  for (const img of page.querySelectorAll("img:not([data-path])")) img.replaceWith(img.alt);
  for (const table of page.querySelectorAll("table")) {
    const wide = h("div", { class: "wide" });
    table.replaceWith(wide);
    wide.append(table);
  }
  page.addEventListener("click", clicked);
  page.addEventListener("contextmenu", (e) => {
    const line = e.target.closest("li[data-key] > .own");
    if (line) menu(e, byId.get(line.parentElement.dataset.key));
  });
  page.addEventListener("keydown", (e) => {
    if (e.key !== "Enter" || !e.target.closest("a")) return;
    e.stopPropagation();
    clicked(e);
  });
  return page;
}

/** Puts what a task's `<li>` holds before its first block (its children, say) in `.own`. */
function ownLine(li) {
  const line = [];
  for (const node of li.childNodes) {
    if (node.nodeType === Node.ELEMENT_NODE && BLOCK.test(node.tagName)) break;
    line.push(node);
  }
  if (line.some((node) => node.nodeType === Node.ELEMENT_NODE || node.textContent.trim())) li.prepend(h("span", { class: "own" }, line));
  else li.querySelector(":scope > p")?.classList.add("own");
}

/**
 * Shows the fields render.rs marked in a task's line as the agenda's chips, in place of each field
 * and the space before it; the file keeps them. A field left as written gets no chip.
 */
function chips(own, task) {
  const written = own.querySelectorAll(".task-field");
  if (!written.length) return;
  const names = new Set();
  for (const field of written) {
    names.add(field.dataset.field);
    const before = field.previousSibling;
    if (before?.nodeType === Node.TEXT_NODE) before.data = before.data.trimEnd();
    field.remove();
  }
  const fields = Object.fromEntries(Object.entries(task.fields ?? {}).filter(([name]) => names.has(name)));
  own.append(h("span", { class: "chips" }, fieldChips({ ...task, fields, times: names.has("time") ? task.times : [] })));
}

/**
 * Says where a link leads, or which files an ambiguous one could mean, and makes one that leads
 * nowhere (its address was cleaned out) plain text. An address moves to `data-href`, so only `clicked` follows it: a link the webview followed
 * itself would take the window away from lode.
 */
function linked(a) {
  const { path, subpath, tag, ambiguous } = a.dataset;
  const href = a.getAttribute("href");
  a.removeAttribute("href");
  if (a.classList.contains("unresolved")) a.title = "No note by this name yet";
  else if (ambiguous) a.title = could(a.textContent, JSON.parse(ambiguous));
  else if (tag) a.title = `Query #${tag}`;
  else if (path) a.title = subpath ? `${path} › ${subpath}` : path;
  else if (href) {
    a.dataset.href = href;
    a.classList.add("external");
    a.title = href;
  } else a.replaceWith(...a.childNodes);
  if (tag || path || href || ambiguous) a.tabIndex = 0;
}

/** A click in the page: a link goes where it leads or says what it could mean, a tag to its tasks, and a task's line picks it. */
function clicked(e) {
  const a = e.target.closest("a");
  const line = e.target.closest("li[data-key] > .own");
  if (!a) return line && select(line.parentElement);
  e.preventDefault();
  const { path, subpath, tag, ambiguous } = a.dataset;
  if (tag) queryTag(tag);
  else if (path) openPath(path).then(() => subpath && S.page?.note.path === path && reveal(target(subpath)));
  else if (ambiguous) couldBe(a.textContent, JSON.parse(ambiguous));
  else if (a.dataset.href) api.openUrl(a.dataset.href).catch(failed);
}

/** The heading (or the item with the block id) a link's subpath names in the open note. */
function target(subpath) {
  const name = subpath.split("#").at(-1).trim().toLowerCase();
  const block = name.startsWith("^") ? name.slice(1) : null;
  const named = (item) => (block ? item.block_id?.toLowerCase() === block : item.kind === "heading" && item.text.trim().toLowerCase() === name);
  return S.page.note.items?.find(named);
}

/** Scrolls the page to a heading or a task of the open note. */
const reveal = (item) => item && document.querySelector(`#note .page [data-item="${CSS.escape(item.id)}"]`)?.scrollIntoView({ block: "start" });

/**
 * Shows an image of the workspace the page holds. One read before is shown at once, so a page
 * drawn again keeps its height and its scroll.
 */
function show(img) {
  const path = img.dataset.path;
  if (!images.has(path)) {
    const reading = api.image(path).then((url) => {
      images.set(path, url);
      return url;
    });
    images.set(path, reading);
  }
  const known = images.get(path);
  if (typeof known === "string") img.src = known;
  else known.then((url) => (img.src = url), (error) => missing(img, error));
}

const missing = (img, error) =>
  img.replaceWith(h("span", { class: "no-image", title: api.problem(error) }, icon("alert", "sm"), img.alt || img.dataset.path));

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
  const props = Object.entries(note.properties ?? {}).filter(([key]) => key !== "tags");
  const tags = note.tags ?? [];
  if (!props.length && !tags.length) return null;
  const tr = (key, value) => h("tr", {}, h("th", { text: key }), h("td", {}, value));
  const rows = [tags.length ? tr("tags", tags.map(tagChip)) : null, ...props.map(([key, value]) => tr(key, shown(value)))];
  return sect("Properties", null, h("table", { class: "props" }, h("tbody", {}, rows)));
}

function outline(headings) {
  if (!headings.length) return null;
  const top = Math.min(...headings.map((x) => x.level));
  const li = (x) =>
    h(
      "li",
      { class: `l${x.level - top + 1}` },
      h(
        "button",
        { type: "button", title: `Go to line ${x.line + 1}`, onclick: () => reveal(x) },
        h("span", { class: "lvl", text: `H${x.level}` }),
        h("span", { text: x.text }),
        h("span", { class: "ln", text: `line ${x.line + 1}` }),
      ),
    );
  return sect("Outline", null, h("ul", { class: "outline" }, headings.map(li)));
}

/** An embed of a file that isn't a note, such as an image, that no file in the workspace answers. */
const noFile = (link) => link.embed && /\.[a-z0-9]+$/i.test(link.target) && !/\.md$/i.test(link.target);

/** A button in Links, shown as `text`, that opens the file at `path`. */
const opens = (path, text) => h("button", { class: "wikilink", type: "button", title: path, text, onclick: () => openPath(path) });

function linksOut(note) {
  const seen = new Set();
  const links = (note.links ?? []).filter((l) => !seen.has(`${l.target}#${l.subpath}`) && seen.add(`${l.target}#${l.subpath}`));
  const li = (l) =>
    h(
      "li",
      { class: l.ambiguous ? "ambiguous" : null },
      l.embed ? h("span", { class: "kind", title: "Embedded" }, icon("embed", "sm")) : null,
      leads(l),
      h("span", { class: "ln", text: `line ${l.line + 1}` }),
      l.ambiguous ? h("div", { class: "either" }, l.ambiguous.map((path) => opens(path, path))) : null,
    );
  const body = links.length ? h("ul", { class: "links" }, links.map(li)) : quiet("This note links to nothing.");
  return h("section", { class: "sect" }, h("h3", {}, icon("fwd", "sm"), "Links", h("span", { class: "n", text: links.length })), body);
}

/** Where a link in Links leads: its file, the files it could mean, or nowhere yet. */
function leads(l) {
  if (l.resolved) return opens(l.resolved, l.display || l.target);
  if (l.ambiguous)
    return [
      h("span", { class: "unres", title: could(l.target, l.ambiguous), text: l.target }),
      h("span", { class: "kind", text: `${l.ambiguous.length} files have this name` }),
    ];
  return [
    h("span", { class: "unres", title: noFile(l) ? "No file by this name in the workspace" : "No note by this name yet", text: l.target }),
    h("span", { class: "kind", text: noFile(l) ? "file not found" : "no note yet" }),
  ];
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
