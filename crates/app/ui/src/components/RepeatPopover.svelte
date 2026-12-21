<!--
  How a task repeats as a pill that opens a small picker. `rule` (format.js's When rule, null when
  it doesn't), `whenDone` and `until` are bindable; `anchorDay` is the day it repeats from, whose
  weekday a weekly rule falls on when it names none; `times` go into the preview. While a rule is
  set, the engine words it (`api.whenWrites`) and gives the next days up to `until`, and whether
  the repeat ends after them (`api.previewRepeat`). A monthly rule falls on the anchor's day of
  the month, or its weekday in the month (the 2nd Wednesday, the last Wednesday); a rule the
  picker can't build is kept as written. The until box reads a day typed in `dayFrom`'s words
  (`+3m`) or as the engine reads one (`2027-06-30`, `api.readDay`).
-->
<script>
  import * as api from "../lib/api.js";
  import { NONE, WEEKDAYS, dayFrom, dayOf, monthDay, sameOn, shortDate, today, weekdayOf, writtenRule } from "../lib/format.js";
  import Pill from "./Pill.svelte";

  let { rule = $bindable(null), whenDone = $bindable(false), until = $bindable(null), anchorDay = null, times = [] } = $props();

  let open = $state(false);
  let untilTyped = $state("");
  let next = $state(null);
  let cannot = $state(null);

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
  /** The until day typed: YYYY-MM-DD, "" for none, null when it isn't one, undefined while the engine reads it. */
  let untilRead = $state("");
  /** Settles once `untilRead` says what the box holds now. */
  let untilReading = Promise.resolve();
  let untilAsked = 0;

  // Words `dayFrom` reads here; any other day the engine does. Only the latest answer is drawn.
  $effect(() => {
    const text = untilTyped.trim();
    const mine = ++untilAsked;
    untilRead = undefined;
    untilReading = Promise.resolve(dayFrom(text, today()) ?? api.readDay(text)).then(
      (day) => mine === untilAsked && (untilRead = day),
      () => mine === untilAsked && (untilRead = null),
    );
  });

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

  /** The rule in a few words, for the pill. */
  const summary = $derived.by(() => {
    if (!rule) return null;
    if (writtenRule(rule)) return rule.text;
    const [, name, word] = UNITS.find(([u]) => u === rule.unit);
    const every = rule.every > 1 && word ? `Every ${rule.every} ${word}s` : name;
    const days = rule.unit === "week" && rule.days.length ? ` · ${rule.days.map((d) => WEEKDAYS[d].slice(0, 3)).join(" ")}` : "";
    const on = rule.unit === "month" && rule.on ? ` · the ${monthDay(rule.on)}` : "";
    return `${every}${days}${on}${whenDone ? " · after done" : ""}`;
  });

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
    await untilReading;
    // Null: it isn't a day. Undefined: more was typed since, and the engine is reading that.
    if (untilRead != null) until = untilRead || null;
  }

  function clear() {
    rule = null;
    whenDone = false;
    until = null;
  }

  // The engine words the rule, then says the next days from the anchor. Only the latest ask is drawn.
  let asked = 0;
  $effect(() => {
    const ask = rule && JSON.stringify([rule, times, from, until]);
    const mine = ++asked;
    next = null;
    cannot = null;
    if (!ask || !open) return;
    const sent = { ...NONE, scheduled: from, times: [...times], rule: $state.snapshot(rule) };
    const timer = setTimeout(async () => {
      try {
        const { when } = await api.whenWrites(null, sent);
        const shown = when.rule?.text ? await api.previewRepeat(when.rule.text, sent.times, from, until, 3) : { next: [], ends: false };
        if (mine === asked) next = shown;
      } catch (error) {
        if (mine === asked) cannot = api.problem(error);
      }
    }, 120);
    return () => clearTimeout(timer);
  });

  const kept = $derived(next?.next ?? []);
  const ends = $derived(next?.ends ?? false);
</script>

<Pill bind:open icon="repeat" label="Repeat" shown={summary} onclear={clear}>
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
      <label class="row">
        <span>Until</span>
        <input
          class="input"
          bind:value={untilTyped}
          onblur={settleUntil}
          onkeydown={(e) => e.key === "Enter" && (e.preventDefault(), settleUntil())}
          aria-invalid={untilRead === null}
          aria-label="Repeats until"
          placeholder="+3m, 2027-06-30"
          spellcheck="false"
          autocomplete="off"
        />
        {#if untilRead}<span class="read">{shortDate(untilRead)}</span>{/if}
      </label>
      {#if untilRead === null}<p class="bad">Try +4w, 2027-03-31 or a weekday</p>{/if}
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
  .row .read { flex: none; font-size: 12px; color: var(--accent); }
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
