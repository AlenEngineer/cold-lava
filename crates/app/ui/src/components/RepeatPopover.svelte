<!--
  How a task repeats as a pill that opens a small picker. `rule` (format.js's When rule, null when
  it doesn't), `whenDone` and `until` are bindable; `repeats` is the rule it opens with as the
  engine words it (its When's `repeats`); `anchorDay` is the day it repeats from, whose weekday a
  weekly rule falls on when it names none; `times` go into the preview. The pill shows the rule in
  the engine's words, "when done" included: `repeats`, then the engine's for each change
  (`api.whenWrites`), "…" while that answer is out, and why when the engine can't give one. While
  open, it gives the next days up to `until`, and whether the repeat ends after them
  (`api.previewRepeat`). A monthly rule falls on the anchor's day of the month, or its weekday in
  the month (the 2nd Wednesday, the last Wednesday); a rule the picker can't build is kept as
  written. The until box reads a day typed in `dayFrom`'s words (`+3m`) or as the engine reads
  one (`2027-06-30`, `api.readDay`).
-->
<script>
  import { untrack } from "svelte";
  import * as api from "../lib/api.js";
  import { answerTo } from "../lib/answer.svelte.js";
  import { typedDay } from "../lib/day.svelte.js";
  import { NONE, WEEKDAYS, dayOf, monthDay, sameOn, shortDate, today, weekdayOf, writtenRule } from "../lib/format.js";
  import Pill from "./Pill.svelte";

  let { rule = $bindable(null), whenDone = $bindable(false), until = $bindable(null), repeats = null, anchorDay = null, times = [] } = $props();

  let open = $state(false);
  let untilTyped = $state("");

  const UNITS = [
    ["day", "Daily", "day"],
    ["weekday", "Weekdays", null],
    ["week", "Weekly", "week"],
    ["month", "Monthly", "month"],
    ["year", "Yearly", "year"],
  ];
  const from = $derived(anchorDay ?? today());
  const own = $derived(weekdayOf(from));
  const unit = $derived(rule?.unit ?? null);
  const unitWord = $derived(UNITS.find(([u]) => u === unit)?.[2]);
  const shownDays = $derived(unit === "week" ? (rule.days.length ? rule.days : [own]) : []);
  const untilDay = typedDay(() => untilTyped, today);

  /** The days of the month a monthly rule can fall on: the anchor's own, then its weekday in the month, and the one the rule has. */
  const ownDay = $derived({ day: dayOf(from).getDate() });
  const monthOptions = $derived.by(() => {
    if (unit !== "month") return [];
    const date = dayOf(from);
    const day = date.getDate();
    const nth = Math.ceil(day / 7);
    const last = day + 7 > new Date(date.getFullYear(), date.getMonth() + 1, 0).getDate();
    const options = [ownDay, ...(nth < 5 ? [{ nth, weekday: own }] : []), ...(last ? [{ nth: -1, weekday: own }] : [])];
    const shown = rule.on ?? ownDay;
    if (!options.some((o) => sameOn(o, shown))) options.push(shown);
    return options;
  });
  const onPicked = (o) => sameOn(o, rule.on ?? ownDay);

  $effect(() => {
    if (open) untilTyped = until ?? "";
  });

  function setUnit(u) {
    rule = { unit: u, every: u !== "weekday" && rule?.every > 1 ? rule.every : 1, days: [], on: null };
  }

  function setEvery(n) {
    if (rule?.unit && Number.isInteger(n) && n >= 1) rule = { ...rule, every: Math.min(n, 999) };
  }

  function toggleDay(d) {
    const on = shownDays.includes(d) ? shownDays.filter((x) => x !== d) : [...shownDays, d].sort();
    if (!on.length) return;
    rule = { ...rule, days: on.length === 1 && on[0] === own ? [] : on };
  }

  function setOn(o) {
    rule = { ...rule, on: sameOn(o, ownDay) ? null : o };
  }

  async function settleUntil() {
    const read = await untilDay.settled();
    // Undefined: more was typed since, and the engine is reading that. Null: it isn't a day.
    if (read === undefined || read === null) return;
    until = read || null;
  }

  function clear() {
    rule = null;
    whenDone = false;
    until = null;
  }

  // The engine words the rule, for the pill (when.rs `When.repeats`), first as the task's own
  // `repeats` says; then, while open, says the next days the rule it worded lands on from the
  // anchor, up to `until`, and whether it ends there.
  const worded = answerTo(
    () => (rule ? [$state.snapshot(rule), whenDone] : null),
    ([rule, when_done]) => api.whenWrites(null, { ...NONE, rule, when_done }).then(({ when }) => when),
    untrack(() => (repeats ? { to: [$state.snapshot(rule), whenDone], value: { rule, repeats } } : null)),
  );
  const previewed = answerTo(
    () => (open && worded.now?.value ? [worded.now.value.rule.text, $state.snapshot(times), from, until] : null),
    ([text, times, from, until]) => api.previewRepeat(text, times, from, until, 3),
  );
  const failed = $derived(worded.now?.error ?? previewed.now?.error);
  const cannot = $derived(failed && api.problem(failed));
  const words = $derived(!rule ? null : worded.now === undefined ? "…" : worded.now.error ? api.problem(worded.now.error) : worded.now.value.repeats);
  const next = $derived(previewed.now?.value ?? null);
  const kept = $derived(next?.next ?? []);
  const ends = $derived(next?.ends ?? false);
</script>

<Pill bind:open icon="repeat" label="Repeat" shown={words} tone={worded.now?.error ? "danger" : "accent"} onclear={clear}>
  <div class="repeat-pop">
    {#if writtenRule(rule)}<p class="written">Repeats “{rule.text}”, as written. Pick how it repeats to change it.</p>{/if}
    <div class="units">
      {#each UNITS as [u, name] (u)}
        <button type="button" class={["chip-btn", unit === u && "on"]} aria-pressed={unit === u} onclick={() => setUnit(u)}>{name}</button>
      {/each}
    </div>

    {#if unitWord}
      <label class="row">
        <span>Every</span>
        <input
          class="input every"
          type="number"
          min="1"
          max="999"
          value={rule.every}
          oninput={(e) => setEvery(e.currentTarget.valueAsNumber)}
          aria-label="Every how many {unitWord}s"
        />
        <span class="muted">{unitWord}{rule.every > 1 ? "s" : ""}</span>
      </label>
    {/if}

    {#if unit === "week"}
      <div class="days">
        {#each WEEKDAYS as name, d (name)}
          <button type="button" class={["day", shownDays.includes(d) && "on"]} aria-pressed={shownDays.includes(d)} aria-label={name} onclick={() => toggleDay(d)}
            >{name.slice(0, 2)}</button
          >
        {/each}
      </div>
    {/if}

    {#if unit === "month"}
      <div class="months" role="group" aria-label="On">
        {#each monthOptions as o (monthDay(o))}
          <button type="button" class={["chip-btn", onPicked(o) && "on"]} aria-pressed={onPicked(o)} onclick={() => setOn(o)}>the {monthDay(o)}</button>
        {/each}
      </div>
    {/if}

    {#if rule}
      <label class="row toggle">
        <input type="checkbox" bind:checked={whenDone} />
        <span>After completion</span>
      </label>
      <label class="row until">
        <span>Until</span>
        <span class="typed">
          <input
            class="input"
            bind:value={untilTyped}
            onblur={settleUntil}
            onkeydown={(e) => e.key === "Enter" && (e.preventDefault(), settleUntil())}
            aria-invalid={untilDay.read === null}
            aria-label="Repeats until"
            placeholder="+3m, 2027-06-30"
            spellcheck="false"
            autocomplete="off"
          />
          {#if untilDay.read}<span class="read">{shortDate(untilDay.read)}</span>{/if}
        </span>
      </label>
      {#if untilDay.read === null}<p class="bad">Try +4w, 2027-03-31 or a weekday</p>{/if}
      <div class="next" aria-live="polite">
        {#if cannot}
          <span class="bad">{cannot}</span>
        {:else if next}
          <span class="muted lead">Next</span>
          {#each kept as d (d)}<span class="mono">{shortDate(d.slice(0, 10))}{d.slice(10)}</span>{/each}
          {#if until && !kept.length}<span class="muted">None: it ends first</span>{:else if until}<span class="muted">{ends ? "then no more" : `until ${shortDate(until)}`}</span>{/if}
        {/if}
      </div>
    {/if}
  </div>
</Pill>

<style>
  .repeat-pop { display: grid; gap: 8px; }
  .written { margin: 0; font-size: 12px; color: var(--text-2); }
  .units { display: flex; flex-wrap: wrap; gap: 4px; }
  .chip-btn {
    height: 26px;
    padding: 0 8px;
    border: 1px solid var(--border);
    border-radius: 6px;
    background: var(--surface);
    color: var(--text-2);
    font: inherit;
    font-size: 12px;
    cursor: pointer;
  }
  .chip-btn:hover { border-color: var(--border-strong); color: var(--text); }
  .chip-btn.on { border-color: var(--accent); background: var(--accent-soft); color: var(--accent); font-weight: 600; }
  .row { display: flex; align-items: center; gap: 8px; font-size: 12.5px; color: var(--text-2); }
  .row .input { height: 28px; font-size: 12.5px; }
  .row .input[aria-invalid="true"] { border-color: var(--danger); }
  .row .every { width: 64px; }
  /* The day it reads goes under the box: beside it, the box is too narrow for a date typed whole. */
  .row.until { align-items: baseline; }
  .row .typed { flex: 1; min-width: 0; display: grid; gap: 2px; }
  .row .read { font-size: 12px; color: var(--accent); }
  .toggle { cursor: pointer; }
  .toggle input { accent-color: var(--accent); margin: 0; }
  .days { display: grid; grid-template-columns: repeat(7, 1fr); gap: 3px; }
  .day {
    height: 26px;
    border: 1px solid var(--border);
    border-radius: 13px;
    background: transparent;
    color: var(--text-2);
    font: inherit;
    font-size: 11.5px;
    cursor: pointer;
  }
  .day.on { border-color: var(--accent); background: var(--accent); color: var(--accent-text); font-weight: 600; }
  .next { display: flex; flex-wrap: wrap; gap: 4px 10px; min-height: 18px; font-size: 12px; }
  .next .mono { font-size: 12px; color: var(--text-2); }
  .bad { margin: 0; font-size: 12px; color: var(--danger); }
  .months { display: flex; flex-wrap: wrap; gap: 4px; }
</style>
