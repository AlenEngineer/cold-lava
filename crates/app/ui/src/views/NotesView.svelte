<!--
  Notes: the links to fix and every note, found by its title, path, tags and words, and the note
  picked, shown as a page to read.

  The page is the note as the engine wrote it for reading (render.rs), made live: a task's checkbox
  ticks it, its words are edited in its line and its menu opens on it as a row's are, and its
  links, tags and images work as they do everywhere else. The engine cleaned the HTML, so no
  script, handler, style or frame is left; it is the one place HTML is parsed.

  While `app.editor` is set, the note's whole text stands there instead, to edit as it is in the
  file. What would leave unsaved text asks first, in a bar under the note's name.
-->
<script>
  import { tick, untrack } from "svelte";
  import EmptyWorkspace from "../components/EmptyWorkspace.svelte";
  import UnsavedBar from "../components/UnsavedBar.svelte";
  import * as api from "../lib/api.js";
  import { NO_FILE, boxOf, could, pageChipsOf, plural, priorityOf, titleOf } from "../lib/format.js";
  import { entered, tabbed } from "../lib/lines.js";
  import {
    FLASH_MS,
    addImages,
    addLinkedNote,
    app,
    applyEdit,
    couldBe,
    editFrontmatter,
    external,
    failed,
    keepEditing,
    notesRows,
    openContextMenu,
    openDeleteNote,
    openNewNote,
    openNote,
    openPath,
    openRenameNote,
    placeAt,
    placeName,
    queryTag,
    refresh,
    reloadEditor,
    saveEditor,
    select,
    settleRewrite,
    startEditing,
    stopEditing,
    syncSelection,
    tickTask,
    toast,
    travel,
    unsaved,
  } from "../lib/store.svelte.js";
  import Icon from "../lib/ui/Icon.svelte";
  import Kbd from "../lib/ui/Kbd.svelte";

  const HINTS = [
    [["/"], "search"],
    [["j", "k"], "move"],
    [["Enter"], "tasks"],
    [["i"], "edit"],
    [["o"], "Obsidian"],
    [["e"], "editor"],
  ];
  const EDITING_HINTS = [
    [["Ctrl", "S"], "save"],
    [["Esc"], "read"],
  ];

  // ---------- the list ----------

  const words = $derived(app.search.trim());
  const sub = $derived.by(() => {
    const { notes = 0, folders = [] } = app.summary ?? {};
    const counted = notes ? `${plural(notes, "note")} in ${plural(folders.length, "folder")}` : "No notes";
    return [counted, app.summary?.left_out_why].filter(Boolean).join(" · ");
  });

  /** What each kind of row (`notesRows`) stands under: its group's label, if it has one, and icon. */
  const GROUPS = {
    link: { label: () => "Links to fix", glyph: "alert" },
    hit: { label: () => "In the text", glyph: "search" },
    note: { label: ({ note }) => (words ? null : (note.folder ?? "Top level")), glyph: "folder" },
  };

  /** The list's rows, each with the label of the group it starts, if it starts one. */
  const rows = $derived.by(() => {
    let group;
    return notesRows().map((row) => {
      const label = GROUPS[row.kind].label(row);
      const starts = label && label !== group ? label : null;
      group = label ?? group;
      return { ...row, starts };
    });
  });

  const found = $derived.by(() => {
    if (!words) return "";
    const lines = app.hits.length >= 200 ? "200+ lines" : plural(app.hits.length, "line");
    return [
      app.matches.length || !app.hits.length ? `${app.matches.length.toLocaleString()} by name` : null,
      app.hits.length ? `${lines} in ${plural(new Set(app.hits.map((hit) => hit.path)).size, "note")}` : null,
    ]
      .filter(Boolean)
      .join(" · ");
  });

  let typing = 0;

  function searched() {
    // The note being edited stays picked, whatever the search finds.
    if (!app.editor) app.sel.notes = undefined;
    clearTimeout(typing);
    typing = setTimeout(refresh, 120);
  }

  function clearSearch() {
    app.search = "";
    refresh();
  }

  // ---------- the page ----------

  let pane = $state(null);
  const page = $derived(app.page);
  const note = $derived(page?.note);
  const editor = $derived(app.editor);
  /** The path of the note in the pane: the one being edited stays there, even once its file is gone. */
  const shown = $derived(editor?.path ?? note?.path);
  const dirty = $derived(unsaved(editor));
  const saving = $derived(editor?.status === "saving");
  const items = $derived(note?.items ?? []);
  const byId = $derived(new Map(items.map((item) => [item.id, item])));
  const headings = $derived(items.filter((i) => i.kind === "heading"));
  const top = $derived(Math.min(...headings.map((x) => x.level)));
  const before = $derived(placeAt(-1));
  const why = $derived(
    app.list.some((note) => note.path === app.sel.notes?.place?.path) ? "This note isn't in the workspace any more." : "Pick a note on the left, or move with j and k.",
  );

  // A note opened anew is read from its top.
  $effect(() => {
    note?.path;
    untrack(() => pane?.scrollTo(0, 0));
  });

  const tags = $derived(note?.tags ?? []);
  const props = $derived(Object.entries(note?.properties ?? {}).filter(([key]) => key !== "tags"));

  /**
   * The tag or property being typed, as the `PropChange` (model.rs) it makes: `{ op, tag }`, or
   * `{ op, key, value }` with `was`, the value as text, when the property is there already.
   */
  let typed = $state(null);
  let sending = false;

  // What was being typed was for the note that was being read.
  $effect(() => {
    shown;
    editor;
    typed = null;
  });

  const addTag = () => (typed = { op: "add-tag", tag: "" });
  const addProperty = () => (typed = { op: "set-property", key: "", value: "" });
  const editProperty = (key, v) => (typed = { op: "set-property", key, value: String(v ?? ""), was: String(v ?? "") });
  /** Whether the property's value is being typed over: no more once another program changed it. */
  const typingOver = (key, v) => typed?.key === key && typed.was === String(v ?? "");

  /** Puts what was being typed away, with the keys back in the list. */
  async function endTyping() {
    typed = null;
    await tick();
    syncSelection();
  }

  /** Enter in a field makes the change; the field stays when it wasn't made. */
  async function submitTyped() {
    const mine = typed;
    if (sending) return;
    const { op, tag, was } = mine;
    if (op === "set-property" && mine.value === was) return endTyping();
    const key = mine.key?.trim();
    if (op === "set-property" && was == null && props.some(([held]) => held === key))
      return void toast({ kind: "warn", glyph: "alert", title: `Not added: “${key}” is already a property`, detail: "Change its value in its own row.", timeout: 8000 });
    sending = true;
    const made = await editFrontmatter(op === "add-tag" ? { op, tag } : { op, key, value: mine.value });
    sending = false;
    if (made && typed === mine) endTyping();
  }

  /** Enter and Esc in a field are its own; the window's keys leave the rest to it (`inField`, App.svelte). */
  function typedKeys(e) {
    if (e.isComposing || (e.key !== "Enter" && e.key !== "Escape")) return;
    e.preventDefault();
    if (e.key === "Enter") submitTyped();
    else endTyping();
  }

  /** Puts the keys in a field just shown. */
  function takeKeys(field) {
    field.focus();
    field.select();
  }

  /** The note's links, each target and subpath once. */
  const linksOut = $derived.by(() => {
    const seen = new Set();
    return (note?.links ?? []).filter((l) => {
      const key = `${l.target}#${l.subpath}`;
      return !seen.has(key) && seen.add(key);
    });
  });

  /** What a link that leads nowhere says: a click makes the note it names (`new_note`, model.rs), when one can be. */
  const nowhere = (newNote) => (newNote ? `Create “${newNote}”` : NO_FILE);

  /** The heading (or the item with the block id) a link's subpath names in the open note. */
  function target(subpath) {
    const name = subpath.split("#").at(-1).trim().toLowerCase();
    const block = name.startsWith("^") ? name.slice(1) : null;
    const named = (item) => (block ? item.block_id?.toLowerCase() === block : item.kind === "heading" && item.text.trim().toLowerCase() === name);
    return app.page?.note.items?.find(named);
  }

  /** Scrolls the page to a heading or a task of the open note. */
  const reveal = (item) => item && pane?.querySelector(`.page [data-item="${CSS.escape(item.id)}"]`)?.scrollIntoView({ block: "start" });

  // ---------- the page's HTML, made live ----------

  const SVG = "http://www.w3.org/2000/svg";

  /** An element for the page: `props` as attributes, `class` and `text` as such; children nodes or text. */
  function h(tag, props = {}, ...kids) {
    const el = document.createElement(tag);
    for (const [k, v] of Object.entries(props)) {
      if (v == null || v === false) continue;
      if (k === "class") el.className = v;
      else if (k === "text") el.textContent = v;
      else el.setAttribute(k, v);
    }
    el.append(...kids.flat().filter((kid) => kid != null));
    return el;
  }

  function icon(name, size = "") {
    const svg = document.createElementNS(SVG, "svg");
    svg.setAttribute("class", `icon ${size}`.trim());
    svg.setAttribute("aria-hidden", "true");
    const use = document.createElementNS(SVG, "use");
    use.setAttribute("href", `#i-${name}`);
    svg.append(use);
    return svg;
  }

  /** A task's checkbox, as a row's. */
  function checkbox(task) {
    const { check, checked, label, title, symbol, glyph } = boxOf(task);
    const box = h(
      "button",
      { class: check, type: "button", role: "checkbox", "aria-checked": checked, "aria-label": label, title },
      symbol ? h("span", { class: "symbol", text: symbol }) : icon(glyph),
    );
    box.addEventListener("click", (e) => {
      e.stopPropagation();
      tickTask(task.id);
    });
    return box;
  }

  /** The field for the task's words while they are edited, as a row's. */
  function rewriteField() {
    const input = h("input", {
      class: "input rewrite",
      id: "rewrite",
      "aria-label": "The task's words",
      spellcheck: "false",
      autocomplete: "off",
    });
    input.value = untrack(() => app.rewrite?.text ?? "");
    input.addEventListener("input", () => app.rewrite && (app.rewrite.text = input.value));
    input.addEventListener("keydown", (e) => {
      if (e.key !== "Enter" && e.key !== "Escape") return;
      e.preventDefault();
      e.stopPropagation();
      settleRewrite(e.key === "Enter" ? input.value : null);
    });
    // The edit ends only when focus went elsewhere in the window: not to another program.
    input.addEventListener("blur", () =>
      setTimeout(() => {
        if (document.hasFocus() && document.activeElement?.id !== "rewrite") settleRewrite();
      }),
    );
    for (const type of ["click", "dblclick", "contextmenu"]) input.addEventListener(type, (e) => e.stopPropagation());
    return [input, h("div", { class: "rewrite-keys" }, h("kbd", { text: "Enter" }), "save", h("kbd", { text: "Esc" }), "leave it as it was")];
  }

  /** Problems the engine found in a task's field words, as a row shows them. */
  function problems(task) {
    if (!task.problems?.length) return null;
    const one = ({ word, why }) =>
      h("span", { class: "field problem", title: `${word}: ${why}` }, icon("alert", "sm"), h("span", { class: "mono", text: word }), h("span", { class: "why", text: why }));
    return h("span", { class: "problems" }, task.problems.map(one));
  }

  /** Elements that start a block: a task's own line is what its `<li>` holds before the first. */
  const BLOCK = /^(BLOCKQUOTE|DETAILS|DIV|DL|FIGURE|H[1-6]|HR|OL|P|PRE|TABLE|UL)$/;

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
   * Shows the fields render.rs marked in a task's line as the agenda's chips, in place of each
   * field and the space before it; the file keeps them. A field left as written gets no chip.
   */
  function chips(own, task) {
    const written = own.querySelectorAll(".task-field");
    if (!written.length) return;
    const names = new Set();
    for (const field of written) {
      names.add(field.dataset.field);
      const prev = field.previousSibling;
      if (prev?.nodeType === Node.TEXT_NODE) prev.data = prev.data.trimEnd();
      field.remove();
    }
    const fields = Object.fromEntries(Object.entries(task.fields ?? {}).filter(([name]) => names.has(name)));
    const shown = { ...task, fields, times: names.has("time") ? task.times : [] };
    const chip = (c) =>
      h("span", { class: c.late ? "field late" : "field", title: c.title }, c.glyph ? icon(c.glyph, "sm") : null, c.k ? h("span", { class: "k", text: c.k }) : null, c.text);
    const prio = priorityOf(shown);
    const mark = prio && h("span", { class: `prio ${prio.name}`, title: `Priority: ${prio.name}`, "aria-label": `Priority ${prio.name}` }, icon(prio.glyph, "sm"));
    own.append(h("span", { class: "chips" }, pageChipsOf(shown).map(chip), mark));
  }

  /**
   * Says where a link leads, or which files an ambiguous one could mean, and makes one that leads
   * nowhere (its address was cleaned out) plain text. An address moves to `data-href`, so only
   * `clicked` follows it: a link the webview followed itself would take the window away from lode.
   */
  function linked(a) {
    const { path, subpath, tag, ambiguous, newNote } = a.dataset;
    const href = a.getAttribute("href");
    a.removeAttribute("href");
    if (a.classList.contains("unresolved")) a.title = nowhere(newNote);
    else if (ambiguous) a.title = could(a.textContent, JSON.parse(ambiguous));
    else if (tag) a.title = `Query #${tag}`;
    else if (path) a.title = subpath ? `${path} › ${subpath}` : path;
    else if (href) {
      a.dataset.href = href;
      a.classList.add("external");
      a.title = href;
    } else a.replaceWith(...a.childNodes);
    if (tag || path || href || ambiguous || newNote) a.tabIndex = 0;
  }

  /** The open note's images, each read once: its `data:` URL, or the read while it runs. */
  const images = new Map();
  let imagesOf = null;

  /** Shows an image of the workspace. One read before is shown at once, so a page drawn again keeps its height and its scroll. */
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

  /** Bumped each time the page is drawn, so the picked line is marked on the new one. */
  let drawn = $state(0);

  /** Draws the page into `article` again whenever the HTML, the note's items or the task being edited change. */
  function hydrate(article) {
    const html = page?.rendered?.html ?? "";
    const path = note?.path;
    const tasks = byId;
    const editing = app.rewrite?.id ?? null;
    if (path !== imagesOf) {
      images.clear();
      imagesOf = path;
    }
    // A field being typed in keeps the focus when the page is drawn again, so the edit goes on.
    const typing = document.activeElement?.id === "rewrite" && article.contains(document.activeElement);
    const parsed = document.createElement("template");
    parsed.innerHTML = html;
    article.replaceChildren(parsed.content);
    for (const box of article.querySelectorAll("input")) box.disabled = true;
    for (const box of article.querySelectorAll("input[data-item]")) {
      const task = tasks.get(box.dataset.item);
      const li = box.closest("li");
      if (task?.kind !== "task" || li?.dataset.item !== task.id) continue;
      ownLine(li);
      const check = checkbox(task);
      box.replaceWith(check);
      const own = li.querySelector(":scope > .own");
      if (own && editing === task.id) own.replaceChildren(check, ...rewriteField());
      else if (own) {
        chips(own, task);
        const marks = problems(task);
        if (marks) own.append(marks);
      }
      li.classList.add("task");
      li.classList.toggle("done", Boolean(task.done));
      Object.assign(li.dataset, { zone: "task", key: task.id, path: task.path });
      li.tabIndex = -1;
    }
    for (const a of article.querySelectorAll("a")) linked(a);
    for (const img of article.querySelectorAll("img[data-path]")) show(img);
    for (const img of article.querySelectorAll("img:not([data-path])")) img.replaceWith(img.alt);
    for (const table of article.querySelectorAll("table")) {
      const wide = h("div", { class: "wide" });
      table.replaceWith(wide);
      wide.append(table);
    }
    if (typing) {
      const field = article.querySelector("#rewrite");
      field?.focus();
      field?.setSelectionRange(field.value.length, field.value.length);
    }
    untrack(() => drawn++);
  }

  // The picked task's line is marked and holds the focus as a row does; a line just changed flashes.
  $effect(() => {
    drawn;
    const shown = app.inNote;
    const key = app.sel.task?.key;
    const flash = app.flash;
    if (!pane) return;
    for (const li of pane.querySelectorAll('.page li[data-zone="task"][data-key]')) {
      const on = shown && li.dataset.key === key;
      li.classList.toggle("selected", on);
      li.setAttribute("aria-selected", String(on));
      li.tabIndex = on ? 0 : -1;
      const since = performance.now() - (flash?.at ?? -Infinity);
      if (flash?.key === li.dataset.key && since < FLASH_MS) {
        li.classList.remove("flash");
        void li.offsetWidth;
        li.style.animationDelay = `${-since}ms`;
        li.classList.add("flash");
      }
    }
  });

  /**
   * A click in the page: a link goes where it leads, says what it could mean or makes the note it
   * names, a tag goes to its tasks, and a task's line picks it.
   */
  function clicked(e) {
    const a = e.target.closest("a");
    const line = e.target.closest("li[data-key] > .own");
    if (!a) {
      if (line) select("task", line.parentElement.dataset.key);
      return;
    }
    e.preventDefault();
    const { path, subpath, tag, ambiguous, newNote } = a.dataset;
    if (tag) queryTag(tag);
    else if (path)
      openPath(path).then(async () => {
        if (!subpath || app.page?.note.path !== path) return;
        await tick();
        reveal(target(subpath));
      });
    else if (ambiguous) couldBe(a.textContent, JSON.parse(ambiguous));
    else if (newNote) addLinkedNote(newNote);
    else if (a.dataset.href) api.openUrl(a.dataset.href).catch(failed);
  }

  function pageMenu(e) {
    const line = e.target.closest("li[data-key] > .own");
    const task = line && byId.get(line.parentElement.dataset.key);
    if (task) openContextMenu(e, task);
  }

  function pageKeys(e) {
    if (e.key !== "Enter" || !e.target.closest("a")) return;
    e.stopPropagation();
    clicked(e);
  }

  // ---------- the text being edited ----------

  /** Enter goes on with a list or ends it, and Tab and Shift+Tab move its lines in and out. */
  function textKeys(e) {
    if (e.isComposing || e.ctrlKey || e.metaKey || e.altKey) return;
    const field = e.currentTarget;
    const { value, selectionStart: start, selectionEnd: end } = field;
    let edit = null;
    if (e.key === "Enter" && !e.shiftKey && start === end) edit = entered(value, start);
    else if (e.key === "Tab") edit = tabbed(value, start, end, e.shiftKey);
    if (!edit) return;
    e.preventDefault();
    applyEdit(field, edit);
  }

  /** The image files a paste holds. */
  function imagesIn({ files, items }) {
    const held = files.length ? [...files] : [...items].filter((item) => item.kind === "file").map((item) => item.getAsFile());
    return held.filter((file) => file?.type.startsWith("image/"));
  }

  /**
   * An image pasted goes beside the note, with what shows it at the caret. Any other paste is the
   * field's own, and so is one that has text too: a spreadsheet's cells come with a picture of them.
   */
  function pasted(e) {
    if (!e.clipboardData || e.clipboardData.getData("text/plain")) return;
    const images = imagesIn(e.clipboardData);
    if (!images.length) return;
    e.preventDefault();
    addImages(images);
  }
</script>

{#snippet empty(glyph, title, text, action)}
  <div class="empty">
    <Icon name={glyph} class="glyph" />
    <h2>{title}</h2>
    <p>{text}</p>
    {#if action}<div>{@render action()}</div>{/if}
  </div>
{/snippet}

{#snippet clearButton()}
  <button class="btn" type="button" onclick={clearSearch}>Clear the search</button>
{/snippet}

<!-- `text`, with what the search found in it marked: `found`, the engine's stretches of it. -->
{#snippet marked(text, found)}
  {#if found?.length}{#each found as stretch, i (i)}{#if stretch.found != null}<mark>{stretch.found}</mark>{:else}{stretch.text}{/if}{/each}{:else}{text}{/if}
{/snippet}

{#snippet noteRow({ note })}
  <span class="title">{@render marked(note.title, note.found)}</span>
  <span class="open" title={plural(note.open, "open task")}>{note.open ? `${note.open} open` : ""}</span>
  <span class="where">
    {#if words && note.folder}<span class="mono">{note.folder}/</span>{/if}
    <span class="tags">{note.tags.map((t) => `#${t}`).join("  ")}</span>
  </span>
{/snippet}

{#snippet line(place)}
  <span class="title">{titleOf(place.path)}</span>
  <span class="open">line {place.line + 1}</span>
{/snippet}

{#snippet linkRow({ place, link })}
  {@const text = could(link.target, link.ambiguous)}
  {@render line(place)}
  <span class="where" title={text}><span class="tags">{text}</span></span>
{/snippet}

{#snippet hitRow({ place, hit })}
  {@render line(place)}
  <span class="where"><span class="tags">{@render marked(hit.text, hit.found)}</span></span>
{/snippet}

{#snippet sect(title, glyph, n, body)}
  <section class="sect">
    <h3>{#if glyph}<Icon name={glyph} size="sm" />{/if}{title}{#if n != null}<span class="n">{n}</span>{/if}</h3>
    {@render body()}
  </section>
{/snippet}

{#snippet value(v)}
  {#if v == null || v === ""}
    <span class="muted">empty</span>
  {:else if Array.isArray(v)}
    {#each v as each, i (i)}<span class="chip">{typeof each === "object" ? JSON.stringify(each) : String(each)}</span>{/each}
  {:else if typeof v === "object"}
    <span class="mono">{JSON.stringify(v)}</span>
  {:else if typeof v === "number"}
    <span class="mono">{v}</span>
  {:else}
    {String(v)}
  {/if}
{/snippet}

{#snippet opens(path, text)}
  <button class="wikilink" type="button" title={path} onclick={() => openPath(path)}>{text}</button>
{/snippet}

<!-- The bar over the text being edited when its file changed: `kept`, where another program's text was set aside. -->
{#snippet conflict(kept)}
  <div class="edit-notice" role="alert">
    <Icon name="alert" size="sm" />
    <span>
      {#if kept}
        <b>Another program changed this note on disk</b> while lode was saving it. The note may hold your text; what the other program wrote is kept in
        <span class="mono">{kept}</span>.
      {:else}
        <b>Another program changed this note on disk</b> after it was opened here, so lode saved nothing.
      {/if}
      Reloading drops your unsaved text: copy what you need first.
    </span>
    <div class="acts">
      <button class="btn" type="button" onclick={reloadEditor}>Reload from disk</button>
      <button class="btn" type="button" onclick={keepEditing}>Keep editing</button>
    </div>
  </div>
{/snippet}

<!-- A field for one word or value of `typed`. `first`: it takes the keys when it is shown. -->
{#snippet field(name, label, first)}
  <input
    class="input"
    type="text"
    aria-label={label}
    placeholder={name === "key" ? "name" : name}
    spellcheck="false"
    autocomplete="off"
    bind:value={typed[name]}
    onkeydown={typedKeys}
    {@attach first && takeKeys}
  />
{/snippet}

{#snippet removes(label, change)}
  <button class="x" type="button" aria-label={label} title={label} onclick={() => editFrontmatter(change)}><Icon name="x" size="sm" /></button>
{/snippet}

{#snippet tagAdder()}
  {#if typed?.op === "add-tag"}
    {@render field("tag", "New tag", true)}
  {:else}
    <button class="btn ghost" type="button" onclick={addTag}><Icon name="plus" size="sm" />Tag</button>
  {/if}
{/snippet}

{#snippet propertiesBody()}
  {#if tags.length || props.length}
    <table class="props">
      <tbody>
        {#if tags.length}
          <tr>
            <th>tags</th>
            <td colspan="2">
              <div class="prop-line">
                {#each tags as tag (tag)}
                  <span class="prop-tag">
                    <button class="chip" type="button" title="Query #{tag}" onclick={() => queryTag(tag)}>#{tag}</button>
                    {#if page.frontmatter_tags.includes(tag)}{@render removes(`Remove #${tag}`, { op: "remove-tag", tag })}{/if}
                  </span>
                {/each}
                {@render tagAdder()}
              </div>
            </td>
          </tr>
        {/if}
        {#each props as [key, v] (key)}
          <tr>
            <th>{key}</th>
            <td>
              {#if typingOver(key, v)}
                {@render field("value", `Value of ${key}`, true)}
              {:else if v !== null && typeof v === "object"}
                {@render value(v)}
              {:else}
                <button class="prop-value" type="button" title="Edit {key}" onclick={() => editProperty(key, v)}>{@render value(v)}</button>
              {/if}
            </td>
            <td class="prop-end">{@render removes(`Remove property ${key}`, { op: "remove-property", key })}</td>
          </tr>
        {/each}
      </tbody>
    </table>
  {/if}
  <div class="prop-line">
    {#if !tags.length}{@render tagAdder()}{/if}
    {#if typed?.op === "set-property" && typed.was == null}
      {@render field("key", "Property name", true)}
      {@render field("value", "Property value")}
    {:else}
      <button class="btn ghost" type="button" onclick={addProperty}><Icon name="plus" size="sm" />Property</button>
    {/if}
  </div>
{/snippet}

{#snippet outlineBody()}
  <ul class="outline">
    {#each headings as x (x.id)}
      <li class="l{x.level - top + 1}">
        <button type="button" title="Go to line {x.line + 1}" onclick={() => reveal(x)}>
          <span class="lvl">H{x.level}</span><span>{x.text}</span><span class="ln">line {x.line + 1}</span>
        </button>
      </li>
    {/each}
  </ul>
{/snippet}

{#snippet linksBody()}
  {#if linksOut.length}
    <ul class="links">
      {#each linksOut as l, i (i)}
        <li class={{ ambiguous: l.ambiguous }}>
          {#if l.embed}<span class="kind" title="Embedded"><Icon name="embed" size="sm" /></span>{/if}
          {#if l.resolved}
            {@render opens(l.resolved, l.display || l.target)}
          {:else if l.ambiguous}
            <span class="unres" title={could(l.target, l.ambiguous)}>{l.target}</span>
            <span class="kind">{l.ambiguous.length} files have this name</span>
          {:else if l.new_note}
            <button class="wikilink unres" type="button" title={nowhere(l.new_note)} onclick={() => addLinkedNote(l.new_note)}>{l.target}</button>
            <span class="kind">no note yet</span>
          {:else}
            <span class="unres" title={nowhere()}>{l.target}</span>
            <span class="kind">file not found</span>
          {/if}
          <span class="ln">line {l.line + 1}</span>
          {#if l.ambiguous}
            <div class="either">{#each l.ambiguous as path (path)}{@render opens(path, path)}{/each}</div>
          {/if}
        </li>
      {/each}
    </ul>
  {:else}
    <p class="muted">This note links to nothing.</p>
  {/if}
{/snippet}

{#snippet backlinksBody()}
  {#if page.backlinks.length}
    <ul class="links">
      {#each page.backlinks as [from, link], i (i)}
        <li>
          <button class="wikilink" type="button" title={from} onclick={() => openNote(from)}>{titleOf(from)}</button>
          <span class="ln">line {link.line + 1}</span>
        </li>
      {/each}
    </ul>
  {:else}
    <p class="muted">No note links here yet.</p>
  {/if}
{/snippet}

<header class="view-head">
  <div class="grow">
    <h1>Notes</h1>
    <div class="sub">{sub}</div>
  </div>
  <div class="hints">
    {#each editor ? EDITING_HINTS : HINTS as [keys, what] (what)}<span><Kbd {keys} />{what}</span>{/each}
  </div>
  <button class="btn" id="new-note" type="button" onclick={openNewNote}><Icon name="plus" size="sm" />New note<Kbd keys="N" /></button>
</header>

{#if !app.summary?.notes && !editor}
  <div class="scroll"><EmptyWorkspace /></div>
{:else}
  <div class={["notes", (app.inNote || editor) && "has-note"]} id="notes">
    <div class="notes-list">
      <div class="search">
        <Icon name="search" size="sm" />
        <input
          class="input"
          id="search"
          type="search"
          placeholder="Search titles, tags, text"
          aria-label="Search notes"
          spellcheck="false"
          bind:value={app.search}
          oninput={searched}
        />
        {#if !words}<Kbd keys="/" />{/if}
      </div>
      <div class="list-meta">
        {#if words}
          <span>{found}</span><span><Kbd keys="Esc" /> clear</span>
        {:else}
          <span>By folder</span>
        {/if}
      </div>
      <!-- svelte-ignore a11y_no_noninteractive_tabindex (tabindex is 0 only when rows.length > 0, which also sets role="listbox") -->
      <ul
        class="nrows"
        id="nrows"
        role={rows.length ? "listbox" : undefined}
        aria-label="Notes"
        tabindex={rows.length && !rows.some((row) => row.key === app.sel.notes?.key) ? 0 : -1}
      >
        {#each rows as row (row.key)}
          {#if row.starts}
            <li class="folder-label" aria-hidden="true">
              <Icon name={GROUPS[row.kind].glyph} size="sm" />{row.starts}
            </li>
          {/if}
          {@const draw = { note: noteRow, link: linkRow, hit: hitRow }[row.kind]}
          {@const selected = app.sel.notes?.key === row.key}
          <!-- svelte-ignore a11y_click_events_have_key_events (the window's keys move through the list and open the picked note) -->
          <li
            class={["nrow", selected && "selected"]}
            data-zone="notes"
            data-key={row.key}
            data-path={row.place.path}
            role="option"
            aria-selected={selected}
            tabindex={selected ? 0 : -1}
            onclick={() => select("notes", row.key)}
          >
            {@render draw(row)}
          </li>
        {:else}
          <li>
            {@render empty(
              "search",
              "No notes match",
              `No note holds “${words}” in its title, path, tags or text. The search ignores case and accents.`,
              clearButton,
            )}
          </li>
        {/each}
      </ul>
    </div>

    <section class={["note", editor && "editing"]} id="note" aria-label="Note" bind:this={pane}>
      {#if shown}
        <div class="note-head">
          <div class="grow">
            {#if before}
              <button class="back" type="button" onclick={() => travel(-1)}>
                <Icon name="back" size="sm" />Back to {placeName(before)}<Kbd keys={["Alt", "←"]} />
              </button>
            {/if}
            <h1>{editor?.title ?? note?.title}</h1>
            <div class="path mono">{shown}</div>
          </div>
          <div class="acts">
            {#if editor}
              <span class="unsaved" role="status">{saving ? "Saving…" : dirty ? "Unsaved" : ""}</span>
              <button class="btn primary" type="button" disabled={!dirty || saving} onclick={saveEditor}>Save<Kbd keys={["Ctrl", "S"]} /></button>
              <button class="btn" type="button" onclick={stopEditing}>Done<Kbd keys="Esc" /></button>
            {:else}
              <button class="btn" type="button" onclick={() => startEditing()}><Icon name="edit" size="sm" />Edit<Kbd keys="i" /></button>
              <button class="btn" type="button" onclick={() => external("obsidian")}><Icon name="out" size="sm" />Open in Obsidian<Kbd keys="o" /></button>
              <button class="btn" type="button" onclick={() => external("editor")}><Icon name="out" size="sm" />Open in editor<Kbd keys="e" /></button>
              <button class="btn" type="button" onclick={openRenameNote}>Rename</button>
              <button class="btn" type="button" onclick={openDeleteNote}>Delete</button>
            {/if}
          </div>
        </div>
        {#if editor}
          {#if editor.pendingLeave}
            {#if !app.newTask}<UnsavedBar />{/if}
          {:else if editor.status === "conflict"}
            {@render conflict(editor.kept)}
          {/if}
          <textarea
            class="note-text"
            id="note-text"
            aria-label="The note's text"
            spellcheck="false"
            value={editor.draft}
            oninput={(e) => (app.editor.draft = e.currentTarget.value)}
            onkeydown={textKeys}
            onpaste={pasted}
          ></textarea>
        {:else}
          <div class="note-body">
            <div class="main-col">
              {@render sect("Properties", null, null, propertiesBody)}
              {#if page.rendered?.html.trim()}
                <!-- svelte-ignore a11y_no_noninteractive_element_interactions (its links take Enter in pageKeys; its task lines are rows the window's keys move through) -->
                <article class="page" {@attach hydrate} onclick={clicked} oncontextmenu={pageMenu} onkeydown={pageKeys}></article>
              {:else}
                <p class="muted">Nothing is written in this note.</p>
              {/if}
            </div>
            <div class="side-col">
              {#if headings.length}{@render sect("Outline", null, null, outlineBody)}{/if}
              {@render sect("Links", "fwd", linksOut.length, linksBody)}
              {@render sect("Backlinks", "back", page.backlinks.length, backlinksBody)}
            </div>
          </div>
        {/if}
      {:else}
        <p class="pick">{why}</p>
      {/if}
    </section>
  </div>
{/if}
