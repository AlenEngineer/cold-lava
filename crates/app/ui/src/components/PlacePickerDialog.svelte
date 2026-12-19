<!--
  Where a task goes, while `app.placePicker` is open: every note and its headings (`places`,
  format.js's placesOf), narrowed by the words typed. The arrow keys move through them, Enter or a
  click picks one, Esc closes with none.
-->
<script>
  import { tick } from "svelte";
  import { app, closePlacePicker } from "../lib/store.svelte.js";
  import { SHOWN_PLACES, folderOf, matchingPlaces } from "../lib/format.js";
  import Dialog from "../lib/ui/Dialog.svelte";
  import Icon from "../lib/ui/Icon.svelte";
  import Kbd from "../lib/ui/Kbd.svelte";

  const { title, places } = app.placePicker;

  let typed = $state("");
  let at = $state(0);
  let list = $state(null);

  const found = $derived(matchingPlaces(places, typed));
  const shown = $derived(found.slice(0, SHOWN_PLACES));

  $effect(() => {
    typed;
    at = 0;
  });

  async function moveBy(n) {
    at = Math.max(0, Math.min(shown.length - 1, at + n));
    await tick();
    list?.children[at]?.scrollIntoView({ block: "nearest" });
  }

  function keys(e) {
    if (e.key === "ArrowDown" || e.key === "ArrowUp") {
      e.preventDefault();
      moveBy(e.key === "ArrowDown" ? 1 : -1);
    } else if (e.key === "Enter" && !e.isComposing) {
      e.preventDefault();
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
      bind:value={typed}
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
        class={[place.heading ? `heading d${place.depth}` : "file", i === at && "selected"]}
        role="option"
        aria-selected={i === at}
        onmousemove={() => (at = i)}
        onclick={() => closePlacePicker(place)}
      >
        {#if place.heading}
          <span class="lvl">H{place.heading.level}</span>
          <span class="t">{place.heading.text}</span>
        {:else}
          <Icon name={place.inbox ? "inbox" : "notes"} size="sm" />
          <span class="t">{place.inbox ? "Inbox" : place.label}</span>
          <span class="where mono">{place.inbox ? place.path : folderOf(place.path)}</span>
        {/if}
      </li>
    {/each}
  </ul>
  {#if found.length > SHOWN_PLACES}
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
