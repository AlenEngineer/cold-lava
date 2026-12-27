<!--
  The first-run screen, while `app.firstRun` is set: open a mine that exists (typed, browsed for,
  or one opened before), or make a new one from a name and a folder. When the last try failed it
  says why, and offers to make the folder a mine when that is what it lacks. While `app.held` keeps
  unsaved text it names the note, and asks before the window closes over it.
-->
<script>
  import { Tabs } from "bits-ui";
  import { tick, untrack } from "svelte";
  import { fade, fly } from "svelte/transition";
  import * as api from "../lib/api.js";
  import {
    app,
    closeFirstRun,
    closeWindow,
    createMine,
    defaultMinesDir,
    joinFolder,
    keepOpen,
    openFirstRun,
    openFolder,
    recentMines,
  } from "../lib/store.svelte.js";
  import Icon from "../lib/ui/Icon.svelte";
  import Kbd from "../lib/ui/Kbd.svelte";

  const fr = $derived(app.firstRun);

  /** The folder typed on the open tab: what the last try was, until the person types. */
  let path = $derived(app.firstRun?.path ?? "");
  let name = $state("");
  let dir = $state("");
  let newError = $state("");
  let creating = $state(false);

  let pathInput = $state(null);
  let nameInput = $state(null);

  const recent = $derived(recentMines());
  const parent = $derived(dir.trim() || defaultMinesDir());
  const preview = $derived(
    name.trim() ? `Creates ${joinFolder(parent, name)} with .lode.toml` : `Enter a name to create a mine in ${parent}`,
  );

  // Each time the screen opens, its tab changes or its question about closing goes, the tab's first
  // field takes the focus; the question keeps it on its own button.
  $effect(() => {
    const tab = fr?.tab;
    if (!tab || app.askingClose) return;
    if (tab === "new")
      untrack(() => {
        if (!dir.trim()) dir = defaultMinesDir();
        newError = "";
      });
    tick().then(() => {
      const input = tab === "new" ? nameInput : pathInput;
      input?.focus();
      input?.select();
    });
  });

  function submitOpen(e) {
    e.preventDefault();
    const folder = path.trim();
    if (folder) openFolder(folder);
    else openFirstRun({ path: "", why: "Type the path of the folder your notes are in." });
  }

  async function browseOpen() {
    try {
      const chosen = await api.pickFolder("Open a mine", path.trim() || defaultMinesDir());
      if (chosen) openFolder(chosen);
    } catch (error) {
      openFirstRun({ path: path.trim(), why: api.problem(error), tab: "open" });
    }
  }

  async function browseNew() {
    try {
      const chosen = await api.pickFolder("Choose location for new mine", parent);
      if (chosen) dir = chosen;
    } catch (error) {
      newError = api.problem(error);
    }
  }

  async function submitNew(e) {
    e.preventDefault();
    if (!name.trim()) {
      newError = "Give your new mine a name first.";
      nameInput?.focus();
      return;
    }
    newError = "";
    creating = true;
    const result = await createMine(joinFolder(parent, name));
    creating = false;
    if (result?.error) newError = result.error;
  }
</script>

{#if fr}
  <section class="firstrun" id="firstrun" aria-label="Choose or create a mine" transition:fade={{ duration: 140 }}>
    <div class="fr" in:fly={{ y: 8, duration: 180 }}>
      <div class="brand"><Icon name="logo" class="logo" /><span>lode</span></div>
      <h1>Open or create a mine</h1>
      <p class="lead">
        A mine is the folder you keep your Markdown notes in. lode shows their tasks, headings and links, so you can
        see what's due and count what you've done. Create a new one here or open an existing mine.
      </p>

      {#if app.askingClose && app.held.length}
        <div class="edit-notice" role="alert">
          <Icon name="alert" size="sm" /><span
            ><b>Closing loses the unsaved text</b> in {app.held.map((h) => `“${h.editor.title}”`).join(", ")}</span
          >
          <div class="acts">
            <button class="btn primary" type="button" {@attach (button) => button.focus()} onclick={keepOpen}>Keep open<Kbd keys="Esc" /></button>
            <button class="btn" type="button" onclick={closeWindow}>Close anyway</button>
          </div>
        </div>
      {:else if app.held.length}
        <div class="edit-notice" role="status">
          <Icon name="alert" size="sm" /><span
            >{#each app.held as h, i (h.root)}{#if i}{" "}{/if}<b>Unsaved text in “{h.editor.title}”</b> is kept while lode stays open. Open <span class="mono">{h.root}</span> again to get it back.{/each}</span
          >
        </div>
      {/if}

      <Tabs.Root value={fr.tab} onValueChange={(tab) => app.firstRun && (app.firstRun.tab = tab)}>
        <Tabs.List class="seg fr-tabs tabs-seg" aria-label="Open or create a mine">
          <Tabs.Trigger value="open">Open existing</Tabs.Trigger>
          <Tabs.Trigger value="new">New mine</Tabs.Trigger>
        </Tabs.List>

        <Tabs.Content value="open" tabindex={-1}>
          <form autocomplete="off" onsubmit={submitOpen}>
            <label for="fr-path">Folder</label>
            <div class="line">
              <input
                class="input"
                id="fr-path"
                placeholder="~/Documents/Notes"
                spellcheck="false"
                aria-invalid={Boolean(fr.why)}
                bind:value={path}
                bind:this={pathInput}
              />
              <button class="btn" type="button" title="Choose a folder" onclick={browseOpen}>Browse…</button>
              <button class="btn primary" type="submit">Open</button>
            </div>
            <div class="err" id="fr-err" role="alert">
              {#if fr.why}
                <Icon name="alert" size="sm" /><span>{fr.why}</span>{#if fr.canInit}
                  <button class="btn fr-init-btn" type="button" onclick={() => createMine(fr.path.trim())}>Make it a mine</button>
                {/if}
              {/if}
            </div>
            {#if recent.length}
              <div class="fr-recent">
                <span class="muted">Recent</span>
                <div class="fr-recent-list">
                  {#each recent as mine (mine)}
                    <button type="button" class="chip mono" title="Open {mine}" onclick={() => openFolder(mine)}>{mine}</button>
                  {/each}
                </div>
              </div>
            {/if}
          </form>
        </Tabs.Content>

        <Tabs.Content value="new" tabindex={-1}>
          <form class="create" autocomplete="off" onsubmit={submitNew}>
            <label for="fr-new-name">Name</label>
            <input class="input" id="fr-new-name" placeholder="Notes" spellcheck="false" bind:value={name} bind:this={nameInput} />
            <label for="fr-new-dir">Location</label>
            <div class="line">
              <input class="input" id="fr-new-dir" placeholder={defaultMinesDir()} spellcheck="false" bind:value={dir} />
              <button class="btn" type="button" title="Choose parent folder" onclick={browseNew}>Browse…</button>
            </div>
            <div class="fr-preview mono">{preview}</div>
            <div class="fr-submit">
              <button class="btn primary" type="submit" disabled={creating}><Icon name="plus" size="sm" />Create mine</button>
            </div>
            <div class="err" role="alert">
              {#if newError}<Icon name="alert" size="sm" /><span>{newError}</span>{/if}
            </div>
          </form>
        </Tabs.Content>
      </Tabs.Root>

      <div class="try">
        Or drop a folder onto this window.
        {#if app.ws}<button type="button" id="fr-cancel" onclick={closeFirstRun}>Go back</button>{/if}
      </div>
      <div class="promise">
        <div><Icon name="check" size="sm" /><span>Your notes stay plain files. Keep writing them in Vim or anything else.</span></div>
        <div>
          <Icon name="check" size="sm" /><span>lode changes only what you ask it to, one task at a time: adding, ticking, editing, moving or removing it. The rest of your writing stays as you wrote it.</span>
        </div>
        <div><Icon name="check" size="sm" /><span>If another program changed a note after lode read it, lode writes nothing and tells you.</span></div>
      </div>
    </div>
  </section>
{/if}

<style>
  .fr :global(.tabs-seg button[data-state="active"]) { background: var(--sel); color: var(--text); font-weight: 600; }
  .create .input { height: 36px; font-size: 13.5px; }
  .create label + .input { margin-bottom: 8px; }
  #fr-new-dir { font-family: var(--mono); font-size: 13px; }
  .fr-submit .btn:disabled { opacity: 0.55; cursor: default; }
</style>
