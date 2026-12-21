<!--
  One day of a task (`value`, YYYY-MM-DD or null) as a pill that opens a small picker: what the day
  means, a box that reads a day typed in `dayFrom`'s words (`tom`, `fri`, `+3`) or as the engine
  reads one (`2026-12-24`, `api.readDay`), three quick picks, and a month to click a day in, or to
  move through with the arrow keys (PageUp and PageDown for a month; ↓ from the box goes into it).
  `otherDates`: the task's other days, dotted in the month. `onclear`: called after the × clears
  it. `onput`: see Pill.svelte.
-->
<script>
  import { tick, untrack } from "svelte";
  import * as api from "../lib/api.js";
  import { WEEKDAYS, addDays, addMonths, dayFrom, following, isoDate, longDate, monthOf, shortDate, today, weekdayOf } from "../lib/format.js";
  import Pill from "./Pill.svelte";

  let {
    value = $bindable(null),
    label,
    means = "",
    iconName = "cal",
    tone = "accent",
    otherDates = [],
    onclear = undefined,
    onput = undefined,
  } = $props();

  let open = $state(false);
  let typed = $state("");
  let wrong = $state(false);
  /** The first day of the month on show. */
  let month = $state(`${today().slice(0, 7)}-01`);
  /** The day the arrow keys are on in the month. */
  let cursor = $state(today());
  let grid = $state(null);
  /** The popover closes because a day was picked. */
  let picked = false;

  const now = $derived(today());
  /** The day typed: YYYY-MM-DD, "" for none, null when it isn't one, undefined while the engine reads it. */
  let read = $state("");
  /** Settles once `read` says what the box holds now. */
  let reading = Promise.resolve();
  let asked = 0;
  const others = $derived(new Set(otherDates.map(isoDate).filter(Boolean)));

  // Words `dayFrom` reads here; any other day the engine does. Only the latest answer is drawn.
  $effect(() => {
    const text = typed.trim();
    const mine = ++asked;
    read = undefined;
    reading = Promise.resolve(dayFrom(text, now) ?? api.readDay(text)).then(
      (day) => mine === asked && (read = day),
      () => mine === asked && (read = null),
    );
  });

  /** The month's days, Monday first, padded to whole weeks with the days around it. */
  const days = $derived.by(() => {
    const first = addDays(month, -weekdayOf(month));
    const next = addMonths(month, 1);
    const out = [];
    for (let d = first; d < next || out.length % 7; d = addDays(d, 1)) out.push(d);
    return out;
  });

  $effect(() => {
    if (!open) return;
    typed = "";
    wrong = false;
    picked = false;
    show(untrack(() => isoDate(value)) ?? today());
  });

  // A day typed is shown in the month.
  $effect(() => {
    if (read) untrack(() => show(read));
  });

  /** Puts the arrow keys on `iso`, in its month. */
  function show(iso) {
    cursor = iso;
    month = `${iso.slice(0, 7)}-01`;
  }

  function turn(by) {
    month = addMonths(month, by);
    if (cursor.slice(0, 7) !== month.slice(0, 7)) cursor = month;
  }

  function pick(iso) {
    value = iso || null;
    picked = true;
    open = false;
  }

  function wasPicked() {
    const was = picked;
    picked = false;
    return was;
  }

  const STEPS = { ArrowLeft: -1, ArrowRight: 1, ArrowUp: -7, ArrowDown: 7 };
  const MONTHS = { PageUp: -1, PageDown: 1 };

  async function gridKeys(e) {
    const by = STEPS[e.key];
    const months = MONTHS[e.key];
    if (!by && !months) return;
    e.preventDefault();
    show(by ? addDays(cursor, by) : addMonths(cursor, months));
    await focusCursor();
  }

  async function focusCursor() {
    await tick();
    grid?.querySelector(`[data-day="${cursor}"]`)?.focus();
  }

  function clear() {
    value = null;
    onclear?.();
  }

  async function keys(e) {
    if (e.key === "ArrowDown") {
      e.preventDefault();
      return focusCursor();
    }
    if (e.key !== "Enter") return;
    e.preventDefault();
    await reading;
    if (read === null) {
      wrong = false;
      requestAnimationFrame(() => (wrong = true));
      return;
    }
    // Undefined: more was typed since Enter, and the engine is reading that.
    if (read !== undefined) pick(read);
  }

  const QUICK = [
    ["Today", () => now],
    ["Tomorrow", () => addDays(now, 1)],
    ["Next week", () => following(now, 0)],
  ];
</script>

<Pill bind:open icon={iconName} {label} {tone} shown={value ? shortDate(value) : null} onclear={clear} put={wasPicked} {onput}>
  <div class="date-pop">
    {#if means}<p class="means"><b>{label}</b> · {means}</p>{/if}
    <div class="typed">
      <input
        class={["input", wrong && "shake"]}
        bind:value={typed}
        onkeydown={keys}
        oninput={() => (wrong = false)}
        aria-invalid={read === null}
        aria-label={label}
        placeholder="tom, fri, +3, 2026-12-24"
        spellcheck="false"
        autocomplete="off"
      />
      {#if read}<span class="read">{shortDate(read)}</span>{/if}
    </div>
    {#if read === null}<p class="bad">Try tod, tom, fri, +3 or 2026-12-24</p>{/if}
    <div class="quick">
      {#each QUICK as [name, day] (name)}
        <button type="button" class={["chip-btn", value === day() && "on"]} onclick={() => pick(day())}>{name}</button>
      {/each}
    </div>
    <div class="month">
      <div class="month-head">
        <button type="button" class="arrow" aria-label="Previous month" title="Previous month (PgUp)" onclick={() => turn(-1)}>‹</button>
        <span class="month-name">{monthOf(month)}</span>
        <button type="button" class="arrow" aria-label="Next month" title="Next month (PgDn)" onclick={() => turn(1)}>›</button>
      </div>
      <!-- svelte-ignore a11y_no_noninteractive_element_interactions: the arrow keys move through the days, each a button -->
      <div class="grid" role="grid" tabindex="-1" aria-label={monthOf(month)} bind:this={grid} onkeydown={gridKeys}>
        {#each WEEKDAYS as wd (wd)}<span class="wd" aria-hidden="true">{wd.slice(0, 2)}</span>{/each}
        {#each days as d (d)}
          <button
            type="button"
            class={["day", d.slice(0, 7) !== month.slice(0, 7) && "out", d === now && "is-today", d === value && "sel", others.has(d) && "dot"]}
            data-day={d}
            aria-label={longDate(d)}
            aria-pressed={d === value}
            tabindex={d === cursor ? 0 : -1}
            onclick={() => pick(d)}>{Number(d.slice(8))}</button
          >
        {/each}
      </div>
    </div>
  </div>
</Pill>

<style>
  .date-pop { display: grid; gap: 8px; }
  .typed { position: relative; }
  .typed .input { height: 30px; font-size: 13px; }
  .typed .input[aria-invalid="true"] { border-color: var(--danger); }
  .typed .read { position: absolute; right: 8px; top: 50%; transform: translateY(-50%); font-size: 12px; color: var(--accent); pointer-events: none; }
  .shake { animation: shake 320ms ease; }
  .means { margin: 0 2px; font-size: 12px; color: var(--text-3); }
  .means b { color: var(--text-2); font-weight: 600; }
  .bad { margin: -2px 2px 0; font-size: 12px; color: var(--danger); }
  .quick { display: flex; gap: 4px; }
  .chip-btn {
    flex: 1;
    height: 26px;
    padding: 0 6px;
    border: 1px solid var(--border);
    border-radius: 6px;
    background: var(--surface);
    color: var(--text-2);
    font: inherit;
    font-size: 12px;
    white-space: nowrap;
    cursor: pointer;
  }
  .chip-btn:hover { border-color: var(--border-strong); color: var(--text); }
  .chip-btn.on { border-color: var(--accent); color: var(--accent); }
  .month-head { display: flex; align-items: center; justify-content: space-between; margin-bottom: 4px; font-size: 12.5px; font-weight: 600; }
  .arrow { width: 24px; height: 24px; border: 0; border-radius: 6px; background: transparent; color: var(--text-2); font-size: 16px; cursor: pointer; }
  .arrow:hover { background: var(--hover); color: var(--text); }
  .grid { display: grid; grid-template-columns: repeat(7, 1fr); gap: 1px; }
  .wd { text-align: center; font-size: 10.5px; color: var(--text-3); padding-bottom: 2px; }
  .day {
    position: relative;
    height: 28px;
    border: 0;
    border-radius: 6px;
    background: transparent;
    color: var(--text);
    font: inherit;
    font-size: 12px;
    font-variant-numeric: tabular-nums;
    cursor: pointer;
  }
  .day:hover { background: var(--hover); }
  .day.out { color: var(--text-3); opacity: 0.6; }
  .day.is-today { box-shadow: inset 0 0 0 1px var(--accent); color: var(--accent); font-weight: 650; }
  .day.sel { background: var(--accent); color: var(--accent-text); font-weight: 600; opacity: 1; }
  .day.dot::after {
    content: "";
    position: absolute;
    left: 50%;
    bottom: 3px;
    width: 4px;
    height: 4px;
    margin-left: -2px;
    border-radius: 2px;
    background: var(--text-3);
  }
  .day.sel.dot::after { background: var(--accent-text); }
</style>
