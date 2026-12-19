<!--
  A task as a row, the same in the Agenda, Day, a note and Query: its checkbox (todo, doing, done,
  cancelled), its words with #tags as chips that query them and [[links]] that follow them, what
  it says besides (status, time, repeat, other fields, the field words the engine can't trust),
  its note when `where`, its priority and its date. Its words turn into a field while they are
  being edited (`app.rewrite`). A click picks it, a double click opens its note, a right click
  opens the row menu.

  The row is an option of the list it is in, which has role="listbox"; the window's keys act on
  the picked one. `zone`: the list it is in (store.svelte.js ZONES). `where`: show the note and section it is in.
  `group`: the agenda group it is in, or the Day view's (`day`). `unstarted`: the day it starts, after today, or null.
-->
<script>
  import { FLASH_MS, app, followLink, openContextMenu, openNote, queryTag, selectRow, settleRewrite, tickTask } from "../store.svelte.js";
  import { STATUS, chipsOf, dateCellOf, partsOf, plain, priorityOf, titleOf } from "../format.js";
  import Icon from "./Icon.svelte";
  import Kbd from "./Kbd.svelte";

  let { item, zone = "agenda", where = false, group = null, unstarted = null } = $props();

  let row = $state(null);

  const status = $derived(STATUS[item.state] ?? STATUS.todo);
  const words = $derived(plain(item));
  const label = $derived(item.state === "todo" || item.state === "done" ? words : `${words} (${status.name})`);
  const parts = $derived(partsOf(item));
  const chips = $derived(chipsOf(item, { where, group, unstarted }));
  const date = $derived(dateCellOf(item, group));
  const prio = $derived(priorityOf(item));
  const selected = $derived(app.sel[zone]?.key === item.id && (zone !== "task" || app.inNote));
  const editing = $derived(app.rewrite?.id === item.id);
  const title = $derived(titleOf(item.path));
  const section = $derived(where ? app.sections.get(item.section) : null);

  // A flash starts again whenever the store marks this row, however far into it a redraw comes.
  $effect(() => {
    const flash = app.flash;
    if (!row || flash?.key !== item.id) return;
    const since = performance.now() - flash.at;
    if (since >= FLASH_MS) return;
    row.classList.remove("flash");
    void row.offsetWidth;
    row.style.animationDelay = `${-since}ms`;
    row.classList.add("flash");
  });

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
</script>

<li
  bind:this={row}
  class="row"
  class:done={item.done}
  class:unstarted
  class:child={!where && item.parent}
  class:selected
  data-zone={zone}
  data-key={item.id}
  data-item={item.id}
  data-path={item.path}
  role="option"
  aria-selected={selected}
  tabindex={selected ? 0 : -1}
  onclick={(e) => selectRow(e.currentTarget)}
  ondblclick={() => openNote(item.path, item.id)}
  oncontextmenu={(e) => openContextMenu(e, item)}
  onanimationend={(e) => e.animationName === "flash" && row?.classList.remove("flash")}
>
  <button
    class={["check", status.check]}
    type="button"
    role="checkbox"
    aria-checked={item.done ? "true" : item.state === "doing" ? "mixed" : "false"}
    aria-label={label}
    title="{status.name}. {item.done ? 'Untick' : 'Tick'} (x)"
    onclick={stop(() => tickTask(item.id))}
  >
    <Icon name={item.state === "cancelled" ? "x" : "check"} />
  </button>
  <div class="body">
    <div class="text">
      {#if editing}
        <input
          class="input rewrite"
          id="rewrite"
          value={app.rewrite?.text ?? ""}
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
        <div class="rewrite-keys"><Kbd keys="Enter" />save<Kbd keys="Esc" />leave it as it was</div>
      {:else}
        {#each parts as part, i (i)}{#if part.text != null}{part.text}{:else if part.code != null}<code>{part.code}</code>{:else if part.tag != null}<button
              class="chip"
              type="button"
              title="Query #{part.tag}"
              onclick={stop(() => queryTag(part.tag))}>#{part.tag}</button
            >{:else}<button class="wikilink" type="button" title={part.link} onclick={stop(() => followLink(item, part.link))}>{part.shown}</button>{/if}{/each}
      {/if}
    </div>
    {#if where || item.problems?.length || chips.length}
      <div class="sub">
        {#if where}
          <button
            class="notelink where"
            type="button"
            title="{item.path}{section ? ` › ${section}` : ''}. Open the note (Enter)"
            onclick={stop(() => openNote(item.path, item.id))}
          >
            <span>{title}</span>
            {#if section && section !== title}<span class="sec">{section}</span>{/if}
          </button>
        {/if}
        {#if where && (chips.length || item.problems?.length)}<span class="sep" aria-hidden="true">·</span>{/if}
        {#each chips as chip, i (i)}
          {#if i > 0}<span class="sep" aria-hidden="true">·</span>{/if}
          <span class={["field", chip.late && "late"]} title={chip.title}>
            {#if chip.glyph}<Icon name={chip.glyph} size="sm" />{/if}
            {#if chip.k}<span class="k">{chip.k}</span>{/if}
            {chip.text}
          </span>
        {/each}
        {#if item.problems?.length}
          {#if chips.length}<span class="sep" aria-hidden="true">·</span>{/if}
          <span class="problems">
            {#each item.problems as problem, i (i)}
              <span class="field problem" title="{problem.word}: {problem.why}">
                <Icon name="alert" size="sm" /><span class="mono">{problem.word}</span><span class="why">{problem.why}</span>
              </span>
            {/each}
          </span>
        {/if}
      </div>
    {/if}
  </div>
  {#if prio || date}
    <div class="meta">
      {#if prio}
        <span class={["prio", prio.name]} title="Priority: {prio.name}" aria-label="Priority {prio.name}"><Icon name={prio.glyph} size="sm" /></span>
      {/if}
      {#if date}
        <span class={["date", date.late && "late", date.today && "today"]} title={date.tip}>
          {#if date.sched}<span class="sched"><Icon name="clock" size="sm" />{date.label}</span>{:else}{date.label}{/if}
        </span>
      {/if}
    </div>
  {/if}
</li>
