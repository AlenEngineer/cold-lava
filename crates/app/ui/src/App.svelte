<script>
  import { onMount } from "svelte";
  import {
    ACTIONS,
    act,
    app,
    back,
    closeFirstRun,
    closeSwitcher,
    dialogOpen,
    dropsIntoNote,
    dismissWarnings,
    enterNote,
    external,
    go,
    init,
    keepOpen,
    move,
    noRedo,
    openNewNote,
    openNote,
    openSettings,
    openSwitcher,
    pickedRow,
    refresh,
    saveEditor,
    startEditing,
    stopEditing,
    syncSelection,
    travel,
  } from "./lib/store.svelte.js";
  import Sidebar from "./components/Sidebar.svelte";
  import FirstRun from "./components/FirstRun.svelte";
  import SettingsDialog from "./components/SettingsDialog.svelte";
  import ShortcutsDialog from "./components/ShortcutsDialog.svelte";
  import DeleteNoteDialog from "./components/DeleteNoteDialog.svelte";
  import NotePathDialog from "./components/NotePathDialog.svelte";
  import QuickSwitcher from "./components/QuickSwitcher.svelte";
  import NewTaskDialog from "./components/NewTaskDialog.svelte";
  import WhenDialog from "./components/WhenDialog.svelte";
  import PlacePickerDialog from "./components/PlacePickerDialog.svelte";
  import Toasts from "./lib/ui/Toasts.svelte";
  import ContextMenu from "./lib/ui/ContextMenu.svelte";
  import AgendaView from "./views/AgendaView.svelte";
  import DayView from "./views/DayView.svelte";
  import NotesView from "./views/NotesView.svelte";
  import QueryView from "./views/QueryView.svelte";
  import HistoryView from "./views/HistoryView.svelte";
  import MapView from "./views/MapView.svelte";

  let gPending = $state(false);
  let gTimer = 0;

  function setGPending(on) {
    clearTimeout(gTimer);
    gPending = on;
    if (on) gTimer = setTimeout(() => (gPending = false), 1500);
  }

  function enter() {
    if (app.view !== "notes") {
      const row = pickedRow();
      if (row?.dataset.path) openNote(row.dataset.path, row.dataset.item || null);
    } else {
      enterNote();
    }
  }

  function escapeKey() {
    if (app.editor) return stopEditing();
    dismissWarnings();
    if (app.view !== "notes") return;
    if (app.inNote) {
      app.inNote = false;
      syncSelection();
    } else if (app.back) {
      back();
    }
  }

  function find() {
    if (app.view === "query") return document.getElementById("q-text")?.focus();
    go("notes").then(() => document.getElementById("search")?.focus());
  }

  const ACTION_KEYS = Object.fromEntries(
    Object.entries(ACTIONS).flatMap(([name, action]) => action.keys.map((key) => [key, () => act(name)])),
  );

  const KEYS = {
    g: () => setGPending(true),
    "?": () => (app.keysOpen = true),
    ",": () => openSettings(),
    "/": find,
    j: () => move(1),
    ArrowDown: () => move(1),
    k: () => move(-1),
    ArrowUp: () => move(-1),
    o: () => external("obsidian"),
    e: () => external("editor"),
    i: () => startEditing(),
    N: () => openNewNote(),
    Enter: enter,
    Escape: escapeKey,
    "Alt+ArrowLeft": () => travel(-1),
    "Alt+ArrowRight": () => travel(1),
    ...ACTION_KEYS,
  };

  const keyName = (e) => `${e.altKey ? "Alt+" : ""}${e.shiftKey && e.key.length > 1 ? "Shift+" : ""}${e.key}`;

  function inField(e) {
    const field = e.target;
    if (field.closest("#note-text")) {
      // Esc while an input method composes a character is that character's.
      if (e.key !== "Escape" || e.isComposing) return;
      e.preventDefault();
      stopEditing();
    } else if (e.key === "Escape") {
      e.preventDefault();
      if (field.id === "search" && field.value) {
        field.value = "";
        app.search = "";
        refresh();
      } else {
        field.blur();
      }
    } else if (field.id === "search" && (e.key === "Enter" || e.key === "ArrowDown")) {
      e.preventDefault();
      field.blur();
      if (e.key === "Enter") enter();
    }
  }

  function onKeydown(e) {
    if (e.defaultPrevented) return;
    if ((e.ctrlKey || e.metaKey) && !e.altKey && ["k", "p"].includes(e.key.toLowerCase())) {
      e.preventDefault();
      return app.switcher ? closeSwitcher() : openSwitcher();
    }
    if (dialogOpen() || app.keysOpen) return;
    if (app.firstRun) {
      if (e.key === "Escape" && (app.askingClose || app.ws)) {
        e.preventDefault();
        if (app.askingClose) keepOpen();
        else closeFirstRun();
      }
      return;
    }
    const field = e.target?.matches?.("input, select, textarea, [contenteditable]");
    if ((e.ctrlKey || e.metaKey) && !e.altKey && e.key === ",") {
      e.preventDefault();
      return openSettings();
    }
    if ((e.ctrlKey || e.metaKey) && !e.altKey && e.key.toLowerCase() === "z" && !field) {
      e.preventDefault();
      return e.shiftKey ? noRedo() : act("undo");
    }
    if ((e.ctrlKey || e.metaKey) && !e.altKey && e.key.toLowerCase() === "s" && app.editor) {
      e.preventDefault();
      return saveEditor();
    }
    if (e.ctrlKey || e.metaKey) return;
    if (field) return inField(e);
    if (gPending) {
      setGPending(false);
      const view = { n: "notes", a: "agenda", d: "day", q: "query", h: "history", m: "map" }[e.key];
      if (view) {
        e.preventDefault();
        go(view);
      }
      return;
    }
    if ((e.key === " " || e.key === "Enter") && e.target?.closest?.("button")) return;
    const name = keyName(e);
    if (app.view === "day" && (name === "Alt+ArrowUp" || name === "Alt+ArrowDown")) return;
    // History's arrows pick a day; the map's arrows and Enter are its own. Enter in History opens the picked note.
    if ((app.view === "history" || app.view === "map") && e.key.startsWith("Arrow")) return;
    if (app.view === "map" && e.key === "Enter") return;
    const run = KEYS[name];
    if (run) {
      e.preventDefault();
      run();
    }
  }

  function onMouseup(e) {
    if (e.button !== 3 && e.button !== 4) return;
    e.preventDefault();
    if (!dialogOpen() && !app.keysOpen && !app.firstRun && app.ws) travel(e.button === 3 ? -1 : 1);
  }

  function onAppMousedown(e) {
    if (e.target?.closest?.("button")) e.preventDefault();
  }

  onMount(() => {
    init();
  });
</script>

<svelte:window onkeydown={onKeydown} onmouseup={onMouseup} />

{#if app.ws || app.opening}
  <!-- svelte-ignore a11y_no_static_element_interactions (it only keeps a button pressed with the mouse from taking the focus off the picked row) -->
  <div class="app" id="app" onmousedown={onAppMousedown}>
    {#if app.ws}
      <Sidebar />
    {/if}
    <main class="main" id="main" data-view={app.view}>
      {#if !app.summary}
        <p class="pick">Opening {app.opening ?? app.ws?.root ?? ""}…</p>
      {:else if app.view === "agenda"}
        <AgendaView />
      {:else if app.view === "day"}
        <DayView />
      {:else if app.view === "notes"}
        <NotesView />
      {:else if app.view === "query"}
        <QueryView />
      {:else if app.view === "history"}
        <HistoryView />
      {:else if app.view === "map"}
        <MapView />
      {/if}
    </main>
  </div>
{/if}

<FirstRun />
<SettingsDialog />
<ShortcutsDialog />

{#if app.newNote || app.renameNote}
  <NotePathDialog />
{/if}

{#if app.switcher}
  <QuickSwitcher />
{/if}

{#if app.deleteNote}
  <DeleteNoteDialog />
{/if}

{#if app.newTask}
  <NewTaskDialog />
{/if}

{#if app.whenPicker}
  <WhenDialog />
{/if}

{#if app.placePicker}
  <PlacePickerDialog />
{/if}

<ContextMenu />
<Toasts />

{#if app.dropping}
  <div class="drop" id="drop"><p>{dropsIntoNote() ? "Drop an image to add it to the note, or a folder to open it" : "Drop a folder to open it"}</p></div>
{/if}

{#if gPending}
  <div class="gpending" id="gpending">
    <span><kbd>n</kbd> Notes</span>
    <span><kbd>a</kbd> Agenda</span>
    <span><kbd>d</kbd> Day</span>
    <span><kbd>q</kbd> Query</span>
    <span><kbd>h</kbd> History</span>
    <span><kbd>m</kbd> Map</span>
  </div>
{/if}
