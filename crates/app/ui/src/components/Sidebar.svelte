<!--
  The window's left column: the mine open (a click opens or makes another), ways to
  jump to a note and to make a note or a task, the views
  with the agenda's overdue-and-today count and the number of notes, and at its foot whether lode
  is watching the mine for changes, Settings and the list of keys.
-->
<script>
  import { app, chooseMine, go, openNewNote, openNewTask, openSettings, openSwitcher } from "../lib/store.svelte.js";
  import { plural } from "../lib/format.js";
  import Icon from "../lib/ui/Icon.svelte";
  import Kbd from "../lib/ui/Kbd.svelte";

  /** Each view's key after `g`. */
  const KEYS = { notes: "n", agenda: "a", day: "d", query: "q", history: "h", map: "m" };

  const tally = $derived(app.agenda?.tally ?? { overdue: 0, today: 0 });
  const due = $derived(tally.overdue + tally.today);
  const notes = $derived(app.summary?.notes ?? 0);
  const unwatched = $derived(app.ws?.unwatched ?? null);
  const watching = $derived(
    unwatched
      ? "Not watching for changes"
      : notes
        ? `Watching · ${plural(notes, "note")}, ${plural(app.summary?.tasks ?? 0, "task")}`
        : "Watching · no notes",
  );
</script>

<aside class="sidebar" aria-label="lode">
  <div class="brand"><Icon name="logo" class="logo" /><span>lode</span></div>
  <button
    class="workspace"
    id="ws"
    type="button"
    title={`${app.ws?.root ?? ""}\nOpen another folder`}
    onclick={chooseMine}
  >
    <span class="name"><Icon name="folder" size="sm" /><span>{app.ws?.name ?? ""}</span></span>
    <span class="path mono">{app.ws?.root ?? ""}</span>
  </button>
  <div class="side-quick">
    <button class="jump" id="quick-open" type="button" title="Jump to note (Ctrl+K)" onclick={() => openSwitcher()}>
      <Icon name="search" /><span class="label">Quick jump</span><Kbd keys={["Ctrl", "K"]} />
    </button>
    <button id="new-note-side" type="button" title="New note (N)" onclick={openNewNote}>
      <Icon name="edit" /><span class="label">New note</span><Kbd keys="N" />
    </button>
    <button id="new-task" type="button" title="New task (n)" onclick={() => openNewTask()}>
      <Icon name="plus" /><span class="label">New task</span><Kbd keys="n" />
    </button>
  </div>
  <nav class="nav" aria-label="Views">
    {#each app.prefs.views as { id: view, name } (view)}
      <button
        type="button"
        title="{name} (g {KEYS[view]})"
        aria-current={app.view === view ? "page" : "false"}
        onclick={() => go(view)}
      >
        <Icon name={view} /><span class="label">{name}</span>
        {#if view === "agenda"}
          <span class={["count", tally.overdue > 0 && "alert"]} data-count="agenda" title="{tally.overdue} overdue, {tally.today} today">{due || ""}</span>
        {:else if view === "notes"}
          <span class="count" data-count="notes">{notes ? notes.toLocaleString() : ""}</span>
        {:else}
          <span class="count"></span>
        {/if}
        <span class="keys"><kbd>g</kbd><kbd>{KEYS[view]}</kbd></span>
      </button>
    {/each}
  </nav>
  <div class="side-foot">
    <div class="watch" title={unwatched ?? ""}>
      <span class={["dot", unwatched && "off"]}></span><span class="txt">{watching}</span>
    </div>
    <div class="side-actions">
      <button class="keys-btn" type="button" id="settings-open" title="Settings (,)" onclick={() => openSettings()}>
        <Icon name="settings" size="sm" /><span class="txt">Settings</span><kbd class="txt">,</kbd>
      </button>
      <button class="keys-btn" type="button" id="keys-open" title="Keyboard shortcuts (?)" onclick={() => (app.keysOpen = true)}>
        <Icon name="keyboard" size="sm" /><span class="txt">Shortcuts</span><kbd class="txt">?</kbd>
      </button>
    </div>
  </div>
</aside>

<style>
  .count:empty { display: none; }
</style>
