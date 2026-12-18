<!--
  When a task happens, while `app.whenPicker` is open (`d` on a task): the same pills as a new
  task's, and what saving writes as the engine says it (`api.whenWrites`), the fields as the line
  will hold them folded away. Save closes it with the When the engine last answered for, its rule
  worded; Esc closes it with nothing.
-->
<script>
  import * as api from "../lib/api.js";
  import { app, closeWhenPicker } from "../lib/store.svelte.js";
  import { NONE, today, whenSummary } from "../lib/format.js";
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
    answered = api.whenWrites(item?.id ?? null, sent).then(
      (got) => {
        if (mine !== asked) return;
        answer = got;
        cannot = null;
      },
      (error) => {
        if (mine !== asked) return;
        answer = null;
        cannot = api.problem(error);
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

<Dialog title={words || "Dates"} top class="when" onclose={() => closeWhenPicker(null)} onkeydown={keys}>
  <div class="pills">
    <DatePopover bind:value={scheduled} label="Do on" iconName="cal" tone="accent" otherDates={[due, start]} />
    <DatePopover bind:value={due} label="Deadline" iconName="alert" tone="danger" otherDates={[scheduled, start]} />
    <DatePopover bind:value={start} label="Hide until" iconName="start" tone="warn" otherDates={[scheduled, due]} />
    <TimePopover bind:times />
    <RepeatPopover bind:rule bind:whenDone bind:until anchorDay={due ?? scheduled ?? start ?? today()} {times} />
  </div>

  <div class="writes" aria-live="polite">
    {#if cannot}
      <p class="bad">{cannot}</p>
    {:else if changed}
      <p class="saves"><span class="k">Saves</span>{whenSummary(answer.when) || "No date, time or repeat"}</p>
      <details>
        <summary>As written in the note</summary>
        <div class="toks">
          {#each answer.set as tok (tok)}<span class="tok mono">{tok}</span>{/each}
          {#each answer.out as tok (tok)}<span class="tok mono gone">{tok}</span>{/each}
        </div>
      </details>
    {/if}
  </div>

  <div class="foot">
    <button type="button" class="btn primary" disabled={Boolean(cannot)} onclick={save}>Save <Kbd keys="↵" /></button>
  </div>
</Dialog>

<style>
  .pills { display: flex; flex-wrap: wrap; align-items: center; gap: 6px; }
  .writes { min-height: 20px; margin-top: 14px; font-size: 12.5px; }
  .writes p { margin: 0; }
  .saves { display: flex; gap: 10px; color: var(--text); }
  .k { color: var(--text-3); }
  .bad { color: var(--danger); }
  details { margin-top: 6px; color: var(--text-3); }
  summary { cursor: pointer; font-size: 12px; }
  .toks { display: flex; flex-wrap: wrap; gap: 4px; margin-top: 6px; }
  .tok { padding: 1px 6px; border-radius: 4px; background: var(--hover); color: var(--text-2); font-size: 12px; }
  .tok.gone { text-decoration: line-through; color: var(--text-3); }
  .foot { display: flex; justify-content: flex-end; margin-top: 16px; }
  .foot .btn[disabled] { opacity: 0.6; }
</style>
