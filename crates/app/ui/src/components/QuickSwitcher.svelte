<!--
  Jumps to a note from anywhere, or makes one, while `app.switcher` is open: the notes the engine
  finds for the words typed (`Workspace::note_rows`), those whose title holds them first, then the
  note to make by that name. The arrow keys move through them and around the ends, Enter or a click
  takes one, Esc closes; a key pressed while the engine is answering acts on its answer. A note that
  can't be made says why here, and the switcher stays.
-->
<script>
  import { tick, untrack } from "svelte";
  import * as api from "../lib/api.js";
  import { answerTo } from "../lib/answer.svelte.js";
  import { folderOf } from "../lib/format.js";
  import { SOME_ROWS, addNamed, app, closeSwitcher, failed, jumpTo } from "../lib/store.svelte.js";
  import Dialog from "../lib/ui/Dialog.svelte";
  import Icon from "../lib/ui/Icon.svelte";
  import Kbd from "../lib/ui/Kbd.svelte";
  import Refusal from "../lib/ui/Refusal.svelte";

  let typed = $state(app.switcher.words);
  let error = $state(app.switcher.error);
  let at = $state(0);
  let making = false;
  let input = $state(null);
  let list = $state(null);

  const words = $derived(typed.trim());
  const asked = answerTo(() => words, api.notes);
  // Told once per failed ask: the toast is state this effect mustn't follow.
  $effect(() => {
    const why = asked.now?.error;
    if (why) untrack(() => failed(why));
  });

  /** How well a note's title fits the words, by what the engine found in it: all of it, its start, some of it, or none (its path or tags do). */
  function rank({ found = [] }) {
    if (!found.length) return 3;
    if (found.every((stretch) => stretch.found != null || !stretch.text.trim())) return 0;
    return found[0].found != null ? 1 : 2;
  }

  /** The notes found, best first and else in the engine's order; the last answer's while the next is out. */
  const notes = $derived((asked.last?.value ?? []).toSorted((a, b) => rank(a) - rank(b)));
  const shown = $derived(notes.slice(0, SOME_ROWS));
  /** Whether a note already goes by the words, by its title or its path. */
  const taken = $derived.by(() => {
    const name = words.toLowerCase();
    return notes.some(({ title, path }) => [title, path, path.replace(/\.md$/, "")].some((is) => is.toLowerCase() === name));
  });
  const makes = $derived(Boolean(words && asked.last?.value && !taken));
  const count = $derived(shown.length + (makes ? 1 : 0));

  async function moveBy(n) {
    if (!count) return;
    at = (at + n + count) % count;
    await tick();
    list?.children[at]?.scrollIntoView({ block: "nearest" });
  }

  async function take(i) {
    if (i < shown.length) return jumpTo(shown[i].path);
    if (!makes || making) return;
    making = true;
    error = (await addNamed(words)) ?? null;
    making = false;
    if (error) tick().then(() => input?.focus());
  }

  async function keys(e) {
    const by = { ArrowDown: 1, ArrowUp: -1, Enter: 0 }[e.key];
    if (by === undefined || e.isComposing) return;
    e.preventDefault();
    const now = await asked.latest();
    await tick();
    // The ask failed, or the switcher closed meanwhile.
    if (!now?.value) return;
    if (by) moveBy(by);
    else take(at);
  }

  function retyped() {
    at = 0;
    error = null;
  }
</script>

<Dialog title="Jump to a note" id="switcher" top class="picker" onclose={closeSwitcher} initialFocus="#switcher-input">
  <div class="find">
    <Icon name="search" size="sm" />
    <input
      bind:this={input}
      bind:value={typed}
      class="input"
      id="switcher-input"
      oninput={retyped}
      onkeydown={keys}
      placeholder="Jump to or create a note…"
      aria-label="Find or create a note"
      aria-controls="switcher-notes"
      aria-activedescendant={at < count ? `switcher-${at}` : undefined}
      spellcheck="false"
      autocomplete="off"
    />
  </div>
  <ul class="places" id="switcher-notes" role="listbox" aria-label="Notes" bind:this={list}>
    {#each shown as note, i (note.path)}
      {@render option(i, "notes", note.title, note)}
    {/each}
    {#if makes}{@render option(shown.length, "plus", `Create “${words}”`)}{/if}
  </ul>
  {#if notes.length > shown.length}
    <p class="more">There are more: type to narrow them down.</p>
  {:else if asked.now?.value && !count}
    <p class="more">No notes yet: type a name to make one.</p>
  {/if}
  {#if error}<Refusal verb="made" {error} />{/if}
  <div class="hints">
    <span><Kbd keys={["↑", "↓"]} /> choose</span>
    <span><Kbd keys="↵" /> open</span>
  </div>
</Dialog>

{#snippet option(i, glyph, text, note = null)}
  <!-- svelte-ignore a11y_click_events_have_key_events: the field's keys take a row -->
  <li
    id="switcher-{i}"
    class={["file", i === at && "selected"]}
    role="option"
    aria-selected={i === at}
    title={note?.path}
    onmousemove={() => (at = i)}
    onclick={() => take(i)}
  >
    <Icon name={glyph} size="sm" />
    <span class="t">{text}</span>
    {#if note}
      <span class="tags">{note.tags.map((tag) => `#${tag}`).join("  ")}</span>
      <span class="where mono">{folderOf(note.path)}</span>
    {/if}
  </li>
{/snippet}

<style>
  /* The tags give way before the title does. */
  .tags { flex: 0 1000 auto; min-width: 0; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; color: var(--text-3); font-size: 12px; }
</style>
