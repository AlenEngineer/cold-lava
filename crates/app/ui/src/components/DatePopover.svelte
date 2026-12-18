<!--
  One day of a task (`value`, YYYY-MM-DD or null) as a pill that opens a small picker: a box that
  reads typed days as `dayFrom` does (`tom`, `fri`, `+3`, `2026-12-24`), three quick picks, and a
  month to click a day in. `otherDates`: the task's other days, dotted in the month. `onclear`:
  called after the × clears it.
-->
<script>
  import { untrack } from "svelte";
  import { WEEKDAYS, addDays, addMonths, dayFrom, following, isoDate, monthOf, shortDate, today, weekdayOf } from "../lib/format.js";
  import Pill from "./Pill.svelte";

  let { value = $bindable(null), label, iconName = "cal", tone = "accent", otherDates = [], onclear = undefined } = $props();

  let open = $state(false);
  let typed = $state("");
  let wrong = $state(false);
  /** The first day of the month on show. */
  let month = $state(`${today().slice(0, 7)}-01`);

  const now = $derived(today());
  const read = $derived(typed.trim() ? dayFrom(typed, now) : "");
  const others = $derived(new Set(otherDates.map(isoDate).filter(Boolean)));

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
    month = `${(untrack(() => isoDate(value)) ?? today()).slice(0, 7)}-01`;
  });

  function pick(iso) {
    value = iso || null;
    open = false;
  }

  function clear() {
    value = null;
    onclear?.();
  }

  function keys(e) {
    if (e.key !== "Enter") return;
    e.preventDefault();
    if (read === null) {
      wrong = false;
      requestAnimationFrame(() => (wrong = true));
      return;
    }
    pick(read);
  }

  const QUICK = [
    ["Today", () => now],
    ["Tomorrow", () => addDays(now, 1)],
    ["Next week", () => following(now, 0)],
  ];
</script>

<Pill bind:open icon={iconName} {label} {tone} shown={value ? shortDate(value) : null} onclear={clear}>
  <div class="date-pop">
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
    <div class="quick">
      {#each QUICK as [name, day] (name)}
        <button type="button" class={["chip-btn", value === day() && "on"]} onclick={() => pick(day())}>{name}</button>
      {/each}
    </div>
    <div class="month">
      <div class="month-head">
        <button type="button" class="arrow" aria-label="Previous month" onclick={() => (month = addMonths(month, -1))}>‹</button>
        <span>{monthOf(month)}</span>
        <button type="button" class="arrow" aria-label="Next month" onclick={() => (month = addMonths(month, 1))}>›</button>
      </div>
      <div class="grid" role="grid" aria-label={monthOf(month)}>
        {#each WEEKDAYS as wd (wd)}<span class="wd" aria-hidden="true">{wd.slice(0, 2)}</span>{/each}
        {#each days as d (d)}
          <button
            type="button"
            class={["day", d.slice(0, 7) !== month.slice(0, 7) && "out", d === now && "is-today", d === value && "sel", others.has(d) && "dot"]}
            aria-label={shortDate(d)}
            aria-pressed={d === value}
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
