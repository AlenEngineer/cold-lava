<!--
  The new-task dialog, while `app.newTask` is open: the task's words, then a bar of pills for its
  days, time, repeat and priority, and where it goes. Enter adds it and closes; Shift+Enter adds it
  and stays to add subtasks under it.

  In Subtasks mode (`parents` not empty: after Shift+Enter, or opened on a task with `a`) each
  task goes under the last of `parents`, shown with the subtasks added so far. Enter adds a sibling
  and stays; Shift+Enter adds one and goes under it; Shift+Tab goes back up; Enter with no words,
  Esc or Done closes. A subtask's line never gets the `start:` it inherits: the engine reads it
  from its ancestors, so the dialog only says so, as the engine answers for the days picked.
-->
<script>
  import { tick, untrack } from "svelte";
  import * as api from "../lib/api.js";
  import { answerTo } from "../lib/answer.svelte.js";
  import { addTask, app, closeNewTask, failed, keepEditing, openPlacePicker } from "../lib/store.svelte.js";
  import { DAY_MEANS, NONE, PRIORITIES, plain, priorityGlyph, sentence, shortDate, today } from "../lib/format.js";
  import Dialog from "../lib/ui/Dialog.svelte";
  import Icon from "../lib/ui/Icon.svelte";
  import Kbd from "../lib/ui/Kbd.svelte";
  import Refusal from "../lib/ui/Refusal.svelte";
  import Select from "../lib/ui/Select.svelte";
  import DatePopover from "./DatePopover.svelte";
  import RepeatPopover from "./RepeatPopover.svelte";
  import TimePopover from "./TimePopover.svelte";
  import UnsavedBar from "./UnsavedBar.svelte";

  const opened = app.newTask;
  const { inbox, inboxLabel, daily, fresh, refusing } = opened;

  /** The tasks being added under, outermost first: `{ id, path, text, children }`. */
  let parents = $state(opened.parent ? [{ id: opened.parent.id, path: opened.parent.path, text: plain(opened.parent), children: [] }] : []);
  let text = $state("");
  let scheduled = $state(null);
  let due = $state(null);
  let start = $state(null);
  let times = $state([]);
  let rule = $state(null);
  let whenDone = $state(false);
  let until = $state(null);
  let priority = $state("");
  /** Where a top-level task goes: `{ to, label }` from the place picker, null for the inbox. */
  let place = $state(null);
  let error = $state(null);
  let shake = $state(false);
  let adding = $state(false);
  let input = $state(null);
  /** The note open in the editor has unsaved text to settle first: the task goes there, or the window is closing. */
  const asked = $derived(Boolean(app.editor?.pendingLeave));

  const cur = $derived(parents.at(-1) ?? null);
  /**
   * The day the subtask, with the days picked, waits until for the tasks above it, as the engine
   * says (query.rs `starts_under`) for the level and the days on screen; null when it doesn't, or
   * while the engine hasn't answered for them.
   */
  const under = (parent, scheduled, due, start) => (parent ? [parent.path, parent.id, scheduled, due, start] : null);
  const inheritance = answerTo(
    () => under(cur, scheduled, due, start),
    ([path, item, scheduled, due, start]) => api.startsUnder(path, item, { ...NONE, scheduled, due, start }),
    opened.parent ? { to: under(opened.parent, null, null, null), value: opened.parentStart } : null,
  );
  const inherited = $derived(inheritance.now?.value ?? null);
  // Told once per failed ask: the toast is state this effect mustn't follow.
  $effect(() => {
    const error = inheritance.now?.error;
    if (error) untrack(() => failed(error));
  });
  /** The repeat picked, as the engine words it for its pill (when.rs `When`). */
  const worded = answerTo(
    () => (rule ? { ...NONE, rule: $state.snapshot(rule), when_done: whenDone } : null),
    (picked) => api.whenWrites(null, picked).then(({ when }) => when),
  );
  const priorities = PRIORITIES.map((p) => ({ value: p, label: p ? p[0].toUpperCase() + p.slice(1) : "Priority", icon: priorityGlyph(p), muted: !p }));

  const focus = () => tick().then(() => input?.focus());

  function reset() {
    text = "";
    scheduled = due = start = until = rule = null;
    times = [];
    whenDone = false;
    priority = "";
    error = null;
  }

  function nudge(said) {
    error = said;
    shake = false;
    requestAnimationFrame(() => (shake = true));
    focus();
  }

  async function submit(deeper = false) {
    if (adding) return;
    const words = text.trim();
    if (!words) {
      if (cur && !deeper) return closeNewTask();
      return nudge({ reason: "Type what needs doing first" });
    }
    const when = { ...NONE, scheduled, due, start, times: $state.snapshot(times), rule: $state.snapshot(rule), when_done: Boolean(rule) && whenDone, until: rule ? until : null };
    const to = cur ? { path: cur.path, at: { at: "under", item: cur.id } } : (place?.to ?? null);
    const label = cur ? `“${cur.text}”` : (place?.label ?? inboxLabel);
    adding = true;
    const result = await addTask({ text: words, place: to, label, when, priority });
    adding = false;
    if (result.error) return nudge(result.error);
    const made = result.item;
    if (!cur && !deeper) return closeNewTask();
    if (cur) cur.children.push(plain(made));
    if (deeper) parents.push({ id: made.id, path: made.path, text: plain(made), children: [] });
    reset();
    focus();
  }

  function up() {
    if (parents.length > 1) parents.pop();
    focus();
  }

  async function choosePlace() {
    if (cur) return;
    const picked = await openPlacePicker({ title: "Add the task to", near: opened.near, inbox }).catch(failed);
    if (picked !== undefined && picked !== null) place = picked.to ? picked : null;
    focus();
  }

  /** Esc while asked puts the question away, as in the note, and keeps the dialog. */
  function answer(e) {
    if (e.key !== "Escape" || !asked) return;
    e.preventDefault();
    e.stopPropagation();
    keepEditing();
  }

  function keys(e) {
    if (e.key === "Enter" && !e.isComposing) {
      e.preventDefault();
      submit(e.shiftKey);
    } else if (e.key === "Tab" && e.shiftKey && parents.length > 1) {
      e.preventDefault();
      up();
    } else if (e.key === "ArrowDown" && !cur) {
      e.preventDefault();
      choosePlace();
    }
  }
</script>

<Dialog title={cur ? "Subtasks" : "New task"} top class="compose" onclose={closeNewTask} initialFocus="#new-text" onkeydown={answer}>
  {#if cur}
    <div class="outline">
      <div class="parent">
        <span class="box"></span>
        <strong>{cur.text}</strong>
        {#if parents.length > 1}
          <button type="button" class="btn ghost up" title="Back up a level" onclick={up}>← Up <Kbd keys={["Shift", "Tab"]} /></button>
        {/if}
      </div>
      {#each cur.children as child, i (i)}
        <div class="child"><span class="box"></span><span>{child}</span></div>
      {/each}
      <div class="child next"><span class="box dashed"></span><span>{text.trim() || "next subtask…"}</span></div>
    </div>
    {#if inherited}
      <div class="inherits"><Icon name="start" size="sm" />Inherits Hide until {shortDate(inherited)}</div>
    {/if}
  {/if}

  <input
    bind:this={input}
    bind:value={text}
    class={["input", shake && "shake"]}
    id="new-text"
    placeholder={cur ? "Subtask" : "What needs doing?"}
    aria-label={cur ? `Subtask of ${cur.text}` : "Task"}
    spellcheck="false"
    autocomplete="off"
    readonly={asked}
    onkeydown={keys}
    oninput={() => (error = null)}
  />

  <div class="pills">
    <DatePopover bind:value={scheduled} label="Do on" means={DAY_MEANS.scheduled} iconName="cal" tone="accent" otherDates={[due, start]} onput={focus} />
    <DatePopover bind:value={due} label="Deadline" means={DAY_MEANS.due} iconName="alert" tone="danger" otherDates={[scheduled, start]} onput={focus} />
    <DatePopover bind:value={start} label="Hide until" means={DAY_MEANS.start} iconName="start" tone="warn" otherDates={[scheduled, due]} onput={focus} />
    <TimePopover bind:times onput={focus} />
    <RepeatPopover bind:rule bind:whenDone bind:until worded={worded.now} anchorDay={due ?? scheduled ?? start ?? today()} {times} />
    <Select bind:value={priority} options={priorities} compact ariaLabel="Priority" />
    {#if cur}
      <span class="dest under" title={cur.path}><Icon name="notes" size="sm" /><span class="t">under {cur.text}</span></span>
    {:else}
      <button type="button" class="dest" title="Goes to (↓)" onclick={choosePlace}
        ><Icon name={place ? "notes" : "inbox"} size="sm" /><span class="t">{place?.label ?? inboxLabel}</span
        >{#if place || inbox}<span class="path mono">{place ? place.to.path : inbox}</span>{/if}{#if !place && fresh}<span class="tag">new note</span
          >{/if}{#if !place && !inbox}<span class="tag refused">refused</span>{/if}</button
      >
    {/if}
  </div>

  {#if !cur && !place}
    {#if inbox}
      <p class="tip">The inbox is {daily ? "today's daily note" : "the note new tasks go to"}, unless you pick another place.</p>
    {:else}
      <p class="tip refused">{refusing.map(sentence).join(" ")} Pick another place.</p>
    {/if}
  {/if}

  {#if asked}
    <div class="asked"><UnsavedBar of={app.editor.title} /></div>
  {:else if error}
    <Refusal verb="added" {error} />
  {/if}

  <div class="foot">
    {#if cur}<button type="button" class="btn ghost" onclick={closeNewTask}>Done</button>{/if}
    <button type="button" class="btn" disabled={adding} onclick={() => submit(true)}>{cur ? "Add & nest" : "Add & subtasks"} <Kbd keys={["⇧", "↵"]} /></button>
    <button type="button" class="btn primary" disabled={adding} onclick={() => submit(false)}>{cur ? "Add subtask" : "Add task"} <Kbd keys="↵" /></button>
  </div>
</Dialog>

<style>
  .outline {
    display: grid;
    gap: 5px;
    margin-bottom: 10px;
    padding: 10px 12px;
    border: 1px solid var(--border);
    border-radius: 8px;
    background: var(--surface);
    font-size: 13px;
  }
  .parent, .child { display: flex; align-items: center; gap: 8px; min-width: 0; }
  .parent strong, .child span:last-child { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .child { padding-left: 20px; color: var(--text-2); }
  .child.next { color: var(--text-3); }
  .box { flex: none; width: 13px; height: 13px; border-radius: 3px; border: 1.5px solid var(--border-strong); }
  .box.dashed { border-style: dashed; border-color: var(--accent); }
  .up { margin-left: auto; height: 22px; padding: 0 6px; font-size: 12px; }
  .inherits {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    margin-bottom: 10px;
    padding: 3px 9px;
    border-radius: 12px;
    background: var(--warn-soft);
    color: var(--warn);
    font-size: 12px;
  }
  #new-text { height: 38px; font-size: 15px; }
  .shake { animation: shake 320ms ease; }
  .pills { display: flex; flex-wrap: wrap; align-items: center; gap: 6px; margin-top: 12px; }
  .pills :global(.ui-select.compact) { height: 28px; border-radius: 14px; border-color: var(--border); background: transparent; }
  .dest {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    min-height: 28px;
    max-width: 100%;
    margin-left: auto;
    padding: 4px 10px;
    border: 1px solid var(--border);
    border-radius: 14px;
    background: transparent;
    color: var(--text-2);
    font: inherit;
    font-size: 12.5px;
    text-align: left;
    cursor: pointer;
  }
  .dest :global(.icon:first-child) { color: var(--accent); }
  .dest .t { font-weight: 600; }
  /* Where the task goes is read before Enter: a long name takes another line, never an ellipsis. */
  button.dest { flex-wrap: wrap; row-gap: 2px; }
  button.dest .t, button.dest .path { min-width: 0; overflow-wrap: anywhere; }
  button.dest:hover { border-color: var(--border-strong); color: var(--text); }
  button.dest:focus-visible { outline: 2px solid color-mix(in srgb, var(--accent) 60%, transparent); outline-offset: -1px; border-color: var(--accent); }
  .dest.under { height: 28px; cursor: default; }
  .dest.under .t { min-width: 0; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .tag { flex: none; padding: 0 6px; border-radius: 8px; background: var(--accent-soft); color: var(--accent); font-size: 11px; }
  .tag.refused { background: var(--warn-soft); color: var(--warn); }
  .dest .path { color: var(--text-3); font-size: 11.5px; }
  .tip { margin: 8px 2px 0; color: var(--text-3); font-size: 12px; }
  .tip.refused { color: var(--warn); }
  .asked { margin-top: 12px; border-radius: 8px; overflow: hidden; }
  .foot { display: flex; justify-content: flex-end; gap: 8px; margin-top: 16px; flex-wrap: wrap; }
  .foot .btn[disabled] { opacity: 0.6; }
</style>
