<!--
  Day: one day planned by the hour. The tasks planned for it with a time stand on a timeline, side
  by side where they overlap, with the free time between them; the others are listed beside it.
  plan.js works out where everything goes and this draws it. Moving a block, with Alt+↑/↓ or the
  mouse, rewrites the task's time: field; those keys never move a task in its note here. Today
  also lists the open tasks planned for days gone by, since today is the first day they can be done.

  The view's own keys ([ ] t Alt+↑ Alt+↓) are caught here, before the window's: in Day, Alt+↑/↓
  move a time, not a task in its note.
-->
<script module>
  /** The day drawn last, and how far down its timeline was scrolled: kept while the view is away. */
  let seen = { date: null, top: 0 };
</script>

<script>
  import EmptyWorkspace from "../components/EmptyWorkspace.svelte";
  import * as api from "../lib/api.js";
  import {
    STATUS,
    addDays,
    daysFrom,
    longDate,
    partsOf,
    plain,
    plural,
    priorityOf,
    repeats,
    slotText,
    titleOf,
    today,
    whenOf,
  } from "../lib/format.js";
  import { STEP, clock, moved, plan } from "../lib/plan.js";
  import {
    act,
    app,
    cutShort,
    dialogOpen,
    edit,
    followLink,
    nudge,
    openContextMenu,
    openNote,
    pickedRow,
    queryTag,
    refresh,
    select,
    setting,
    settleRewrite,
    showAllRows,
    someOf,
    tickTask,
    toast,
  } from "../lib/store.svelte.js";
  import Icon from "../lib/ui/Icon.svelte";
  import Kbd from "../lib/ui/Kbd.svelte";
  import TaskRow from "../lib/ui/TaskRow.svelte";

  /** Pixels a minute takes on the timeline: style.css draws with it as `--px`. */
  const PX = 1;

  const HINTS = [
    [["[", "]"], "day"],
    [["t"], "today"],
    [["j", "k"], "move"],
    [["Alt", "↑", "↓"], "time ±15 min"],
  ];

  const day = $derived(app.day ?? { date: app.date ?? today(), items: [], late: [] });
  const p = $derived(plan(day.items, day.date));
  const offset = $derived(daysFrom(today(), p.date));
  const when = $derived(
    offset === 0 ? "Today" : offset === 1 ? "Tomorrow" : offset === -1 ? "Yesterday" : offset > 0 ? `In ${offset} days` : `${-offset} days ago`,
  );

  const nowMinutes = () => {
    const d = new Date();
    return d.getHours() * 60 + d.getMinutes();
  };

  let now = $state(nowMinutes());
  $effect(() => {
    const timer = setInterval(() => (now = nowMinutes()), 30_000);
    return () => clearInterval(timer);
  });

  const hours = $derived.by(() => {
    const list = [];
    for (let m = p.from; m < p.to; m += 60) list.push(m);
    return list;
  });

  const duration = (n) => (n < 60 ? `${n} min` : n % 60 ? `${Math.floor(n / 60)} h ${n % 60} min` : `${n / 60} h`);

  // ---------- moving between days ----------

  /** Shows the day `by` days from the one shown, or today when `by` is 0. */
  function step(by) {
    app.date = by ? addDays(app.date ?? today(), by) : null;
    if (!by) seen.date = null;
    app.sel.day = undefined;
    refresh();
  }

  // ---------- where the timeline is scrolled ----------

  let scroller = $state(null);

  // A day drawn anew opens with now a third of the way down (today) or its first time near the
  // top; the day drawn last opens where it was left.
  $effect(() => {
    const date = p.date;
    if (!scroller) return;
    if (seen.date !== date) {
      const first = p.blocks[0]?.start ?? 8 * 60;
      const top = date === today() ? (nowMinutes() - p.from) * PX - scroller.clientHeight / 3 : (first - 30 - p.from) * PX;
      seen = { date, top: Math.max(0, top) };
    }
    scroller.scrollTop = seen.top;
  });

  // ---------- moving a time ----------

  /** Moves the block's time `by` minutes, writing what saving the task's When with it writes. */
  function retime(block, by) {
    const { item, slot } = block;
    const slots = moved(item.times, slot, by);
    if (!slots) return nudge(item.id);
    const was = slotText(item.times[slot]);
    const said = ({ item: after }) => ({
      title: `Moved to ${slotText(slots[slot])}`,
      detail: [`“${plain(after)}”`, " was at ", { mono: was }, " in ", { mono: after.path }],
      undid: "moving",
    });
    const changes = async () => setting((await api.whenWrites(item.id, { ...whenOf(item), times: slots })).changes);
    return edit(item, changes, said, "moved");
  }

  /**
   * Moves the picked block `by` minutes. A task with no time has none to move: it stays where it
   * is in its note and on the day, and the notice offers to give it one.
   */
  function shift(by) {
    const row = pickedRow();
    const block = p.blocks.find((b) => b.key === row?.dataset.key);
    if (block) return retime(block, by);
    if (!row) return;
    const id = row.dataset.item;
    nudge(id);
    toast({
      glyph: "clock",
      title: "This task has no time of day",
      detail: [{ b: "Alt+↑" }, " and ", { b: "Alt+↓" }, " move a time on the timeline by 15 minutes. Give it a time first."],
      actions: [{ label: "Set a time", key: "d", glyph: "clock", run: () => act("dates", id) }],
      timeout: 5000,
    });
  }

  const KEYS = {
    "[": () => step(-1),
    "]": () => step(1),
    t: () => step(0),
    "Alt+ArrowUp": () => shift(-STEP),
    "Alt+ArrowDown": () => shift(STEP),
  };

  const keyName = (e) => `${e.altKey ? "Alt+" : ""}${e.shiftKey && e.key.length > 1 ? "Shift+" : ""}${e.key}`;
  const isInput = (el) => el instanceof Element && el.matches("input, select, textarea, [contenteditable]");

  function onkeydown(e) {
    if (e.ctrlKey || e.metaKey || dialogOpen() || app.keysOpen || app.firstRun || isInput(e.target)) return;
    const run = KEYS[keyName(e)];
    if (!run) return;
    e.preventDefault();
    e.stopPropagation();
    run();
  }

  // ---------- dragging a block ----------

  /** The block being dragged: its key, the minutes it moved, and its slots as they would be. */
  let drag = $state(null);

  /** Follows the mouse with the block, a step at a time, and moves the task's time where it lets go. */
  function grab(e, b) {
    if (e.button !== 0 || e.target.closest("button, a, input")) return;
    select("day", b.key);
    const el = e.currentTarget;
    const from = e.clientY;
    let by = 0;
    const follow = (e) => {
      const want = Math.round((b.start + (e.clientY - from) / PX) / STEP) * STEP - b.start;
      const slots = want !== by && moved(b.item.times, b.slot, want);
      if (!slots) return;
      by = want;
      drag = { key: b.key, by, slots };
    };
    const end = async (e) => {
      el.removeEventListener("pointermove", follow);
      el.removeEventListener("pointerup", end);
      el.removeEventListener("pointercancel", end);
      // The block stays where it was let go until the write says where the task's time is now.
      if (by && e.type === "pointerup") await retime(b, by);
      drag = null;
    };
    el.setPointerCapture(e.pointerId);
    el.addEventListener("pointermove", follow);
    el.addEventListener("pointerup", end);
    el.addEventListener("pointercancel", end);
  }

  // ---------- a block's words, being edited ----------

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

  const stop = (run) => (e) => {
    e.stopPropagation();
    run();
  };
</script>

<svelte:window onkeydowncapture={onkeydown} />

{#snippet block(b)}
  {@const item = b.item}
  {@const status = STATUS[item.state] ?? STATUS.todo}
  {@const words = plain(item)}
  {@const dragged = drag?.key === b.key ? drag : null}
  {@const slot = dragged ? dragged.slots[b.slot] : item.times[b.slot]}
  {@const selected = app.sel.day?.key === b.key}
  {@const editing = app.rewrite?.id === item.id && selected}
  {@const prio = priorityOf(item)}
  {@const rule = repeats(item)}
  <!-- svelte-ignore a11y_click_events_have_key_events (the window's keys act on the picked block: DayView's own and App's) -->
  <div
    class={["block", item.done && "done", b.end - b.start < 45 && "short", editing && "editing", dragged?.by && "dragging", selected && "selected"]}
    style:--at={b.start + (dragged?.by ?? 0) - p.from}
    style:--len={b.end - b.start}
    style:--col={b.col}
    style:--cols={b.cols}
    role="option"
    aria-selected={selected}
    title={words}
    tabindex={selected ? 0 : -1}
    data-zone="day"
    data-key={b.key}
    data-item={item.id}
    data-path={item.path}
    onclick={() => select("day", b.key)}
    ondblclick={() => openNote(item.path)}
    oncontextmenu={(e) => openContextMenu(e, item)}
    onpointerdown={(e) => grab(e, b)}
  >
    <button
      class={["check", status.check]}
      type="button"
      role="checkbox"
      aria-checked={item.done ? "true" : item.state === "doing" ? "mixed" : "false"}
      aria-label={item.state === "todo" || item.state === "done" ? words : `${words} (${status.name})`}
      title="{status.name}. {item.done ? 'Untick' : 'Tick'} (x)"
      onclick={stop(() => tickTask(item.id))}
    >
      <Icon name={item.state === "cancelled" ? "x" : "check"} />
    </button>
    <div class="what">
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
            onpointerdown={(e) => e.stopPropagation()}
          />
          <div class="rewrite-keys"><Kbd keys="Enter" />save<Kbd keys="Esc" />leave it as it was</div>
        {:else}
          {#each partsOf(item) as part, i (i)}{#if part.text != null}{part.text}{:else if part.code != null}<code>{part.code}</code>{:else if part.tag != null}<button
                class="chip"
                type="button"
                title="Query #{part.tag}"
                onclick={stop(() => queryTag(part.tag))}>#{part.tag}</button
              >{:else}<button class="wikilink" type="button" title={part.link} onclick={stop(() => followLink(item, part.link))}>{part.shown}</button
              >{/if}{/each}
        {/if}
      </div>
      <div class="when">
        <span class="mono">{slotText(slot)}</span>
        {#if rule}<span title="Repeats {rule}"><Icon name="repeat" size="sm" /></span>{/if}
        {#if prio}
          <span class={["prio", prio.name]} title="Priority: {prio.name}" aria-label="Priority {prio.name}"><Icon name={prio.glyph} size="sm" /></span>
        {/if}
        {#if item.problems?.length}
          <span class="problems">
            {#each item.problems as problem, i (i)}
              <span class="field problem" title="{problem.word}: {problem.why}">
                <Icon name="alert" size="sm" /><span class="mono">{problem.word}</span><span class="why">{problem.why}</span>
              </span>
            {/each}
          </span>
        {/if}
        <span class="in">{titleOf(item.path)}</span>
      </div>
    </div>
  </div>
{/snippet}

{#snippet group(name, cls, tasks, rowGroup)}
  {@const key = `day ${rowGroup}`}
  <div class={["group-head", cls]}><h2>{name}</h2><span class="n">{tasks.length}</span></div>
  {#if tasks.length}
    <ul class={["rows", cls]} role="listbox" aria-label={name}>
      {#each someOf(key, tasks) as item (item.id)}
        <TaskRow {item} zone="day" where group={rowGroup} />
      {/each}
    </ul>
  {/if}
  {#if cutShort(key, tasks)}
    <button class="btn more-rows" type="button" onclick={() => showAllRows(key)}>Show all {plural(tasks.length, "task")}</button>
  {/if}
{/snippet}

<header class="view-head">
  <div class="grow">
    <h1>{longDate(p.date)}</h1>
    <div class="sub">{when}</div>
    <div class="summary">
      <span class="pill"><b>{p.planned}</b>planned</span>
      <span class="pill"><b>{p.done}</b>done</span>
    </div>
  </div>
  <div class="daynav" role="group" aria-label="Days">
    <button class="btn ghost" type="button" title="Previous day ([)" aria-label="Previous day" onclick={() => step(-1)}><Icon name="prev" /></button>
    <button class="btn" type="button" title="Today (t)" disabled={offset === 0} onclick={() => step(0)}>Today</button>
    <button class="btn ghost" type="button" title="Next day (])" aria-label="Next day" onclick={() => step(1)}><Icon name="next" /></button>
  </div>
  <div class="hints">
    {#each HINTS as [keys, what] (what)}<span><Kbd {keys} />{what}</span>{/each}
  </div>
</header>

{#if !app.summary?.notes}
  <div class="scroll"><EmptyWorkspace /></div>
{:else}
  <div class="dayview">
    <div class="hours-scroll" bind:this={scroller} onscroll={(e) => (seen.top = e.currentTarget.scrollTop)}>
      <div class="timeline" style:--len={p.to - p.from} style:--px="{PX}px">
        <ol class="hours" aria-hidden="true">
          {#each hours as m (m)}<li style:--at={m - p.from}><span>{clock(m)}</span></li>{/each}
        </ol>
        <div class="lane" role="listbox" aria-label="Times of day">
          {#each p.gaps as gap (gap.start)}
            {@const len = gap.end - gap.start}
            <div class={["gap", len < 30 && "thin"]} style:--at={gap.start - p.from} style:--len={len} title="Free {clock(gap.start)}–{clock(gap.end)}">
              <span>{duration(len)} free</span>
            </div>
          {/each}
          {#each p.blocks as b (b.key)}{@render block(b)}{/each}
          {#if p.date === today() && now >= p.from}
            <div class="now" title="Now" style:--at={now - p.from}></div>
          {/if}
        </div>
      </div>
    </div>
    <aside class="anytime scroll" aria-label="Anytime">
      {@render group("Anytime", "", p.anytime, "day")}
      {#if !p.planned}
        <p class="tip">Nothing is planned for this day. A task shows here on the day it is scheduled for, else on its due day: press <Kbd keys="d" /> on one to plan it.</p>
      {:else if !p.blocks.length}
        <p class="tip">Press <Kbd keys="d" /> on a task and type a time, like 9 or 9-10:30, to put it on the timeline.</p>
      {/if}
      {#if day.late.length}{@render group("Overdue", "late", day.late, "overdue")}{/if}
    </aside>
  </div>
{/if}
