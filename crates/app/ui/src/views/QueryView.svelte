<!--
  Query: items found by the conditions of the engine's `Query` (model.rs), counted, and listed.
  Presets start from a common query; the builder sets each condition, its pickers Bits UI Selects
  (never a native <select>, which ignores lode's theme), a day typed in Between only once the
  engine reads it as one (`api.readDay`), else its box says why; the bar under it shows the query
  as JSON and copies it, or as the `lode query` line that runs it. The cards count what was found, each bar
  a filter; the table lists it, sorted, its rows in the "query" zone the keys move through.
-->
<script>
  import { onDestroy } from "svelte";
  import { CANCELLED, FIRST_QUERY, app, cutShort, flashOf, openContextMenu, openFirstRun, openNote, refresh, selectRow, settleRewrite, showAllRows, someOf, tickTask, toast, followLink, queryTag } from "../lib/store.svelte.js";
  import { GROUPS, STATUS, addDays, dateCellOf, dateOf, folderOf, leftOut, partsOf, plain, plural, priorityOf, priorityRank, titleOf, today, weekStart, wireQuery } from "../lib/format.js";
  import * as api from "../lib/api.js";
  import Icon from "../lib/ui/Icon.svelte";
  import Kbd from "../lib/ui/Kbd.svelte";
  import Select from "../lib/ui/Select.svelte";

  const KINDS = {
    task: { one: "task", label: "Tasks", look: "s-done" },
    heading: { one: "heading", label: "Headings", look: "s-open" },
    listitem: { one: "list item", label: "List items", look: "s-prog" },
  };

  const SORTS = {
    text: { word: "text", cmp: (a, b) => a.text.localeCompare(b.text, undefined, { sensitivity: "base" }) },
    note: { word: "note", cmp: (a, b) => a.path.localeCompare(b.path) || a.line - b.line },
    due: { word: "date", cmp: (a, b) => (dateOf(a)?.iso ?? "9999").localeCompare(dateOf(b)?.iso ?? "9999") || priorityRank(a) - priorityRank(b) },
    prio: { word: "priority", cmp: (a, b) => priorityRank(a) - priorityRank(b) },
  };

  /** The Status buttons and the conditions each sets: a done task and a cancelled one are both no longer open. */
  const STATUSES = [
    ["Any", {}],
    ["Open", { done: false }],
    ["Done", { state: "done" }],
    ["Cancelled", { state: "cancelled" }],
  ];

  /** The date fields a range can be set on (`Query::dates`); `day` is `Item::day`. */
  const DATE_FIELDS = [
    ["due", "Due"],
    ["scheduled", "Scheduled"],
    ["start", "Start"],
    ["day", "Planned day"],
    ["done", "Done"],
    ["cancelled", "Cancelled"],
    ["created", "Created"],
  ];

  /** The ends of a date range (`DateRange`), each with how its box says it. */
  const ENDS = [
    ["after", "on or after"],
    ["before", "on or before"],
  ];

  const NO_TAG = "(no tag)";
  const TOP = "(top level)";

  // ---------- the conditions ----------

  /** The query the builder put in last; any other in `app.q` came from elsewhere (a #tag, Back). */
  let own;

  /** Puts in a new query: the table starts again at its top, with its first rows. */
  function replace(q) {
    app.q = { ...q };
    own = app.q;
    app.allRows.delete("query");
    app.sel.query = undefined;
    refresh();
  }

  /** Starts again from `q`: the days typed into the query before go with it. */
  function startFrom(q) {
    replace(q);
    begin();
  }

  /** Sets conditions; `undefined` or "" takes one off. */
  const set = (conditions) => replace({ ...$state.snapshot(app.q), ...conditions });

  const presets = $derived.by(() => {
    const now = today();
    return [
      ["Open tasks", FIRST_QUERY],
      ["Due this week", { kind: "task", done: false, dates: { due: { after: now, before: addDays(now, 7) } } }],
      ["Overdue", { ...FIRST_QUERY, started: now, dates: { day: { before: addDays(now, -1) } } }],
      ["High priority", { kind: "task", done: false, fields: { priority: "high" } }],
      ["Done this week", { kind: "task", state: "done", dates: { done: { after: weekStart(now), before: now } } }],
      ["Cancelled", CANCELLED],
      app.summary?.problem_tasks > 0 && ["Problems", { kind: "task", problems: true }],
      ["Headings", { kind: "heading" }],
      ["All items", {}],
    ].filter(Boolean);
  });

  /** A Select's options with the value in use kept among them, even when the summary no longer lists it. */
  function keeping(value, all, options) {
    const out = [{ value: "", label: all, muted: true }, ...options];
    if (value && !options.some((o) => o.value === value)) out.push({ value, label: value });
    return out;
  }

  const kindOptions = [{ value: "", label: "Any kind", muted: true }, ...Object.entries(KINDS).map(([value, k]) => ({ value, label: k.label }))];
  const folderOptions = $derived(keeping(app.q.path ?? "", "Whole mine", (app.summary?.folders ?? []).map((f) => ({ value: f, label: f, icon: "folder" }))));
  const tagOptions = $derived(keeping(app.q.tag ?? "", "Any tag", (app.summary?.tags ?? []).map(({ tag, notes }) => ({ value: tag, label: `#${tag} · ${plural(notes, "note")}` }))));
  const priorityOptions = [
    { value: "", label: "Any priority", muted: true },
    ...["highest", "high", "medium", "low", "lowest"].map((p) => ({ value: p, label: p[0].toUpperCase() + p.slice(1), icon: priorityOf({ fields: { priority: p } }).glyph })),
  ];
  const dateFieldOptions = DATE_FIELDS.map(([value, label]) => ({ value, label }));

  /** The field the date range is on: the one the query has a range on, else the one last picked. */
  let pickedField = $state("due");
  const dateField = $derived(Object.keys(app.q.dates ?? {}).find((f) => DATE_FIELDS.some(([d]) => d === f)) ?? pickedField);

  /** Moves the range to another field: the days typed stay. */
  function setDateField(field) {
    pickedField = field;
    const range = app.q.dates?.[dateField];
    if (!range || field === dateField) return;
    const { [dateField]: _, ...rest } = $state.snapshot(app.q.dates);
    set({ dates: { ...rest, [field]: $state.snapshot(range) } });
  }

  const setPriority = (v) => set({ fields: { ...$state.snapshot(app.q.fields), priority: v || undefined } });

  /** By end, the text typed in its box: shown there until the engine reads it as a day or the query is replaced. */
  let drafts = $state({});

  /** By end, why the engine refused the day typed. The query never holds it. */
  let refused = $state({});

  /** By end, how many days were typed: only the answer for the last is drawn or put in the query. */
  const asked = { after: 0, before: 0 };

  /** The query the builder's own changes start from: one a preset or Reset put in, or one from elsewhere (a #tag, Back). */
  let base;

  /** Starts the builder's changes from the query in `app.q`: what was typed into the one before goes with it. */
  function begin() {
    base = app.q;
    drafts = {};
    refused = {};
  }

  // A query put in from elsewhere (a #tag, Back, "Show cancelled") starts the builder again.
  $effect(() => {
    if (app.q !== own) begin();
  });

  let mounted = true;
  onDestroy(() => (mounted = false));

  /** Puts the day typed at `end` of the range in the query, once the engine reads it as one. The answer applies only
   * while it is the last asked at its end, in the query it was typed into, and the view is still there; else it is dropped. */
  async function setDay(end, typed) {
    const mine = ++asked[end];
    const from = base;
    const current = () => mounted && mine === asked[end] && from === base;
    let day;
    try {
      day = typed.trim() ? await api.readDay(typed.trim()) : undefined;
    } catch (error) {
      if (current()) refused[end] = api.problem(error);
      return;
    }
    if (!current()) return;
    drafts[end] = undefined;
    refused[end] = undefined;
    const dates = $state.snapshot(app.q.dates) ?? {};
    set({ dates: { ...dates, [dateField]: { ...dates[dateField], [end]: day } } });
  }

  let typing = 0;
  function typed(e) {
    app.q.text = e.currentTarget.value;
    clearTimeout(typing);
    typing = setTimeout(() => set({}), 160);
  }

  const status = (s) => app.q.done === s.done && app.q.state === s.state;

  // ---------- the query as words ----------

  const wire = $derived(wireQuery($state.snapshot(app.q)));
  const json = $derived(JSON.stringify(wire));
  /** Single-quoted for a POSIX shell. */
  const quote = (s) => `'${s.replaceAll("'", `'\\''`)}'`;
  const cli = $derived(`lode query ${quote(app.ws?.root ?? ".")} ${quote(json)}`);

  async function copy(text, what) {
    try {
      await navigator.clipboard.writeText(text);
      toast({ glyph: "copy", title: `Copied the query as ${what}`, detail: [{ mono: text }], timeout: 3000 });
    } catch {
      // The clipboard can refuse (no permission, window not focused): the words are shown to copy by hand.
      toast({ kind: "warn", glyph: "alert", title: "Couldn't copy the query", detail: [{ mono: text }] });
    }
  }

  // ---------- the counts ----------

  /** How many items have each key (an item may have several), most first. */
  function counts(found, keysOf) {
    const n = new Map();
    for (const item of found) for (const key of keysOf(item)) n.set(key, (n.get(key) ?? 0) + 1);
    return [...n].sort(([a, i], [b, j]) => j - i || a.localeCompare(b));
  }

  const found = $derived(app.found ?? []);
  const shares = $derived.by(() => {
    const parts = found.every((item) => item.kind === "task")
      ? Object.entries(STATUS).map(([state, s]) => ({ label: s.name, look: s.split, n: found.filter((i) => i.state === state).length }))
      : Object.entries(KINDS).map(([kind, k]) => ({ label: k.label, look: k.look, n: found.filter((i) => i.kind === kind).length }));
    return parts.filter((p) => p.n);
  });
  const notes = $derived(new Set(found.map((i) => i.path)).size);
  const one = $derived(KINDS[app.q.kind]?.one ?? "item");
  const byFolder = $derived(counts(found, (i) => [folderOf(i.path).replace(/\/$/, "") || TOP]));
  const byTag = $derived(counts(found, (i) => (i.tags?.length ? i.tags : [NO_TAG])));
  const tally = $derived(app.foundAgenda?.tally);

  // ---------- the table ----------

  const sorted = $derived.by(() => {
    const sort = SORTS[app.sort.key];
    return [...found].sort((a, b) => app.sort.dir * sort.cmp(a, b));
  });
  const shown = $derived(someOf("query", sorted));
  const mixed = $derived(!app.q.kind);

  function sortBy(key) {
    const on = app.sort.key === key;
    app.sort = { key, dir: on ? -app.sort.dir : 1 };
  }

  /** The conditions set, each with what takes it off: what "No items match" offers to drop. */
  const conditions = $derived.by(() => {
    const { kind, dates = {}, fields = {}, ...rest } = wire;
    return [
      ...Object.entries(rest).map(([k, v]) => [`${k}: ${v}`, { [k]: undefined }]),
      ...Object.entries(fields).map(([k, v]) => [`${k}: ${v}`, { fields: { ...app.q.fields, [k]: undefined } }]),
      ...Object.entries(dates).map(([f, r]) => [`${f}: ${r.after ?? ""}..${r.before ?? ""}`, { dates: { ...app.q.dates, [f]: undefined } }]),
    ];
  });

  /** Restarts a row's flash whenever the store marks it, however far into it a redraw comes. */
  const flashing = (id) => (row) => {
    const delay = flashOf(id);
    if (delay == null) return;
    row.classList.remove("flash");
    void row.offsetWidth;
    row.style.animationDelay = `${delay}ms`;
    row.classList.add("flash");
  };

  const stop = (run) => (e) => {
    e.stopPropagation();
    run();
  };

  function rewriteKeys(e) {
    if (e.key !== "Enter" && e.key !== "Escape") return;
    e.preventDefault();
    e.stopPropagation();
    settleRewrite(e.key === "Enter" ? e.currentTarget.value : null);
  }

  // The edit ends only when focus went elsewhere in the window: not to another program.
  function rewriteBlur() {
    setTimeout(() => {
      if (document.hasFocus() && document.activeElement?.id !== "rewrite") settleRewrite();
    });
  }

  const left = $derived(leftOut(app.summary));
</script>

<header class="view-head">
  <div class="grow">
    <h1>Query</h1>
    <div class="sub">Find items across the mine and count them. Every condition must hold.</div>
  </div>
  <div class="hints">
    <span><Kbd keys="/" />text</span>
    <span><Kbd keys={["j", "k"]} />move</span>
    <span><Kbd keys="x" />tick</span>
    <span><Kbd keys="n" />new</span>
    <span><Kbd keys="Enter" />open note</span>
  </div>
</header>

<div class="scroll">
  {#if !app.summary?.notes}
    <div class="empty">
      <Icon name="inbox" size="glyph" />
      <h2>No notes in this folder yet</h2>
      <p>
        lode reads every .md file in {app.ws?.root} and its subfolders, but not hidden folders or a folder with its own .lode.toml or .obsidian/.{left
          ? ` Here, ${left}.`
          : ""} Write a note in your editor and it shows up here at once.
      </p>
      <div>
        <button class="btn" type="button" onclick={() => openFirstRun({ path: app.ws?.root ?? "" })}><Icon name="folder" size="sm" />Choose another folder</button>
      </div>
    </div>
  {:else}
    <div class="query">
      <div class="presets">
        Start from:
        {#each presets as [label, q] (label)}
          <button type="button" onclick={() => startFrom({ ...q })}>{label}</button>
        {/each}
      </div>

      <div class="builder">
        <div class="cell">
          Kind
          <Select id="q-kind" ariaLabel="Kind" value={app.q.kind ?? ""} options={kindOptions} onchange={(v) => set({ kind: v || undefined })} />
        </div>
        <div class="cell">
          Status
          <div class="seg" role="group" aria-label="Status">
            {#each STATUSES as [label, s] (label)}
              <button type="button" aria-pressed={status(s)} onclick={() => set({ done: undefined, state: undefined, ...s })}>{label}</button>
            {/each}
          </div>
        </div>
        <div class="cell">
          Folder
          <Select id="q-path" ariaLabel="Folder" value={app.q.path ?? ""} options={folderOptions} onchange={(v) => set({ path: v || undefined })} />
        </div>
        <div class="cell">
          Tag
          <Select id="q-tag" ariaLabel="Tag" value={app.q.tag ?? ""} options={tagOptions} onchange={(v) => set({ tag: v || undefined })} />
        </div>
        <label class="cell wide">
          Text
          <input id="q-text" type="search" placeholder="Words in the item, accents ignored" value={app.q.text ?? ""} spellcheck="false" oninput={typed} />
        </label>
        <div class="cell">
          Priority
          <Select
            id="q-priority"
            ariaLabel="Priority"
            value={app.q.fields?.priority ?? ""}
            options={priorityOptions}
            onchange={setPriority}
          />
        </div>
        <div class="cell">
          Date
          <span class="pair">
            <Select id="q-date-field" ariaLabel="Date field" compact value={dateField} options={dateFieldOptions} onchange={setDateField} />
          </span>
        </div>
        <div class="cell wide">
          Between
          <span class="pair">
            {#each ENDS as [end, words] (end)}
              {@const label = `${DATE_FIELDS.find(([f]) => f === dateField)?.[1] ?? dateField} ${words}`}
              <input
                id="q-{dateField}-{end}"
                class="mono"
                type="text"
                value={drafts[end] ?? app.q.dates?.[dateField]?.[end] ?? ""}
                aria-label={label}
                title={label}
                aria-invalid={Boolean(refused[end])}
                aria-describedby={refused[end] ? `q-why-${end}` : undefined}
                placeholder="YYYY-MM-DD"
                maxlength="10"
                spellcheck="false"
                oninput={(e) => (drafts[end] = e.currentTarget.value)}
                onchange={(e) => setDay(end, e.currentTarget.value)}
              />
            {/each}
          </span>
          {#each ENDS as [end] (end)}
            {#if refused[end]}<span class="why" id="q-why-{end}">{refused[end]}</span>{/if}
          {/each}
        </div>
        <div class="qfoot">
          <span class="qjson mono" title={cli}>
            {#each Object.entries(wire) as [k, v], i (k)}{i ? ", " : ""}<span class="k">{k}: </span>{JSON.stringify(v)}{:else}{"{}"} every item{/each}
          </span>
          <button class="btn ghost" type="button" title="Copy this query as JSON, for a script" onclick={() => copy(json, "JSON")}>
            <Icon name="copy" size="sm" />Copy JSON
          </button>
          <button class="btn ghost" type="button" title="Copy the lode query line that runs this query" onclick={() => copy(cli, "a command")}>
            <Icon name="copy" size="sm" />Copy CLI
          </button>
          <button class="btn ghost" type="button" onclick={() => startFrom(FIRST_QUERY)}>Reset</button>
        </div>
      </div>

      {#if found.length}
        <div class="metrics">
          <div class="card">
            <h3>Matching</h3>
            <div class="big">{found.length.toLocaleString()}<small>{found.length === 1 ? one : `${one}s`} in {plural(notes, "note")}</small></div>
            <div class="split" role="img" aria-label={shares.map((p) => `${p.n} ${p.label}`).join(", ")}>
              {#each shares as part (part.label)}<span class={part.look} style:width="{(100 * part.n) / found.length}%"></span>{/each}
            </div>
            <div class="legend">
              {#each shares as part (part.label)}<span><i class={part.look}></i><b>{part.n}</b>{part.label}</span>{/each}
            </div>
            {#if tally && tally.open + tally.waiting}
              <div class="dueline">
                {#each GROUPS as g (g.key)}<span class:late={g.key === "overdue" && tally[g.key]}><b>{tally[g.key]}</b>{g.name.toLowerCase()}</span>{/each}
                {#if tally.waiting}<span title="Tasks that start after today"><b>{tally.waiting}</b>not started yet</span>{/if}
              </div>
            {/if}
          </div>
          <div class="card">
            <h3>By folder</h3>
            {@render bars(byFolder, (f) => f !== TOP && set({ path: f }), (f) => f, TOP)}
          </div>
          <div class="card">
            <h3>By tag</h3>
            {@render bars(byTag, (t) => t !== NO_TAG && set({ tag: t }), (t) => (t === NO_TAG ? t : `#${t}`), NO_TAG)}
          </div>
        </div>

        <div class="results-head">
          <h2>Items</h2>
          <span class="muted">{found.length.toLocaleString()}, sorted by {SORTS[app.sort.key].word}</span>
        </div>
        <div class="table-wrap">
          <table class="results">
            <colgroup>
              <col class="col-c" />
              <col />
              <col class="col-note" />
              <col class="col-due" />
              <col class="col-p" />
              {#if mixed}<col class="col-kind" />{/if}
            </colgroup>
            <thead>
              <tr>
                <th class="c" aria-label="Status"></th>
                {#each [["text", "Text"], ["note", "Note"], ["due", "Date"], ["prio", "Priority"]] as [key, label] (key)}
                  {@const on = app.sort.key === key}
                  <th aria-sort={on ? (app.sort.dir > 0 ? "ascending" : "descending") : undefined}>
                    <button type="button" onclick={() => sortBy(key)}>{label}{#if on}<Icon name="sort" size="sm" />{/if}</button>
                  </th>
                {/each}
                {#if mixed}<th class="k">Kind</th>{/if}
              </tr>
            </thead>
            <tbody>
              {#each shown as item (item.id)}
                {@const selected = app.sel.query?.key === item.id}
                {@const date = dateCellOf(item)}
                {@const prio = priorityOf(item)}
                {@const s = STATUS[item.state] ?? STATUS.todo}
                <tr
                  class:selected
                  data-zone="query"
                  data-key={item.id}
                  data-item={item.id}
                  data-path={item.path}
                  tabindex={selected ? 0 : -1}
                  aria-selected={selected}
                  onclick={(e) => selectRow(e.currentTarget)}
                  ondblclick={() => openNote(item.path, item.id)}
                  oncontextmenu={(e) => openContextMenu(e, item)}
                  onanimationend={(e) => e.animationName === "flash" && e.currentTarget.classList.remove("flash")}
                  {@attach flashing(item.id)}
                >
                  <td class="c">
                    {#if item.kind === "task"}
                      {@const words = plain(item)}
                      <button
                        class={["check", s.check]}
                        type="button"
                        role="checkbox"
                        aria-checked={item.done ? "true" : item.state === "doing" ? "mixed" : "false"}
                        aria-label={item.state === "todo" || item.state === "done" ? words : `${words} (${s.name})`}
                        title="{s.name}. {item.done ? 'Untick' : 'Tick'} (x)"
                        onclick={stop(() => tickTask(item.id))}
                      >
                        <Icon name={item.state === "cancelled" ? "x" : "check"} />
                      </button>
                    {:else}
                      <span class="kindtag">{item.kind === "heading" ? `H${item.level}` : "•"}</span>
                    {/if}
                  </td>
                  <td class={["t-text", item.done && "done-text"]}>
                    {#if app.rewrite?.id === item.id}
                      <input
                        class="input rewrite"
                        id="rewrite"
                        value={app.rewrite.text}
                        oninput={(e) => app.rewrite && (app.rewrite.text = e.currentTarget.value)}
                        aria-label="The task's words"
                        spellcheck="false"
                        autocomplete="off"
                        onkeydown={rewriteKeys}
                        onblur={rewriteBlur}
                        onclick={(e) => e.stopPropagation()}
                        ondblclick={(e) => e.stopPropagation()}
                        oncontextmenu={(e) => e.stopPropagation()}
                      />
                    {:else}
                      {#each partsOf(item) as part, i (i)}{#if part.text != null}{part.text}{:else if part.code != null}<code>{part.code}</code>{:else if part.tag != null}<button
                            class="chip"
                            type="button"
                            title="Query #{part.tag}"
                            onclick={stop(() => queryTag(part.tag))}>#{part.tag}</button
                          >{:else}<button class="wikilink" type="button" title={part.link} onclick={stop(() => followLink(item, part.link))}>{part.shown}</button>{/if}{/each}{#if item.problems?.length}
                        <span class="problems">
                          {#each item.problems as problem, i (i)}
                            <span class="field problem" title="{problem.word}: {problem.why}">
                              <Icon name="alert" size="sm" /><span class="mono">{problem.word}</span><span class="why">{problem.why}</span>
                            </span>
                          {/each}
                        </span>
                      {/if}
                    {/if}
                  </td>
                  <td class="t-note">
                    <button class="notelink" type="button" title={item.path} onclick={stop(() => openNote(item.path, item.id))}><span>{titleOf(item.path)}</span></button>
                  </td>
                  <td>
                    {#if date}
                      <span class={["date", date.late && "late", date.today && "today"]} title={date.tip}>
                        {#if date.sched}<span class="sched"><Icon name="clock" size="sm" />{date.label}</span>{:else}{date.label}{/if}
                      </span>
                    {:else}
                      <span class="date"></span>
                    {/if}
                  </td>
                  <td>
                    {#if prio}
                      <span class="field"
                        ><span class={["prio", prio.name]} title="Priority: {prio.name}" aria-label="Priority {prio.name}"><Icon name={prio.glyph} size="sm" /></span>{prio.name}</span
                      >
                    {/if}
                  </td>
                  {#if mixed}<td class="k"><span class="kindtag">{item.kind}</span></td>{/if}
                </tr>
              {/each}
            </tbody>
          </table>
        </div>
        {#if cutShort("query", sorted)}
          <button class="btn more-rows" type="button" onclick={() => showAllRows("query")}>Show all {plural(sorted.length, "item")}</button>
        {/if}
      {:else}
        <div class="results-head"><h2>Items</h2></div>
        <div class="table-wrap">
          <div class="empty">
            <Icon name="search" size="glyph" />
            <h2>No items match</h2>
            <p>{conditions.length ? "Every condition must hold. Take one off:" : "This mine has no items of this kind."}</p>
            <div>
              <div class="conds">
                {#each conditions as [label, off] (label)}
                  <button class="chip" type="button" title="Take this condition off" onclick={() => set(off)}>{label} ×</button>
                {/each}
              </div>
              <button class="btn" type="button" onclick={() => startFrom({ kind: app.q.kind ?? "task" })}>Clear every condition</button>
            </div>
          </div>
        </div>
      {/if}
    </div>
  {/if}
</div>

{#snippet bars(rows, pick, label, none)}
  {#if !rows.length}
    <p class="muted">None</p>
  {:else}
    <div>
      <ul class="bars">
        {#each rows.slice(0, 6) as [key, n] (key)}
          <li>
            <button type="button" title={key === none ? label(key) : `Only ${label(key)}`} onclick={() => pick(key)}>
              <span class={["lab", key === none && "none"]}>{label(key)}</span>
              <span class="track"><span class="fill" style:width="{Math.max(4, (100 * n) / rows[0][1])}%"></span></span>
              <span class="v">{n}</span>
            </button>
          </li>
        {/each}
      </ul>
      {#if rows.length > 6}<p class="more">and {rows.length - 6} more</p>{/if}
    </div>
  {/if}
{/snippet}
