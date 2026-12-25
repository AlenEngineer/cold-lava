<!--
  The settings panel, while `app.settings` is set: a floating frosted-glass dialog with the open
  mine's settings (its .lode.toml, shared with the lode CLI: where new tasks go, and the daily
  inbox's date format, each read by the engine as it is typed, which says whether the inbox is a
  daily one) and the app's (this device only: theme, the view a mine opens on, whether Agenda
  shows unstarted tasks, where new mines go).
-->
<script>
  import { Switch, Tabs } from "bits-ui";
  import { untrack } from "svelte";
  import { fade } from "svelte/transition";
  import * as api from "../lib/api.js";
  import { sentence, today } from "../lib/format.js";
  import { app, closeSettings, failed, loadPrefs, mineSaved, savePrefs, switchMine, toast } from "../lib/store.svelte.js";
  import Dialog from "../lib/ui/Dialog.svelte";
  import Icon from "../lib/ui/Icon.svelte";
  import Select from "../lib/ui/Select.svelte";

  const DAILY_INBOX = "Journal/{date}.md";
  const DATE_PRESETS = ["YYYY-MM-DD", "DD.MM.YYYY", "YYYY/MM/DD", "YYYY-MM-DD ddd"];

  /** The tab shown: the one asked for, else the mine's while one is open. */
  let tab = $derived(app.ws ? (app.settings?.tab ?? "mine") : "app");

  // ---------- this mine ----------

  /** The mine's settings as read (`MineSettingsView`, settings.rs): null while reading, or `{ error }`. */
  let mine = $state(null);
  let inbox = $state("");
  let date = $state("");
  let saved = $state({ inbox: "", date: "" });
  /** What `.lode.toml` said when read, as the engine gave it, so a save refuses another program's change since. */
  let shown = { inbox: null, date: null };
  /**
   * What the engine makes of `inbox` and `date` (`Preview`, settings.rs): `{ path, daily }`, where
   * today's new tasks would go, or `{ daily, refused: [{ key, why }] }`; null until it first answers.
   */
  let check = $state(null);
  let saveError = $state("");

  /** The inbox is a note a day, as the engine reads what is typed. */
  const daily = $derived(Boolean(check?.daily));
  /** The date format counts for a daily inbox, and is shown too while `date` is refused on disk or as typed. */
  const dated = $derived(
    daily || Boolean(check?.refused?.some((r) => r.key === "date")) || Boolean(mine?.refusing?.some((r) => r.key === "date")),
  );
  const dirty = $derived(inbox.trim() !== saved.inbox.trim() || date.trim() !== saved.date.trim());
  /** There is something to save: a change, or settings lode can follow over ones in the file it can't. */
  const savable = $derived((dirty || Boolean(mine?.refusing?.length)) && !check?.refused?.length);

  // ---------- the app ----------

  /** The app's settings being changed; each change is saved at once. */
  let draft = $state(null);
  /** The views a mine can open on (`AppSettingsView`, prefs.rs). */
  const views = $derived(app.prefs.views.map(({ id, name }) => ({ value: id, label: name })));

  // Each time the panel opens, both are read again.
  $effect(() => {
    if (app.settings) untrack(load);
  });

  async function load() {
    mine = null;
    check = null;
    saveError = "";
    const [prefs, view] = await Promise.all([
      loadPrefs(),
      app.ws ? api.mineSettings().catch((e) => ({ error: api.problem(e) })) : null,
    ]);
    draft = structuredClone($state.snapshot(prefs.settings));
    if (view && !view.error) put(view);
    mine = view;
  }

  /** Fills the fields with what `.lode.toml` sets, and lode's own where it sets nothing. */
  function put(view) {
    shown = { inbox: view.inbox, date: view.date };
    inbox = view.inbox ?? view.defaults.inbox;
    date = view.date ?? view.defaults.date;
    saved = { inbox, date };
  }

  // The engine reads every change to the inbox or the date format; only the last answer counts.
  // What it reads is what a save would write.
  let asked = 0;
  $effect(() => {
    if (!mine || mine.error) return;
    const seq = ++asked;
    api.previewMineSettings(inbox, date, today()).then(
      (answer) => seq === asked && (check = answer),
      (e) => seq === asked && (check = { daily, refused: [{ key: "inbox", why: api.problem(e) }] }),
    );
  });

  function single() {
    if (daily) inbox = mine.defaults.inbox;
  }

  function makeDaily() {
    if (!daily) inbox = DAILY_INBOX;
  }

  function defaults() {
    inbox = mine.defaults.inbox;
    date = mine.defaults.date;
  }

  async function saveMine(e) {
    e.preventDefault();
    if (!savable) return;
    try {
      const now = await api.saveMineSettings(shown, { inbox, date });
      put(now);
      mine = now;
      saveError = "";
      toast({ glyph: "check", title: "Mine settings saved", detail: [{ mono: now.file_path }], timeout: 3000 });
      mineSaved();
    } catch (error) {
      saveError = sentence(api.problem(error));
    }
  }

  async function persist(said = false) {
    const view = await savePrefs(draft, { said });
    if (view) draft = structuredClone($state.snapshot(view.settings));
  }

  function setTheme(theme) {
    if (draft.theme === theme) return;
    draft.theme = theme;
    persist();
  }

  function saveDir() {
    const next = (draft.mines_dir ?? "").trim() || null;
    if (next === (app.prefs.settings?.mines_dir ?? null)) return;
    draft.mines_dir = next;
    persist(true);
  }

  async function browseDir() {
    try {
      const chosen = await api.pickFolder("Choose default folder for new mines", draft.mines_dir?.trim() || app.prefs.xdg_mines_dir);
      if (!chosen) return;
      draft.mines_dir = chosen;
      persist(true);
    } catch (error) {
      failed(error);
    }
  }
</script>

{#if app.settings}
  <Dialog title="Settings" glass onclose={closeSettings}>
    <Tabs.Root bind:value={tab} class="settings">
      <Tabs.List class="seg settings-tabs tabs-seg" aria-label="Settings scope">
        <Tabs.Trigger value="mine" disabled={!app.ws}>This mine</Tabs.Trigger>
        <Tabs.Trigger value="app">App</Tabs.Trigger>
      </Tabs.List>

      <Tabs.Content value="mine" tabindex={-1}>
        {#if tab === "mine" && app.ws}
          <div in:fade={{ duration: 120 }}>
            {#if mine?.error}
              <p class="settings-err"><Icon name="alert" size="sm" /><span>{mine.error}</span></p>
            {:else if mine && check}
              <form class="settings-form" autocomplete="off" onsubmit={saveMine}>
                <div class="settings-card">
                  <div class="settings-mine-head">
                    <div class="settings-mine-info">
                      <strong>{app.ws.name}</strong>
                      <span class="mono muted" title={app.ws.root}>{app.ws.root}</span>
                    </div>
                    <div class="settings-mine-acts">
                      <button class="btn" type="button" title="Edit .lode.toml in your editor" onclick={() => api.openMineConfig().catch(failed)}>
                        <Icon name="out" size="sm" />.lode.toml
                      </button>
                      <button class="btn" type="button" onclick={switchMine}><Icon name="folder" size="sm" />Switch / New</button>
                    </div>
                  </div>
                </div>

                <div class="settings-row">
                  <label for="set-inbox">New task inbox</label>
                  <div class="seg settings-mode" role="group" aria-label="Inbox kind">
                    <button type="button" aria-pressed={!daily} onclick={single}>Single note</button>
                    <button type="button" aria-pressed={daily} onclick={makeDaily}>Daily note</button>
                  </div>
                  <input
                    class="input mono"
                    id="set-inbox"
                    placeholder={daily ? DAILY_INBOX : mine.defaults.inbox}
                    spellcheck="false"
                    bind:value={inbox}
                  />
                </div>

                {#if dated}
                  <div class="settings-row" transition:fade={{ duration: 120 }}>
                    <label for="set-date">Date format</label>
                    <input class="input mono" id="set-date" placeholder={mine.defaults.date} spellcheck="false" bind:value={date} />
                    <div class="settings-presets">
                      {#each DATE_PRESETS as preset (preset)}
                        <button type="button" class="chip mono" aria-pressed={date === preset} onclick={() => (date = preset)}>{preset}</button>
                      {/each}
                    </div>
                  </div>
                {/if}

                <div class="settings-preview">
                  {#if check.path}
                    <span class="muted">{check.daily ? "Today's daily inbox:" : "New tasks go to:"}</span>
                    <span class="mono">{check.path}</span>
                  {/if}
                </div>
                {#if check.refused?.length || saveError}
                  <div class="settings-err" role="alert">
                    <Icon name="alert" size="sm" /><span>{check.refused?.length ? check.refused.map((r) => sentence(r.why)).join(" ") : saveError}</span>
                  </div>
                {:else if mine.refusing?.length}
                  <div class="settings-err" role="alert">
                    <Icon name="alert" size="sm" /><span>{mine.refusing.map((r) => sentence(r.why)).join(" ")} Saving replaces what the file sets with the settings shown here.</span>
                  </div>
                {/if}

                <div class="settings-save-row">
                  <button class="btn ghost" type="button" onclick={defaults}>Defaults</button>
                  <button class="btn primary" type="submit" disabled={!savable}>Save mine settings</button>
                </div>
              </form>
              <div class="settings-foot mono" title="Stored in {mine.file_path} · shared with the lode CLI">
                Stored in {mine.file_path} · shared with the lode CLI
              </div>
            {/if}
          </div>
        {/if}
      </Tabs.Content>

      <Tabs.Content value="app" tabindex={-1}>
        {#if tab === "app" && draft}
          <div in:fade={{ duration: 120 }}>
            <div class="settings-form">
              <div class="settings-row">
                <span class="row-label" id="set-theme">Appearance</span>
                <div class="seg settings-mode" role="group" aria-labelledby="set-theme">
                  {#each app.prefs.themes as { id, name } (id)}
                    <button type="button" aria-pressed={draft.theme === id} onclick={() => setTheme(id)}>{name}</button>
                  {/each}
                </div>
              </div>

              <div class="settings-row">
                <label for="set-start-view">Open on view</label>
                <Select id="set-start-view" options={views} bind:value={draft.start_view} onchange={() => persist()} ariaLabel="Open on view" />
              </div>

              <div class="settings-row">
                <div class="switch-line">
                  <Switch.Root id="set-unstarted" class="lode-switch" bind:checked={draft.show_unstarted} onCheckedChange={() => persist()}>
                    <Switch.Thumb class="lode-switch-thumb" />
                  </Switch.Root>
                  <label for="set-unstarted">Show unstarted tasks in Agenda by default</label>
                </div>
              </div>

              <div class="settings-row">
                <label for="set-mines-dir">Default folder for new mines</label>
                <div class="line">
                  <input
                    class="input mono"
                    id="set-mines-dir"
                    placeholder={app.prefs.xdg_mines_dir}
                    spellcheck="false"
                    autocomplete="off"
                    value={draft.mines_dir ?? ""}
                    oninput={(e) => (draft.mines_dir = e.currentTarget.value)}
                    onblur={saveDir}
                    onkeydown={(e) => {
                      if (e.key !== "Enter") return;
                      e.preventDefault();
                      saveDir();
                    }}
                  />
                  <button class="btn" type="button" onclick={browseDir}>Browse…</button>
                </div>
                <p class="settings-hint">Blank uses your XDG Documents folder ({app.prefs.xdg_mines_dir}).</p>
              </div>
            </div>
            {#if app.prefs.unreadable}
              <div class="settings-err" role="alert">
                <Icon name="alert" size="sm" /><span>{sentence(app.prefs.unreadable)} These are the defaults, and lode leaves the file as it is until you change a setting here.</span>
              </div>
            {/if}
            <div class="settings-foot mono" title="Stored in {app.prefs.config_path} · this device only">
              Stored in {app.prefs.config_path} · this device only
            </div>
          </div>
        {/if}
      </Tabs.Content>
    </Tabs.Root>
  </Dialog>
{/if}

<style>
  :global(.settings .tabs-seg button[data-state="active"]) { background: var(--sel); color: var(--text); font-weight: 600; }
  :global(.settings .tabs-seg button[data-disabled]) { opacity: 0.4; cursor: default; }
  :global(.settings .ui-select) { width: 100%; background: var(--glass-card); }

  .row-label { font-size: 12.5px; font-weight: 600; color: var(--text-2); }
  .settings-preview { display: flex; gap: 6px; align-items: baseline; flex-wrap: wrap; }
  .settings-presets .chip { border: 1px solid transparent; cursor: pointer; }
  .settings-presets .chip[aria-pressed="true"] { border-color: var(--accent); color: var(--text); }

  .switch-line { display: flex; align-items: center; gap: 10px; }
  .switch-line label { font-size: 13px; color: var(--text-2); cursor: pointer; }

  :global(.lode-switch) {
    position: relative;
    flex: none;
    display: inline-flex;
    align-items: center;
    width: 34px;
    height: 20px;
    padding: 2px;
    border-radius: 999px;
    border: 1px solid var(--border-strong);
    background: var(--glass-card);
    cursor: pointer;
    transition: background 140ms ease, border-color 140ms ease;
  }
  :global(.lode-switch[data-state="checked"]) { background: var(--accent); border-color: var(--accent); }
  :global(.lode-switch:focus-visible) { outline: 2px solid var(--accent); outline-offset: 2px; }
  :global(.lode-switch[data-disabled]) { opacity: 0.5; cursor: default; }
  :global(.lode-switch-thumb) {
    display: block;
    width: 14px;
    height: 14px;
    border-radius: 50%;
    background: var(--raised);
    box-shadow: 0 1px 2px rgb(0 0 0 / 25%);
    transition: transform 160ms cubic-bezier(0.2, 0.8, 0.2, 1);
  }
  :global(.lode-switch-thumb[data-state="checked"]) { transform: translateX(14px); background: var(--accent-text); }
</style>
