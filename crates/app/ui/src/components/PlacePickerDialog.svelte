<!--
  Where a task goes, while `app.placePicker` is open: the places the engine lists (places.rs), every
  note and its sections, narrowed to those that hold the words typed, asked again at each word. The
  arrow keys move through them, Enter or a click picks one, Esc closes with none; a key pressed
  while the engine is answering acts on its answer.
-->
<script>
  import { tick } from "svelte";
  import * as api from "../lib/api.js";
  import { app, closePlacePicker, failed } from "../lib/store.svelte.js";
  import { folderOf } from "../lib/format.js";
  import Dialog from "../lib/ui/Dialog.svelte";
  import Icon from "../lib/ui/Icon.svelte";
  import Kbd from "../lib/ui/Kbd.svelte";

  const { title, request, listed } = app.placePicker;

  let answer = $state(listed);
  let at = $state(0);
  let list = $state(null);
  // Each ask's number, and the last one until its answer is in.
  let asked = 0;
  let pending = null;

  const shown = $derived(answer.places);

  function ask(words) {
    const n = ++asked;
    pending = api
      .places({ ...request, words })
      .then((got) => {
        if (n !== asked) return;
        answer = got;
        at = 0;
      })
      .catch(failed)
      .finally(() => {
        if (n === asked) pending = null;
      });
  }

  /** Once the engine has answered the words typed last. */
  async function answered() {
    while (pending) await pending;
  }

  async function moveBy(n) {
    at = Math.max(0, Math.min(shown.length - 1, at + n));
    await tick();
    list?.children[at]?.scrollIntoView({ block: "nearest" });
  }

  async function keys(e) {
    if (e.key === "ArrowDown" || e.key === "ArrowUp") {
      e.preventDefault();
      const by = e.key === "ArrowDown" ? 1 : -1;
      await answered();
      moveBy(by);
    } else if (e.key === "Enter" && !e.isComposing) {
      e.preventDefault();
      await answered();
      if (shown[at]) closePlacePicker(shown[at]);
    }
  }
</script>

<Dialog {title} top class="picker" onclose={() => closePlacePicker(null)} initialFocus="#pick-filter">
  <div class="find">
    <Icon name="search" size="sm" />
    <input
      class="input"
      id="pick-filter"
      oninput={(e) => ask(e.currentTarget.value)}
      onkeydown={keys}
      placeholder="Find a note or heading"
      aria-label="Find a note or heading"
      aria-controls="pick-places"
      aria-activedescendant={shown[at] ? `place-${at}` : undefined}
      spellcheck="false"
      autocomplete="off"
    />
  </div>
  <ul class="places" id="pick-places" role="listbox" aria-label="Places" bind:this={list}>
    {#each shown as place, i (place)}
      <!-- svelte-ignore a11y_click_events_have_key_events: the filter field's keys pick a place -->
      <li
        id="place-{i}"
        class={[place.heading ? `heading d${place.heading.depth}` : "file", i === at && "selected"]}
        role="option"
        aria-selected={i === at}
        onmousemove={() => (at = i)}
        onclick={() => closePlacePicker(place)}
      >
        {#if place.heading}
          <span class="lvl">H{place.heading.level}</span>
          <span class="t">{place.heading.text}</span>
        {:else}
          <Icon name={place.to ? "notes" : "inbox"} size="sm" />
          <span class="t">{place.to ? place.label : "Inbox"}</span>
          <span class="where mono">{place.to ? folderOf(place.path) : place.path}</span>
        {/if}
      </li>
    {/each}
  </ul>
  {#if answer.more}
    <p class="more">There are more: type to narrow them down.</p>
  {:else if !shown.length}
    <p class="more">No note or heading holds those words.</p>
  {/if}
  <div class="hints">
    <span><Kbd keys={["↑", "↓"]} /> choose</span>
    <span><Kbd keys="↵" /> put it there</span>
  </div>
</Dialog>

<style>
  .find { position: relative; margin-bottom: 8px; }
  .find :global(.icon) { position: absolute; left: 10px; top: 50%; transform: translateY(-50%); color: var(--text-3); }
  .find .input { padding-left: 32px; }
  .hints { display: flex; gap: 14px; margin-top: 10px; padding-top: 10px; border-top: 1px solid var(--border); color: var(--text-3); font-size: 12px; }
</style>
