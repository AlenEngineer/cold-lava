<!--
  When a task happens, while `app.whenPicker` is open (`d` on a task): the same pills as a new
  task's, and what saving writes as the engine says it (`api.whenWrites`), the fields as the line
  will hold them folded away, or that nothing changes yet. Save closes it with the When the engine
  last answered for, its rule worded; Esc closes it with nothing. A day or a time put with Enter
  hands the focus to Save, so the next Enter saves.
-->
<script>
  import * as api from "../lib/api.js";
  import { app, closeWhenPicker } from "../lib/store.svelte.js";
  import { DAY_MEANS, NONE, today, whenSummary } from "../lib/format.js";
  import Dialog from "../lib/ui/Dialog.svelte";
  import Kbd from "../lib/ui/Kbd.svelte";
  import DatePopover from "./DatePopover.svelte";
  import RepeatPopover from "./RepeatPopover.svelte";
  import TimePopover from "./TimePopover.svelte";

  const { was, item, words } = app.whenPicker;

  let scheduled = $state(was.scheduled);
  let due = $state(was.due);
  let start = $state(was.start);
  let times = $state([...was.times]);
  let rule = $state(was.rule);
  let whenDone = $state(was.when_done);
  let until = $state(was.until);

  /** The engine's last answer (`Writes`, when.rs), or why it gave none. */
  let answer = $state(null);
  let cannot = $state(null);
  let busy = $state(true);
  let saveButton = $state(null);
  const toSave = () => saveButton?.focus();
  let answered = Promise.resolve();
  let asked = 0;

  const when = $derived({
    ...NONE,
    scheduled,
    due,
    start,
    times: $state.snapshot(times),
    rule: $state.snapshot(rule),
    when_done: Boolean(rule) && whenDone,
    until: rule ? until : null,
  });
  const changed = $derived(Boolean(answer && (answer.set.length || answer.out.length)));

  $effect(() => {
    const sent = when;
    const mine = ++asked;
    busy = true;
    answered = api.whenWrites(item?.id ?? null, sent).then(
      (got) => {
        if (mine !== asked) return;
        // The engine leaves out the parts of a When that are empty.
        answer = { ...got, when: { ...NONE, ...got.when } };
        cannot = null;
        busy = false;
      },
      (error) => {
        if (mine !== asked) return;
        answer = null;
        cannot = api.problem(error);
        busy = false;
      },
    );
  });

  async function save() {
    await answered;
    if (answer) closeWhenPicker(answer.when);
  }

  function keys(e) {
    if (e.key !== "Enter" || e.target.closest?.("button, input")) return;
    e.preventDefault();
    save();
  }
</script>

<Dialog title={words || "Dates"} top class="when" initialFocus=".pill-main" onclose={() => closeWhenPicker(null)} onkeydown={keys}>
  <div class="pills">
    <DatePopover bind:value={scheduled} label="Do on" means={DAY_MEANS.scheduled} iconName="cal" tone="accent" otherDates={[due, start]} onput={toSave} />
    <DatePopover bind:value={due} label="Deadline" means={DAY_MEANS.due} iconName="alert" tone="danger" otherDates={[scheduled, start]} onput={toSave} />
    <DatePopover bind:value={start} label="Hide until" means={DAY_MEANS.start} iconName="start" tone="warn" otherDates={[scheduled, due]} onput={toSave} />
    <TimePopover bind:times onput={toSave} />
    <RepeatPopover bind:rule bind:whenDone bind:until repeats={was.repeats} anchorDay={due ?? scheduled ?? start ?? today()} {times} />
  </div>

  <div class="writes" aria-live="polite" aria-busy={busy || undefined}>
    {#if cannot}
      <p class="bad">{cannot}</p>
    {:else if changed}
      <p class="saves"><span class="k">Saves</span><span class="plain">{whenSummary(answer.when) || "No date, time or repeat"}</span></p>
      <details>
        <summary>As written in the note</summary>
        <div class="toks">
          {#each answer.set as tok (tok)}<span class="tok mono">{tok}</span>{/each}
          {#each answer.out as tok (tok)}<span class="tok mono gone">{tok}</span>{/each}
        </div>
      </details>
    {:else if answer}
      <p class="saves"><span class="k">No change yet:</span>change a day, a time or the repeat</p>
    {/if}
  </div>

  <div class="foot">
    <button type="button" class="btn primary" disabled={Boolean(cannot)} bind:this={saveButton} onclick={save}>Save <Kbd keys="↵" /></button>
  </div>
</Dialog>

<style>
  .pills { display: flex; flex-wrap: wrap; align-items: center; gap: 6px; }
  .writes {
    display: grid;
    grid-template-columns: minmax(0, 1fr);
    gap: 6px;
    min-height: 20px;
    margin-top: 14px;
    padding: 9px 12px;
    border: 1px solid var(--border);
    border-radius: 8px;
    background: var(--surface);
    font-size: 12.5px;
  }
  .writes p { margin: 0; }
  .saves { display: grid; grid-template-columns: 52px minmax(0, 1fr); gap: 12px; color: var(--text); }
  .k { color: var(--text-3); }
  .plain { font-weight: 600; }
  .bad { color: var(--danger); }
  details { margin-top: 6px; color: var(--text-3); }
  summary { cursor: pointer; font-size: 12px; }
  .toks { display: flex; flex-wrap: wrap; gap: 4px; margin-top: 6px; }
  .tok { padding: 1px 6px; border-radius: 4px; background: var(--hover); color: var(--text-2); font-size: 12px; overflow-wrap: anywhere; }
  .tok.gone { text-decoration: line-through; color: var(--text-3); }
  .foot { display: flex; justify-content: flex-end; margin-top: 16px; padding-top: 10px; border-top: 1px solid var(--border); }
  .foot .btn[disabled] { opacity: 0.6; }
</style>
