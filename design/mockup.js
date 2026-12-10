// lode UI mockup: the views, built from sample-data.js. Every string from a note reaches the
// page through textContent or a text node, never innerHTML. The functions named like the app's
// Tauri commands (notes, notePage, query, edit) stand in for invoke() calls.
"use strict";
(() => {
  const SAMPLE = window.LODE_SAMPLE;
  const TODAY = SAMPLE.today;
  const SETTINGS = SAMPLE.settings;
  const SVG = "http://www.w3.org/2000/svg";
  const $ = (s, r = document) => r.querySelector(s);
  const $$ = (s, r = document) => [...r.querySelectorAll(s)];

  const S = {
    mode: "normal", // normal | empty | firstrun
    notes: structuredClone(SAMPLE.notes),
    view: "agenda",
    sel: { agenda: 0, notes: 0, query: 0, task: 0 },
    notePath: null,
    zone: "list", // the notes view: moving in the list, or in the open note's tasks
    back: null, // the view to go back to from a note opened elsewhere
    search: "",
    q: { kind: "task", done: "open", tag: "", path: "", text: "", due_after: "", due_before: "" },
    sort: { key: "due", dir: 1 },
    undo: null,
    refuseNext: false,
    theme: "auto",
  };

  // ---------- DOM helpers ----------
  function h(tag, props, ...kids) {
    const el = document.createElement(tag);
    for (const [k, v] of Object.entries(props || {})) {
      if (v == null || v === false) continue;
      if (k === "class") el.className = v;
      else if (k === "text") el.textContent = v;
      else if (k.startsWith("on")) el.addEventListener(k.slice(2), v);
      else if (k === "data") Object.assign(el.dataset, v);
      else el.setAttribute(k, v === true ? "" : v);
    }
    for (const c of kids.flat(Infinity)) {
      if (c == null || c === false) continue;
      el.append(c instanceof Node ? c : document.createTextNode(String(c)));
    }
    return el;
  }
  function icon(name, cls = "") {
    const s = document.createElementNS(SVG, "svg");
    s.setAttribute("class", "icon " + cls);
    s.setAttribute("aria-hidden", "true");
    const u = document.createElementNS(SVG, "use");
    u.setAttribute("href", "#i-" + name);
    s.append(u);
    return s;
  }
  const kbd = (...keys) => keys.map((k) => h("kbd", { text: k }));
  const plural = (n, one, many = one + "s") => `${n} ${n === 1 ? one : many}`;

  // ---------- data (stands in for the engine) ----------
  const notes = () => (S.mode === "empty" ? [] : S.notes);
  const noteAt = (p) => notes().find((n) => n.path === p);
  const folderOf = (p) => (p.includes("/") ? p.slice(0, p.lastIndexOf("/")) : "");
  const allItems = () => notes().flatMap((n) => n.items || []);
  const itemById = (id) => allItems().find((i) => i.id === id);
  const statusOf = (sym) => SETTINGS.statuses.find((s) => s.symbol === sym);
  const dateOf = (i) => (i.fields && (i.fields.due || i.fields.scheduled || i.fields.start)) || null;
  const dateKind = (i) => (!i.fields ? null : i.fields.due ? "due" : i.fields.scheduled ? "scheduled" : i.fields.start ? "start" : null);
  // model.rs's search_key: lowercase, accents and ʻokina off.
  const fold = (s) => s.normalize("NFD").replace(/[̀-ͯʻ]/g, "").toLowerCase();
  const PRIO = { highest: 0, high: 1, medium: 2, low: 4, lowest: 5 };
  const prioRank = (i) => (i.fields && i.fields.priority in PRIO ? PRIO[i.fields.priority] : 3);
  const sectionText = (i) => (i.section ? (itemById(i.section) || {}).text : null);

  const day = (iso) => new Date(iso + "T00:00:00Z");
  const days = (a, b) => Math.round((day(b) - day(a)) / 864e5);
  const addDays = (iso, n) => new Date(day(iso).getTime() + n * 864e5).toISOString().slice(0, 10);
  const WD = ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"];
  const MO = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
  const LONG_WD = ["Sunday", "Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday"];
  const LONG_MO = ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"];
  function shortDate(iso) {
    const d = day(iso);
    const s = `${WD[d.getUTCDay()]} ${d.getUTCDate()} ${MO[d.getUTCMonth()]}`;
    return d.getUTCFullYear() === day(TODAY).getUTCFullYear() ? s : `${s} ${d.getUTCFullYear()}`;
  }
  function longDate(iso) {
    const d = day(iso);
    return `${LONG_WD[d.getUTCDay()]} ${d.getUTCDate()} ${LONG_MO[d.getUTCMonth()]} ${d.getUTCFullYear()}`;
  }

  // The `query` command, as model.rs's Query says.
  function runQuery(q) {
    const out = [];
    for (const n of notes()) {
      if (q.path && !(n.path === q.path || n.path.startsWith(q.path + "/"))) continue;
      for (const i of n.items || []) {
        if (q.kind && i.kind !== q.kind) continue;
        if (q.done != null && i.done !== q.done) continue;
        if (q.tag) {
          const tags = [...(i.tags || []), ...(n.tags || [])];
          if (!tags.some((t) => t === q.tag || t.startsWith(q.tag + "/"))) continue;
        }
        if (q.text && !fold(i.text).includes(fold(q.text))) continue;
        const due = i.fields && i.fields.due;
        if (q.due_before && !(due && due <= q.due_before)) continue;
        if (q.due_after && !(due && due >= q.due_after)) continue;
        out.push(i);
      }
    }
    return out;
  }
  function wireQuery() {
    const q = {};
    if (S.q.kind) q.kind = S.q.kind;
    if (S.q.done !== "any") q.done = S.q.done === "done";
    for (const k of ["tag", "path", "text", "due_after", "due_before"]) if (S.q[k]) q[k] = S.q[k];
    return q;
  }
  function backlinks(path) {
    const out = [];
    for (const n of notes()) for (const l of n.links || []) if (l.resolved === path && n.path !== path) out.push([n.path, l]);
    return out;
  }
  function allTags() {
    const c = new Map();
    for (const n of notes()) for (const t of n.tags || []) c.set(t, (c.get(t) || 0) + 1);
    return [...c].sort((a, b) => a[0].localeCompare(b[0]));
  }
  const folders = () => [...new Set(notes().map((n) => folderOf(n.path)).filter(Boolean))].sort();

  // ---------- pieces ----------
  // An item's text with its [[links]] as buttons and its #tags as chips. Links are matched to
  // the note's `links` on the item's line, which is where `resolved` lives.
  function inlineText(item) {
    const note = noteAt(item.path);
    const frag = document.createDocumentFragment();
    const re = /\[\[([^\]]+?)\]\]|(^|\s)#([\p{L}\p{N}_][\p{L}\p{N}_/-]*)/gu;
    const text = item.text;
    let last = 0, m;
    while ((m = re.exec(text))) {
      if (m[1]) {
        frag.append(text.slice(last, m.index));
        const [targetSub, display] = m[1].split("|");
        const target = targetSub.split("#")[0];
        const link = ((note && note.links) || []).find((l) => l.line === item.line && l.target === target);
        if (link && link.resolved) {
          frag.append(h("button", { class: "wikilink", type: "button", title: link.resolved, text: display || target,
            onclick: (e) => { e.stopPropagation(); openNote(link.resolved); } }));
        } else {
          frag.append(h("span", { class: "wikilink unresolved", title: `No note called “${target}” yet`, text: display || target }));
        }
      } else {
        frag.append(text.slice(last, m.index) + m[2]);
        const tag = m[3];
        frag.append(h("button", { class: "chip", type: "button", title: `Query #${tag}`, text: "#" + tag,
          onclick: (e) => { e.stopPropagation(); queryTag(tag); } }));
      }
      last = re.lastIndex;
    }
    frag.append(text.slice(last));
    return frag;
  }
  const tagChip = (t) => h("button", { class: "chip", type: "button", text: "#" + t, title: `Query #${t}`, onclick: () => queryTag(t) });

  function prioIcon(i) {
    const p = i.fields && i.fields.priority;
    if (!p) return null;
    const name = { highest: "p-up2", high: "p-up2", medium: "p-up", low: "p-down", lowest: "p-down2" }[p];
    return h("span", { class: "prio " + p, title: `Priority: ${p}`, "aria-label": `Priority ${p}` }, icon(name, "sm"));
  }

  // `group`: the agenda group the row is in, which already says part of the date.
  function dateCell(i, group) {
    const iso = dateOf(i);
    if (!iso) return h("span", { class: "date" });
    const n = days(TODAY, iso);
    const kind = dateKind(i);
    const cls = n < 0 ? "date late" : n === 0 ? "date today" : "date";
    const d = day(iso);
    let label = n === 0 ? "Today" : n === 1 ? "Tomorrow" : shortDate(iso);
    if (group === "today") label = "";
    if (group === "week") label = n === 1 ? "Tomorrow" : `${WD[d.getUTCDay()]} ${d.getUTCDate()}`;
    const what = kind === "due" ? "Due" : kind === "scheduled" ? "Scheduled" : "Starts";
    const late = n < 0 ? `, ${plural(-n, "day")} ago` : "";
    return h("span", { class: cls, title: `${what} ${iso}${late}` },
      kind !== "due" ? h("span", { class: "sched" }, icon("clock", "sm"), label || what.toLowerCase()) : label);
  }

  function checkbox(i, row) {
    const st = statusOf(i.status) || { name: "Unknown", done: false };
    let cls = "check";
    if (i.status === "/") cls += " progress";
    else if (i.status === "-") cls += " cancelled";
    else if (i.done) cls += " on";
    if (i.fields && i.fields.recurrence) cls += " repeat";
    const label = i.fields && i.fields.recurrence && !i.done
      ? `Repeats ${i.fields.recurrence}: tick it in Obsidian (o)`
      : `${st.name}. ${i.done ? "Untick" : "Tick"} (x)`;
    return h("button", { class: cls, type: "button", title: label, "aria-label": label,
      onclick: (e) => { e.stopPropagation(); tick(i, row); } }, icon(i.status === "-" ? "x" : "check"));
  }

  // One task as a row. `where`: show the note it's in (the agenda, the query).
  function taskRow(i, { where = true, index, attr = "row", group } = {}) {
    const row = h("li", { class: "row" + (i.done ? " done" : "") + (i.parent && !where ? " child" : ""), data: { [attr]: index, id: i.id } });
    const note = noteAt(i.path);
    const sub = [];
    let whereEl = null;
    if (where && note) {
      const sec = sectionText(i);
      whereEl = h("button", { class: "notelink where", type: "button", title: `${i.path}${sec ? " › " + sec : ""}. Open the note (Enter)`,
        onclick: (e) => { e.stopPropagation(); openNote(i.path); } },
        h("span", { text: note.title }), sec && sec !== note.title ? h("span", { class: "sec", text: sec }) : null);
    }
    if (where && i.parent) {
      const p = itemById(i.parent);
      if (p) sub.push(h("span", { text: `under “${p.text.replace(/\s#\S+/g, "")}”` }));
    }
    if (i.status === "/") sub.push(h("span", { class: "field" }, "In progress"));
    if (i.fields && i.fields.recurrence) sub.push(h("span", { class: "field", title: "Repeats" }, icon("repeat", "sm"), i.fields.recurrence));
    for (const [k, v] of Object.entries(i.fields || {})) {
      if (["due", "scheduled", "start", "priority", "recurrence", "created"].includes(k)) continue;
      if (k === "done" || k === "cancelled") { if (!where) sub.push(h("span", { class: "field" }, h("span", { class: "k", text: k }), h("span", { class: "mono", text: v }))); continue; }
      sub.push(h("span", { class: "field" }, h("span", { class: "k", text: k }), v));
    }
    row.append(...[
      checkbox(i, row),
      h("div", { class: "body" }, h("div", { class: "text" }, inlineText(i)), sub.length ? h("div", { class: "sub" }, sub) : null),
      whereEl,
      h("div", { class: "meta" }, prioIcon(i), dateCell(i, group)),
    ].filter(Boolean));
    if (!where) row.classList.add("bare");
    row.addEventListener("click", () => {
      if (S.view === "notes") { S.zone = "note"; S.sel.task = Number(row.dataset.trow); paintSel(); }
      else { S.sel[S.view] = Number(row.dataset.row); paintSel(); }
    });
    row.addEventListener("dblclick", () => openNote(i.path));
    return row;
  }

  function emptyState(glyph, title, text, ...actions) {
    return h("div", { class: "empty" }, icon(glyph, "glyph"), h("h2", { text: title }), h("p", { text }), actions.length ? h("div", {}, actions) : null);
  }

  function viewHead(title, sub, ...right) {
    return h("header", { class: "view-head" }, h("div", { class: "grow" }, h("h1", { text: title }), sub), right);
  }
  const hints = (...pairs) => h("div", { class: "hints" }, pairs.map(([k, t]) => h("span", {}, kbd(...k), t)));

  // ---------- toasts ----------
  function toast({ kind = "ok", glyph = "check", title, detail, actions = [], timeout = 6000 }) {
    const box = $("#toasts");
    const t = h("div", { class: "toast " + kind, role: kind === "warn" ? "alert" : "status" });
    const close = () => { t.classList.add("out"); setTimeout(() => t.remove(), 200); };
    t.append(icon(glyph), h("div", {}, h("div", { class: "t", text: title }), detail ? h("div", { class: "d" }, detail) : null),
      h("div", { class: "acts" },
        actions.map((a) => h("button", { class: "btn ghost", type: "button", onclick: () => { close(); a.run(); } }, a.glyph ? icon(a.glyph, "sm") : null, a.label, a.key ? kbd(a.key) : null)),
        h("button", { class: "x", type: "button", "aria-label": "Dismiss", onclick: close }, icon("x", "sm"))));
    if (kind === "ok") $$(".toast.ok", box).forEach((o) => o.remove());
    box.append(t);
    if (timeout) setTimeout(close, timeout);
    return t;
  }

  // ---------- edits (the `edit` command) ----------
  const newRev = () => Math.floor(Math.random() * 2 ** 52).toString(16).padStart(16, "0");
  function tick(i, row) {
    if (S.mode !== "normal") return;
    const note = noteAt(i.path);
    if (i.fields && i.fields.recurrence && !i.done) {
      row && row.classList.remove("shake"), row && void row.offsetWidth, row && row.classList.add("shake");
      toast({ kind: "warn", glyph: "repeat", timeout: 9000, title: "Not ticked: this task repeats",
        detail: `“${i.text}” repeats ${i.fields.recurrence}. lode doesn't tick recurring tasks yet, since the next one has to be written too. Tick it in Obsidian.`,
        actions: [{ label: "Open in Obsidian", key: "o", glyph: "out", run: () => openOut(i.path, "obsidian") }] });
      return;
    }
    if (S.refuseNext) {
      S.refuseNext = false;
      paintMock();
      // What the watcher would do: another program saved the note, lode read it again.
      if (i.text === "Pack the gas masks #trip") i.text = "Pack the gas masks and spare filters #trip";
      i.rev = newRev();
      note.rev = newRev();
      render();
      const again = $(`[data-id="${i.id}"]`);
      if (again) { again.classList.add("flash", "shake"); }
      toast({ kind: "warn", glyph: "alert", timeout: 0, title: `Not ticked: “${note.title}” changed since lode read it`,
        detail: h("span", {}, "Another program saved ", h("span", { class: "mono", text: i.path }),
          ", so lode wrote nothing. The row now shows the note as it is; tick it again if you still mean to."),
        actions: [{ label: "Show note", run: () => openNote(i.path) }] });
      return;
    }
    const before = structuredClone(i);
    const st = statusOf(i.status) || statusOf(" ");
    const next = statusOf(st.next);
    i.status = next.symbol;
    i.done = next.done;
    i.fields = i.fields || {};
    if (next.done && SETTINGS.done_date) i.fields.done = TODAY; else delete i.fields.done;
    i.fields = Object.fromEntries(Object.entries(i.fields).sort());
    i.rev = newRev();
    note.rev = newRev();
    S.undo = { id: i.id, before };
    const leaves = S.view === "agenda" && i.done;
    const say = () => toast({
      title: i.done ? "Ticked" : "Unticked",
      detail: h("span", {}, `“${i.text}”`, i.done && SETTINGS.done_date ? h("span", {}, " · wrote ", h("span", { class: "mono", text: `✅ ${TODAY}` })) : null,
        " in ", h("span", { class: "mono", text: i.path })),
      actions: [{ label: "Undo", key: "u", glyph: "undo", run: undo }],
    });
    if (leaves && row) {
      row.classList.add("ticking");
      setTimeout(() => {
        const hgt = row.offsetHeight;
        row.animate([{ height: hgt + "px", opacity: 1 }, { height: "0px", opacity: 0, paddingTop: "0px", paddingBottom: "0px", marginTop: "0px" }],
          { duration: 240, easing: "ease", fill: "forwards" });
        // A timer, not onfinish: a window that isn't drawing never finishes an animation.
        setTimeout(render, 250);
      }, 420);
      say();
    } else {
      render();
      say();
    }
  }
  function undo() {
    if (!S.undo) return;
    const i = itemById(S.undo.id);
    if (!i) return;
    Object.assign(i, S.undo.before);
    if (!S.undo.before.fields) delete i.fields;
    i.rev = newRev();
    S.undo = null;
    render();
    const r = $(`[data-id="${i.id}"]`);
    if (r) r.classList.add("flash");
    toast({ glyph: "undo", title: "Put back", detail: h("span", {}, `“${i.text}” is ${i.done ? "done" : "open"} again in `, h("span", { class: "mono", text: i.path })), timeout: 4000 });
  }
  function openOut(path, where) {
    const n = noteAt(path);
    if (!n) return;
    const url = where === "obsidian"
      ? `obsidian://open?vault=${encodeURIComponent(SAMPLE.workspace.name)}&file=${encodeURIComponent(path)}`
      : `$EDITOR ${SAMPLE.workspace.root}/${path}`;
    toast({ glyph: "out", title: where === "obsidian" ? `Opening “${n.title}” in Obsidian` : `Opening “${n.title}” in your editor`,
      detail: h("span", { class: "mono", text: url }), timeout: 3500 });
  }

  // ---------- navigation ----------
  function go(view, opts = {}) {
    S.view = view;
    if (!opts.keepBack) S.back = null;
    render();
    if (opts.focus) { const f = $(opts.focus); if (f) f.focus(); }
  }
  function openNote(path) {
    if (!noteAt(path)) return;
    const from = S.view !== "notes" ? S.view : S.back;
    S.notePath = path;
    S.zone = "list";
    const visible = noteRows().some((n) => n.path === path);
    if (!visible) S.search = "";
    S.sel.notes = noteRows().findIndex((n) => n.path === path);
    S.view = "notes";
    S.back = from;
    render();
    scrollSel();
  }
  function queryTag(tag) {
    S.q = { kind: "task", done: "any", tag, path: "", text: "", due_after: "", due_before: "" };
    S.sel.query = 0;
    go("query");
  }

  // ---------- agenda ----------
  const GROUPS = [
    ["overdue", "Overdue", () => "oldest first"],
    ["today", "Today", () => shortDate(TODAY)],
    ["week", "Next 7 days", () => `to ${shortDate(addDays(TODAY, 7))}`],
    ["later", "Later", () => ""],
    ["none", "No date", () => ""],
  ];
  function agendaGroups() {
    const g = { overdue: [], today: [], week: [], later: [], none: [] };
    for (const i of allItems()) {
      if (i.kind !== "task" || i.done) continue;
      const d = dateOf(i);
      if (!d) { g.none.push(i); continue; }
      const n = days(TODAY, d);
      (n < 0 ? g.overdue : n === 0 ? g.today : n <= 7 ? g.week : g.later).push(i);
    }
    const byDate = (a, b) => dateOf(a).localeCompare(dateOf(b)) || prioRank(a) - prioRank(b);
    g.overdue.sort(byDate); g.week.sort(byDate); g.later.sort(byDate);
    g.today.sort((a, b) => prioRank(a) - prioRank(b));
    g.none.sort((a, b) => prioRank(a) - prioRank(b) || a.path.localeCompare(b.path) || a.line - b.line);
    return g;
  }
  function renderAgenda(main) {
    const g = agendaGroups();
    const open = Object.values(g).reduce((s, a) => s + a.length, 0);
    const pill = (cls, n, label, target) => h("button", { class: "pill " + cls, type: "button",
      onclick: () => { const el = $("#g-" + target); if (el) el.scrollIntoView({ block: "start", behavior: "smooth" }); } }, h("b", { text: n }), label);
    main.append(viewHead("Agenda", h("div", { class: "sub", text: longDate(TODAY) }),
      hints([["j", "k"], "move"], [["x"], "tick"], [["Enter"], "open note"], [["?"], "all keys"])));
    if (S.mode === "empty") {
      main.append(h("div", { class: "scroll" }, emptyWorkspace()));
      return;
    }
    const head = $(".view-head", main);
    const pills = h("div", { class: "summary" },
      g.overdue.length ? pill("overdue", g.overdue.length, "overdue", "overdue") : null,
      pill("", g.today.length, "today", "today"),
      pill("", g.week.length, "in the next 7 days", "week"),
      pill("", open, "open in all", "none"));
    $(".grow", head).append(pills);
    const body = h("div", { class: "agenda" });
    S.rows = [];
    if (!open) {
      body.append(emptyState("check", "Nothing open", "Every task in this workspace is done or cancelled. New tasks show up here as soon as you write them: a line like “- [ ] Call the observatory 📅 2026-12-12” in any note."));
    }
    for (const [key, label, range] of GROUPS) {
      const list = g[key];
      if (!list.length) continue;
      const ul = h("ul", { class: "rows" });
      for (const i of list) { ul.append(taskRow(i, { index: S.rows.length, group: key })); S.rows.push(i); }
      body.append(h("section", { class: "group " + key, id: "g-" + key, "aria-label": label },
        h("div", { class: "group-head" }, h("h2", { text: label }), h("span", { class: "n", text: list.length }), h("span", { class: "range", text: range() })), ul));
    }
    main.append(h("div", { class: "scroll" }, body));
  }

  function emptyWorkspace() {
    return emptyState("inbox", "No notes in this folder yet",
      "lode reads every .md file in ~/Notes/empty and its subfolders (hidden folders like .obsidian are skipped). Write a note in Obsidian or any editor and it shows up here at once.",
      h("button", { class: "btn", type: "button", onclick: showFirstRun }, icon("folder", "sm"), "Choose another folder"));
  }

  // ---------- notes ----------
  function noteRows() {
    const words = fold(S.search).split(/\s+/).filter(Boolean);
    return notes().filter((n) => {
      const hay = fold([n.path, ...(n.aliases || []), ...(n.tags || []).map((t) => "#" + t)].join(" "));
      return words.every((w) => hay.includes(w));
    });
  }
  function highlight(text, query) {
    const w = fold(query.trim().split(/\s+/)[0] || "");
    const at = w ? fold(text).indexOf(w) : -1;
    if (at < 0 || fold(text).length !== text.length) return [text];
    return [text.slice(0, at), h("mark", { text: text.slice(at, at + w.length) }), text.slice(at + w.length)];
  }
  function renderNotes(main) {
    const rows = noteRows();
    const nFolders = folders().length;
    main.append(viewHead("Notes", h("div", { class: "sub", text: S.mode === "empty" ? "No notes" : `${plural(notes().length, "note")} in ${plural(nFolders, "folder")}` }),
      hints([["/"], "search"], [["j", "k"], "move"], [["Enter"], "tasks"], [["o"], "Obsidian"], [["e"], "editor"])));
    if (S.mode === "empty") { main.append(h("div", { class: "scroll" }, emptyWorkspace())); return; }
    if (S.sel.notes >= rows.length) S.sel.notes = Math.max(0, rows.length - 1);
    if (!S.notePath || !rows.some((r) => r.path === S.notePath)) S.notePath = rows[S.sel.notes] ? rows[S.sel.notes].path : null;
    const input = h("input", { class: "input", id: "search", type: "search", placeholder: "Search titles, paths, tags", value: S.search,
      "aria-label": "Search notes", spellcheck: "false" });
    input.addEventListener("input", () => { S.search = input.value; S.sel.notes = 0; S.notePath = null; renderNotesBody(); });
    const list = h("div", { class: "notes-list" },
      h("div", { class: "search" }, icon("search", "sm"), input, S.search ? null : kbd("/")),
      h("div", { class: "list-meta", id: "list-meta" }),
      h("ul", { class: "nrows", id: "nrows", "aria-label": "Notes" }));
    const wrap = h("div", { class: "notes" + (S.notePath ? " has-note" : ""), id: "notes" }, list, h("section", { class: "note", id: "note", "aria-label": "Note" }));
    main.append(wrap);
    renderNotesBody();
  }
  function renderNotesBody() {
    const rows = noteRows();
    if (S.sel.notes >= rows.length) S.sel.notes = Math.max(0, rows.length - 1);
    if (!S.notePath || !rows.some((r) => r.path === S.notePath)) S.notePath = rows[S.sel.notes] ? rows[S.sel.notes].path : null;
    const ul = $("#nrows");
    ul.replaceChildren();
    $("#list-meta").replaceChildren(h("span", { text: S.search ? `${rows.length} of ${notes().length}` : "By folder" }),
      ...(S.search ? [h("span", {}, kbd("Esc"), " clear")] : []));
    S.rows = rows;
    let lastFolder = null;
    rows.forEach((n, idx) => {
      const f = folderOf(n.path);
      if (f !== lastFolder && !S.search) {
        ul.append(h("li", { class: "folder-label", "aria-hidden": "true" }, icon("folder", "sm"), f || "Top level"));
        lastFolder = f;
      }
      const open = (n.items || []).filter((i) => i.kind === "task" && !i.done).length;
      const li = h("li", { class: "nrow", data: { row: idx }, onclick: () => { S.sel.notes = idx; S.notePath = n.path; S.zone = "list"; renderNotesBody(); } },
        h("span", { class: "title" }, highlight(n.title, S.search)),
        h("span", { class: "open", title: plural(open, "open task") }, open ? open + " open" : ""),
        h("span", { class: "where" }, S.search && f ? h("span", { class: "mono", text: f + "/" }) : null,
          h("span", { class: "tags", text: (n.tags || []).map((t) => "#" + t).join("  ") })));
      ul.append(li);
    });
    if (!rows.length) {
      ul.append(h("li", {}, emptyState("search", "No notes match", `Nothing in the titles, paths, aliases or tags holds “${S.search}”. The search ignores case and accents.`,
        h("button", { class: "btn", type: "button", onclick: () => { S.search = ""; $("#search").value = ""; renderNotesBody(); $("#search").focus(); } }, "Clear the search"))));
    }
    $("#notes").classList.toggle("has-note", !!S.notePath);
    renderNotePage();
    paintSel();
  }
  function renderNotePage() {
    const pane = $("#note");
    pane.replaceChildren();
    const n = S.notePath && noteAt(S.notePath);
    if (!n) { pane.append(h("p", { class: "pick", text: "Pick a note on the left, or move with j and k." })); return; }
    const items = n.items || [];
    const tasks = items.filter((i) => i.kind === "task");
    const heads = items.filter((i) => i.kind === "heading");
    const lis = items.filter((i) => i.kind === "listitem");
    const backTo = S.back;
    const head = h("div", { class: "note-head" },
      h("div", { class: "grow" },
        backTo ? h("button", { class: "back", type: "button", onclick: () => go(backTo) }, icon("back", "sm"), `Back to ${backTo === "agenda" ? "Agenda" : "Query"}`, kbd("Esc")) : null,
        h("h1", { text: n.title }),
        h("div", { class: "path mono", text: n.path }),
        n.aliases && n.aliases.length ? h("div", { class: "aliases", text: "Also called " + n.aliases.join(", ") }) : null),
      h("div", { class: "acts" },
        h("button", { class: "btn", type: "button", onclick: () => openOut(n.path, "obsidian") }, icon("out", "sm"), "Open in Obsidian", kbd("o")),
        h("button", { class: "btn", type: "button", onclick: () => openOut(n.path, "editor") }, icon("edit", "sm"), "Open in editor", kbd("e"))));

    const left = h("div", { class: "main-col" });
    const props = Object.entries(n.properties || {}).filter(([k]) => k !== "tags" && k !== "aliases");
    if (props.length || (n.tags || []).length) {
      const tb = h("table", { class: "props" });
      if ((n.tags || []).length) tb.append(h("tr", {}, h("th", { text: "tags" }), h("td", {}, n.tags.map(tagChip))));
      for (const [k, v] of props) {
        const cell = v == null || v === "" ? h("span", { class: "muted", text: "empty" })
          : Array.isArray(v) ? v.map((x) => h("span", { class: "chip", text: String(x) }))
          : typeof v === "number" ? h("span", { class: "mono", text: String(v) })
          : typeof v === "object" ? h("span", { class: "mono", text: JSON.stringify(v) }) : String(v);
        tb.append(h("tr", {}, h("th", { text: k }), h("td", {}, cell)));
      }
      left.append(h("section", { class: "sect" }, h("h3", {}, "Properties"), tb));
    }
    if (tasks.length) {
      const open = tasks.filter((i) => !i.done).length;
      const ul = h("ul", { class: "rows" });
      let sec;
      tasks.forEach((i, idx) => {
        if (i.section !== sec) {
          sec = i.section;
          const st = sectionText(i);
          if (st) ul.append(h("li", { class: "sec-label", "aria-hidden": "true", text: st }));
        }
        ul.append(taskRow(i, { where: false, index: idx, attr: "trow" }));
      });
      left.append(h("section", { class: "sect" }, h("h3", {}, "Tasks", h("span", { class: "n", text: `${open} open · ${tasks.length - open} done` })), ul));
    }
    if (!tasks.length) left.append(h("section", { class: "sect" }, h("h3", {}, "Tasks"), h("p", { class: "muted", text: "No tasks in this note." })));
    if (lis.length) {
      left.append(h("section", { class: "sect" }, h("h3", {}, "List items", h("span", { class: "n", text: lis.length })),
        h("ul", { class: "plain" }, lis.map((i) => h("li", {}, inlineText(i))))));
    }


    const right = h("div", { class: "side-col" });
    if (heads.length) {
      const minL = Math.min(...heads.map((x) => x.level));
      right.append(h("section", { class: "sect" }, h("h3", {}, "Outline"),
        h("ul", { class: "outline" }, heads.map((x) => h("li", { class: "l" + (x.level - minL + 1) },
          h("button", { type: "button", title: `Open in editor at line ${x.line + 1}`, onclick: () => openOut(n.path, "editor") },
            h("span", { class: "lvl", text: "H" + x.level }), h("span", { text: x.text }), h("span", { class: "ln", text: "line " + (x.line + 1) })))))));
    }
    const seen = new Set();
    const out = (n.links || []).filter((l) => { const k = l.target + "|" + (l.subpath || ""); if (seen.has(k)) return false; seen.add(k); return true; });
    right.append(h("section", { class: "sect" }, h("h3", {}, icon("fwd", "sm"), "Links", h("span", { class: "n", text: out.length })),
      out.length ? h("ul", { class: "links" }, out.map((l) => h("li", {},
        l.embed ? h("span", { class: "kind", title: "Embedded" }, icon("embed", "sm")) : null,
        l.resolved ? h("button", { class: "wikilink", type: "button", title: l.resolved, text: l.display || l.target, onclick: () => openNote(l.resolved) })
          : h("span", { class: "unres", title: "No note by this name yet", text: l.target }),
        !l.resolved ? h("span", { class: "kind", text: "no note yet" }) : null,
        h("span", { class: "ln", text: "line " + (l.line + 1) }))))
        : h("p", { class: "muted", text: "This note links to nothing." })));
    const back = backlinks(n.path);
    right.append(h("section", { class: "sect" }, h("h3", {}, icon("back", "sm"), "Backlinks", h("span", { class: "n", text: back.length })),
      back.length ? h("ul", { class: "links" }, back.map(([p, l]) => h("li", {},
        h("button", { class: "wikilink", type: "button", title: p, text: noteAt(p).title, onclick: () => openNote(p) }),
        h("span", { class: "ln", text: "line " + (l.line + 1) }))))
        : h("p", { class: "muted", text: "No note links here yet." })));

    pane.append(head, h("div", { class: "note-body" }, left, right));
  }

  // ---------- query ----------
  function renderQuery(main) {
    main.append(viewHead("Query", h("div", { class: "sub", text: "Find items across the workspace and count them. Every condition must hold." }),
      hints([["/"], "text"], [["j", "k"], "move"], [["x"], "tick"], [["Enter"], "open note"])));
    if (S.mode === "empty") { main.append(h("div", { class: "scroll" }, emptyWorkspace())); return; }
    const body = h("div", { class: "query" });
    const set = (patch) => { Object.assign(S.q, patch); S.sel.query = 0; renderQueryBody(); };
    const presets = [
      ["Open tasks", { kind: "task", done: "open" }],
      ["Overdue", { kind: "task", done: "open", due_before: addDays(TODAY, -1) }],
      ["Due this week", { kind: "task", done: "open", due_after: TODAY, due_before: addDays(TODAY, 7) }],
      ["Done", { kind: "task", done: "done" }],
      ["#trip", { kind: "task", done: "any", tag: "trip" }],
      ["Headings in Volcanoes", { kind: "heading", done: "any", path: "Volcanoes" }],
    ];
    body.append(h("div", { class: "presets" }, "Start from:",
      presets.map(([label, q]) => h("button", { type: "button", text: label,
        onclick: () => set({ kind: "", done: "any", tag: "", path: "", text: "", due_after: "", due_before: "", ...q }) }))));
    const seg = (key, opts) => h("div", { class: "seg", role: "group" }, opts.map(([v, label]) =>
      h("button", { type: "button", "aria-pressed": String(S.q[key] === v), text: label, data: { seg: key, v }, onclick: () => set({ [key]: v }) })));
    const select = (key, opts, all) => {
      const s = h("select", { "aria-label": key }, h("option", { value: "", text: all }), opts.map(([v, label]) => h("option", { value: v, text: label })));
      s.value = S.q[key];
      s.addEventListener("change", () => set({ [key]: s.value }));
      return s;
    };
    const text = h("input", { id: "q-text", type: "search", placeholder: "Words in the item, accents ignored", value: S.q.text, spellcheck: "false" });
    text.addEventListener("input", () => { S.q.text = text.value; S.sel.query = 0; renderQueryBody(); });
    const date = (key) => {
      const d = h("input", { class: "mono", type: "text", value: S.q[key], "aria-label": key, placeholder: "YYYY-MM-DD", inputmode: "numeric", maxlength: "10", spellcheck: "false" });
      d.addEventListener("change", () => {
        const v = d.value.trim();
        const ok = !v || (/^\d{4}-\d{2}-\d{2}$/.test(v) && !isNaN(day(v)));
        d.setAttribute("aria-invalid", String(!ok));
        if (ok) set({ [key]: v });
      });
      return d;
    };
    body.append(h("div", { class: "builder", id: "builder" },
      h("label", {}, "Kind", seg("kind", [["", "Any"], ["task", "Tasks"], ["heading", "Headings"], ["listitem", "List items"]])),
      h("label", {}, "Status", seg("done", [["any", "Any"], ["open", "Open"], ["done", "Done"]])),
      h("label", {}, "Tag", select("tag", allTags().map(([t, c]) => [t, `#${t} · ${plural(c, "note")}`]), "Any tag")),
      h("label", {}, "Folder", select("path", folders().map((f) => [f, f]), "Whole workspace")),
      h("label", { class: "wide" }, "Text", text),
      h("label", {}, "Due on or after", date("due_after")),
      h("label", {}, "Due on or before", date("due_before")),
      h("div", { class: "qfoot" }, h("span", { class: "qjson mono", id: "qjson" }),
        h("button", { class: "btn ghost", type: "button", title: "Copy this query as JSON, for the CLI or a script",
          onclick: () => toast({ glyph: "copy", title: "Copied the query as JSON", detail: h("span", { class: "mono", text: JSON.stringify(wireQuery()) }), timeout: 3000 }) }, icon("copy", "sm"), "Copy JSON"),
        h("button", { class: "btn ghost", type: "button", onclick: () => set({ kind: "task", done: "open", tag: "", path: "", text: "", due_after: "", due_before: "" }) }, "Reset"))));
    body.append(h("div", { id: "qout" }));
    main.append(h("div", { class: "scroll" }, body));
    renderQueryBody();
  }
  function renderQueryBody() {
    const q = wireQuery();
    // what changed in the builder (segments)
    $$("[data-seg]").forEach((b) => b.setAttribute("aria-pressed", String(S.q[b.dataset.seg] === b.dataset.v)));
    const js = $("#qjson");
    js.replaceChildren(...Object.entries(q).flatMap(([k, v], idx) => [idx ? ", " : "", h("span", { class: "k", text: k + ": " }), JSON.stringify(v)]));
    if (!Object.keys(q).length) js.textContent = "{} every item";
    js.title = JSON.stringify(q);
    let res = runQuery(q);
    const { key, dir } = S.sort;
    const cmp = {
      text: (a, b) => fold(a.text).localeCompare(fold(b.text)),
      note: (a, b) => a.path.localeCompare(b.path) || a.line - b.line,
      due: (a, b) => (dateOf(a) || "9999").localeCompare(dateOf(b) || "9999") || prioRank(a) - prioRank(b),
      prio: (a, b) => prioRank(a) - prioRank(b),
    }[key];
    res = res.slice().sort((a, b) => dir * cmp(a, b));
    S.rows = res;
    const out = $("#qout");
    out.replaceChildren();

    // counts
    const isTasks = res.length && res.every((i) => i.kind === "task");
    const seg = isTasks
      ? [["Open", "s-open", res.filter((i) => !i.done && i.status !== "/").length], ["In progress", "s-prog", res.filter((i) => i.status === "/").length],
        ["Done", "s-done", res.filter((i) => i.done && i.status !== "-").length], ["Cancelled", "s-canc", res.filter((i) => i.status === "-").length]]
      : [["Headings", "s-open", res.filter((i) => i.kind === "heading").length], ["Tasks", "s-done", res.filter((i) => i.kind === "task").length],
        ["List items", "s-prog", res.filter((i) => i.kind === "listitem").length]];
    const total = res.length || 1;
    const split = h("div", { class: "split", role: "img", "aria-label": seg.map(([l, , n]) => `${n} ${l}`).join(", ") });
    for (const [, cls, n] of seg) if (n) { const s = h("span", { class: cls }); s.style.setProperty("width", (100 * n) / total + "%"); split.append(s); }
    const legend = h("div", { class: "legend" }, seg.filter(([, , n]) => n).map(([l, cls, n]) => h("span", {}, h("i", { class: cls }), h("b", { text: n }), l)));
    const count = (keyOf) => { const m = new Map(); for (const i of res) for (const k of keyOf(i)) m.set(k, (m.get(k) || 0) + 1); return [...m].sort((a, b) => b[1] - a[1] || a[0].localeCompare(b[0])); };
    const bars = (rows, onPick, label) => {
      if (!rows.length) return h("p", { class: "muted", text: "None" });
      const max = rows[0][1];
      const shown = rows.slice(0, 6);
      return h("div", {}, h("ul", { class: "bars" }, shown.map(([k, n]) => {
        const fill = h("span", { class: "fill" });
        fill.style.setProperty("width", Math.max(4, (100 * n) / max) + "%");
        return h("li", {}, h("button", { type: "button", title: `Only ${label(k)}`, onclick: () => onPick(k) },
          h("span", { class: "lab" + (k === "(no tag)" ? " none" : ""), text: label(k) }), h("span", { class: "track" }, fill), h("span", { class: "v", text: n })));
      })), rows.length > 6 ? h("p", { class: "more", text: `and ${rows.length - 6} more` }) : null);
    };
    // The item's own tags: counting its note's too would count one tag of a note once per item.
    const byTag = count((i) => (i.tags && i.tags.length ? i.tags : ["(no tag)"]));
    const byNote = count((i) => [i.path]);
    const kindWord = S.q.kind === "task" ? "task" : S.q.kind === "heading" ? "heading" : S.q.kind === "listitem" ? "list item" : "item";
    if (res.length) out.append(h("div", { class: "metrics" },
      h("div", { class: "card" }, h("h3", { text: "Matching" }),
        h("div", { class: "big" }, String(res.length), h("small", { text: plural(res.length, kindWord).replace(/^\d+ /, "") + ` in ${plural(byNote.length, "note")}` })),
        res.length ? [split, legend] : null,
        isTasks ? dueLine(res) : null),
      h("div", { class: "card" }, h("h3", { text: "By tag" }), bars(byTag, (t) => { if (t !== "(no tag)") { S.q.tag = t; renderQuery2(); } }, (t) => (t === "(no tag)" ? t : "#" + t))),
      h("div", { class: "card" }, h("h3", { text: "By note" }), bars(byNote, (p) => { S.q.path = folderOf(p) || p; renderQuery2(); }, (p) => noteAt(p).title))));

    out.append(h("div", { class: "results-head" }, h("h2", { text: "Items" }), h("span", { class: "muted", text: res.length ? `${res.length}, sorted by ${{ text: "text", note: "note", due: "date", prio: "priority" }[key]}` : "" })));
    if (!res.length) {
      const conds = Object.entries(q).filter(([k]) => k !== "kind");
      out.append(h("div", { class: "table-wrap" }, emptyState("search", "No items match",
        conds.length ? "Every condition must hold. Take one off:" : "This workspace has no items of this kind.",
        h("div", { class: "conds" }, conds.map(([k, v]) => h("button", { class: "chip", type: "button", title: "Remove this condition",
          onclick: () => { S.q[k] = k === "done" ? "any" : ""; renderQuery2(); } }, `${k}: ${v}  ×`))),
        h("button", { class: "btn", type: "button", onclick: () => { Object.assign(S.q, { kind: "task", done: "any", tag: "", path: "", text: "", due_after: "", due_before: "" }); renderQuery2(); } }, "Clear every condition"))));
      paintSel();
      return;
    }
    const th = (k, label, cls) => {
      const sorted = S.sort.key === k;
      return h("th", { class: cls, "aria-sort": sorted ? (S.sort.dir > 0 ? "ascending" : "descending") : null },
        h("button", { type: "button", onclick: () => { S.sort = { key: k, dir: sorted ? -S.sort.dir : 1 }; renderQueryBody(); } }, label, sorted ? icon("sort", "sm") : null));
    };
    // A Kind column only when the query mixes kinds.
    const mixed = !S.q.kind;
    const table = h("table", { class: "results" },
      h("colgroup", {}, h("col", { class: "col-c" }), h("col", {}), h("col", { class: "col-note" }), h("col", { class: "col-due" }), h("col", { class: "col-p" }), mixed ? h("col", { class: "col-kind" }) : null),
      h("thead", {}, h("tr", {}, h("th", { class: "c", "aria-label": "Status" }), th("text", "Text"), th("note", "Note"), th("due", "Date"), th("prio", "Priority"), mixed ? h("th", { class: "k" }, h("button", { type: "button", disabled: true }, "Kind")) : null)));
    const tb = h("tbody");
    res.forEach((i, idx) => {
      const tr = h("tr", { data: { row: idx, id: i.id }, onclick: () => { S.sel.query = idx; paintSel(); }, ondblclick: () => openNote(i.path) },
        h("td", { class: "c" }, i.kind === "task" ? checkbox(i, null) : h("span", { class: "kindtag", text: i.kind === "heading" ? "H" + i.level : "•" })),
        h("td", { class: "t-text" + (i.done ? " done-text" : "") }, inlineText(i)),
        h("td", { class: "t-note" }, h("button", { class: "notelink", type: "button", title: i.path, onclick: (e) => { e.stopPropagation(); openNote(i.path); } }, h("span", { text: noteAt(i.path).title }))),
        h("td", {}, dateCell(i)),
        h("td", {}, i.fields && i.fields.priority ? h("span", { class: "field" }, prioIcon(i), i.fields.priority) : null),
        mixed ? h("td", { class: "k" }, h("span", { class: "kindtag", text: i.kind })) : null);
      tb.append(tr);
    });
    table.append(tb);
    out.append(h("div", { class: "table-wrap" }, table));
    paintSel();
  }
  function dueLine(res) {
    const open = res.filter((i) => !i.done);
    const c = { overdue: 0, today: 0, week: 0, later: 0, none: 0 };
    for (const i of open) { const d = dateOf(i); if (!d) c.none++; else { const n = days(TODAY, d); c[n < 0 ? "overdue" : n === 0 ? "today" : n <= 7 ? "week" : "later"]++; } }
    if (!open.length) return null;
    return h("div", { class: "dueline" }, [["overdue", "overdue"], ["today", "today"], ["week", "next 7 days"], ["later", "later"], ["none", "no date"]]
      .map(([k, l]) => h("span", { class: k === "overdue" && c[k] ? "late" : "" }, h("b", { text: c[k] }), l)));
  }
  // A change made from a count or the empty state also changes the builder's controls.
  function renderQuery2() { S.sel.query = 0; render(); }

  // ---------- selection, keys ----------
  function paintSel() {
    if (S.view === "notes") {
      $$("#nrows [data-row]").forEach((r) => r.classList.toggle("selected", Number(r.dataset.row) === S.sel.notes));
      $$("#note [data-trow]").forEach((r) => r.classList.toggle("selected", S.zone === "note" && Number(r.dataset.trow) === S.sel.task));
      return;
    }
    $$("#main [data-row]").forEach((r) => r.classList.toggle("selected", Number(r.dataset.row) === S.sel[S.view]));
  }
  function scrollSel() {
    const el = S.view === "notes" ? $(S.zone === "note" ? "#note [data-trow].selected" : "#nrows .selected") : $("#main [data-row].selected");
    if (el) el.scrollIntoView({ block: "nearest" });
  }
  function currentTasks() { const n = noteAt(S.notePath); return n ? (n.items || []).filter((i) => i.kind === "task") : []; }
  function move(d) {
    if (S.view === "notes") {
      if (S.zone === "note") {
        const n = currentTasks().length;
        if (n) S.sel.task = Math.min(n - 1, Math.max(0, S.sel.task + d));
        paintSel();
      } else {
        const rows = noteRows();
        if (!rows.length) return;
        S.sel.notes = Math.min(rows.length - 1, Math.max(0, S.sel.notes + d));
        S.notePath = rows[S.sel.notes].path;
        renderNotesBody();
      }
    } else {
      const n = (S.rows || []).length;
      if (n) S.sel[S.view] = Math.min(n - 1, Math.max(0, S.sel[S.view] + d));
      paintSel();
    }
    scrollSel();
  }
  function selectedItem() {
    if (S.view === "notes") return S.zone === "note" ? currentTasks()[S.sel.task] : null;
    return (S.rows || [])[S.sel[S.view]];
  }
  function selectedPath() {
    if (S.view === "notes") return S.notePath;
    const i = selectedItem();
    return i && i.path;
  }

  let gTimer = null;
  function gPending(on) {
    clearTimeout(gTimer);
    $("#gpending").hidden = !on;
    if (on) gTimer = setTimeout(() => gPending(false), 1500);
  }
  document.addEventListener("keydown", (e) => {
    if (e.ctrlKey || e.metaKey || e.altKey) return;
    if (!$("#keys").hidden) { if (e.key === "Escape" || e.key === "?") { $("#keys").hidden = true; e.preventDefault(); } return; }
    if (S.mode === "firstrun") return;
    const t = e.target;
    if (t.matches && t.matches("input, select, textarea")) {
      if (e.key === "Escape") {
        if (t.id === "search" && t.value) { t.value = ""; S.search = ""; renderNotesBody(); }
        else t.blur();
        e.preventDefault();
      } else if (t.id === "search" && (e.key === "Enter" || e.key === "ArrowDown")) {
        t.blur(); e.preventDefault();
        if (e.key === "Enter") { S.zone = "note"; S.sel.task = 0; paintSel(); }
      }
      return;
    }
    if (!$("#gpending").hidden) {
      gPending(false);
      const v = { a: "agenda", n: "notes", q: "query" }[e.key];
      if (v) { go(v); e.preventDefault(); }
      return;
    }
    const k = e.key;
    if (k === "g") { gPending(true); return; }
    if (k === "?") { $("#keys").hidden = false; e.preventDefault(); return; }
    if (k === "/") {
      e.preventDefault();
      if (S.view === "query") { const f = $("#q-text"); if (f) f.focus(); }
      else go("notes", { focus: "#search" });
      return;
    }
    if (k === "j" || k === "ArrowDown") { move(1); e.preventDefault(); return; }
    if (k === "k" || k === "ArrowUp") { move(-1); e.preventDefault(); return; }
    if (k === "x" || k === " ") {
      const i = selectedItem();
      if (i && i.kind === "task") { tick(i, $(`[data-id="${i.id}"]`)); e.preventDefault(); }
      return;
    }
    if (k === "u") { undo(); return; }
    if (k === "o" || k === "e") { const p = selectedPath(); if (p) openOut(p, k === "o" ? "obsidian" : "editor"); return; }
    if (k === "Enter") {
      if (S.view === "notes") { if (S.zone === "list" && currentTasks().length) { S.zone = "note"; S.sel.task = 0; paintSel(); scrollSel(); } }
      else { const p = selectedPath(); if (p) openNote(p); }
      return;
    }
    if (k === "Escape") {
      $$(".toast.warn").forEach((x) => x.remove());
      if (S.view === "notes" && S.zone === "note") { S.zone = "list"; paintSel(); }
      else if (S.view === "notes" && S.back) go(S.back);
      $("#mock").open = false;
    }
  });

  // ---------- shell ----------
  function render() {
    $("#app").hidden = S.mode === "firstrun";
    $("#firstrun").hidden = S.mode !== "firstrun";
    if (S.mode === "firstrun") return;
    $("#ws-name").textContent = S.mode === "empty" ? "empty" : SAMPLE.workspace.name;
    $("#ws-path").textContent = S.mode === "empty" ? "~/Notes/empty" : SAMPLE.workspace.root;
    $$("#nav button").forEach((b) => b.setAttribute("aria-current", b.dataset.view === S.view ? "page" : "false"));
    const g = agendaGroups();
    const due = g.overdue.length + g.today.length;
    const c = $('[data-count="agenda"]');
    c.textContent = due ? String(due) : "";
    c.classList.toggle("alert", g.overdue.length > 0);
    c.title = `${g.overdue.length} overdue, ${g.today.length} today`;
    $('[data-count="notes"]').textContent = String(notes().length);
    const items = allItems();
    $("#watch-text").textContent = S.mode === "empty" ? "Watching · no notes" : `Watching · ${plural(notes().length, "note")}, ${plural(items.filter((i) => i.kind === "task").length, "task")}`;
    const main = $("#main");
    const scrollTop = ($(".scroll", main) || {}).scrollTop || 0;
    const same = main.dataset.view === S.view;
    main.replaceChildren();
    main.dataset.view = S.view;
    if (S.view === "agenda") renderAgenda(main);
    else if (S.view === "notes") renderNotes(main);
    else renderQuery(main);
    if (same && $(".scroll", main)) $(".scroll", main).scrollTop = scrollTop;
    if (S.rows && S.view !== "notes" && S.sel[S.view] >= S.rows.length) S.sel[S.view] = Math.max(0, S.rows.length - 1);
    paintSel();
  }

  function showFirstRun() {
    S.mode = "firstrun";
    $("#fr-err").replaceChildren();
    render();
    paintMock();
    setTimeout(() => $("#fr-path").focus(), 0);
  }
  $("#fr-form").addEventListener("submit", (e) => {
    e.preventDefault();
    const path = $("#fr-path").value.trim();
    const err = $("#fr-err");
    $("#fr-path").removeAttribute("aria-invalid");
    if (!path) { err.replaceChildren(icon("alert", "sm"), "Type a folder's path, or choose one."); return; }
    if (/example/.test(path)) { S.mode = "normal"; S.view = "agenda"; render(); paintMock(); return; }
    if (/empty\/?$/.test(path)) { S.mode = "empty"; S.view = "agenda"; render(); paintMock(); return; }
    err.replaceChildren(icon("alert", "sm"), `There's no folder at ${path}.`);
    $("#fr-path").setAttribute("aria-invalid", "true");
  });
  $("#fr-browse").addEventListener("click", () => { $("#fr-path").value = "~/Notes/example-workspace"; $("#fr-err").replaceChildren(); $("#fr-form button[type=submit]").focus(); });
  $("#fr-example").addEventListener("click", () => { S.mode = "normal"; S.view = "agenda"; render(); paintMock(); });
  $("#ws").addEventListener("click", () => { $("#fr-path").value = ""; showFirstRun(); });
  $$("#nav button").forEach((b) => b.addEventListener("click", () => go(b.dataset.view)));
  $("#keys-open").addEventListener("click", () => { $("#keys").hidden = false; });
  $("#keys-close").addEventListener("click", () => { $("#keys").hidden = true; });
  $("#keys").addEventListener("click", (e) => { if (e.target.id === "keys") $("#keys").hidden = true; });

  // ---------- mockup controls ----------
  function paintMock() {
    $$("[data-mock]").forEach((b) => b.setAttribute("aria-pressed", String(b.dataset.mock === "refuse" ? S.refuseNext : b.dataset.mock === S.mode)));
    $$("[data-theme-set]").forEach((b) => b.setAttribute("aria-pressed", String(b.dataset.themeSet === S.theme)));
  }
  $$("[data-mock]").forEach((b) => b.addEventListener("click", () => {
    const m = b.dataset.mock;
    if (m === "refuse") S.refuseNext = !S.refuseNext;
    else if (m === "firstrun") { $("#fr-path").value = ""; showFirstRun(); }
    else { S.mode = m; render(); }
    paintMock();
  }));
  $$("[data-theme-set]").forEach((b) => b.addEventListener("click", () => {
    S.theme = b.dataset.themeSet;
    if (S.theme === "auto") document.documentElement.removeAttribute("data-theme");
    else document.documentElement.dataset.theme = S.theme;
    paintMock();
  }));
  // Deep links for screenshots: #view=notes&note=Inbox/Field%20Season.md&mode=empty&theme=dark
  const hp = new URLSearchParams(location.hash.slice(1));
  if (hp.get("theme")) { S.theme = hp.get("theme"); document.documentElement.dataset.theme = S.theme; }
  if (hp.get("mode")) S.mode = hp.get("mode");
  if (hp.get("view")) S.view = hp.get("view");
  if (hp.get("refuse")) S.refuseNext = true;
  if (hp.get("search")) S.search = hp.get("search");
  if (hp.get("q")) Object.assign(S.q, JSON.parse(hp.get("q")));
  render();
  if (hp.get("note")) openNote(hp.get("note"));
  paintMock();
  // demo=ACTION plays one step, for screenshots: tick the first row, the refused tick, keys.
  const demo = hp.get("demo");
  const press = (key) => document.body.dispatchEvent(new KeyboardEvent("keydown", { key, bubbles: true }));
  if (demo === "tick") { press("j"); press("j"); press("x"); }
  if (demo === "refuse") { S.refuseNext = true; const i = S.rows.find((r) => r.text.startsWith("Pack")); S.sel.agenda = S.rows.indexOf(i); paintSel(); press("x"); }
  if (demo === "recurring") { const i = S.rows.find((r) => r.fields && r.fields.recurrence); S.sel.agenda = S.rows.indexOf(i); paintSel(); press("x"); }
  if (demo === "keys") press("?");
  if (demo === "g") press("g");
  if (demo === "enter") press("Enter");
  if (demo === "frerror") { $("#fr-path").value = "~/Notse"; $("#fr-form").requestSubmit(); }
})();
