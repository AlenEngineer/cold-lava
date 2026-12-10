// Every note, found by the words of its path, aliases and tags.

import * as api from "../api.js";
import { fill, h } from "../dom.js";
import { count } from "../format.js";
import { noteHref } from "../items.js";

export function notes(main, route) {
  const search = h("input", {
    type: "search",
    class: "search",
    placeholder: "Search titles, folders, aliases and tags",
    "aria-label": "Search notes",
    spellcheck: "false",
    "data-search": true,
  });
  search.value = route.params.get("q") ?? "";
  const lede = h("p", { class: "lede" });
  const list = h("ol", { class: "notes" });
  main.append(h("div", { class: "page" }, h("header", { class: "view-head" }, h("h1", {}, "Notes"), lede), search, list));

  let asked = 0;
  async function refresh() {
    const words = search.value.trim();
    const mine = ++asked;
    const rows = await api.notes(words);
    if (mine !== asked) return;
    lede.textContent = words ? `${count(rows.length, "note")} with “${words}”.` : `${count(rows.length, "note")}.`;
    fill(list, rows.length ? rows.map(row) : h("li", { class: "empty" }, nothingFound(words)));
  }

  search.addEventListener("input", () => {
    const words = search.value.trim();
    history.replaceState(null, "", words ? `#/notes?q=${encodeURIComponent(words)}` : "#/notes");
    refresh().catch((error) => (lede.textContent = api.problem(error)));
  });
  search.addEventListener("keydown", (event) => {
    if (event.key === "ArrowDown") {
      event.preventDefault();
      list.querySelector("[data-nav]")?.focus();
    } else if (event.key === "Enter") {
      list.querySelector("[data-nav]")?.click();
    }
  });
  requestAnimationFrame(() => search.focus());
  return { refresh };
}

const nothingFound = (words) =>
  words
    ? "No note has all of those words in its title, folder, aliases or tags."
    : "There are no Markdown notes in this folder yet.";

function row(note) {
  return h(
    "li",
    {},
    h(
      "a",
      { class: "note-row", href: noteHref(note.path), "data-nav": true, "data-key": note.path, "data-path": note.path },
      h("span", { class: "title" }, note.title),
      h("span", { class: "open" }, note.open > 0 ? `${note.open} open` : ""),
      h(
        "span",
        { class: "where" },
        h("span", {}, note.folder ?? "Top level"),
        note.tags.map((tag) => h("span", { class: "tag-word" }, `#${tag}`)),
      ),
    ),
  );
}
