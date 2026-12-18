<!--
  History: how the writing went over the last year, as a calendar of days coloured by how much
  was written on each, with its totals and streaks; then the notes that have gone quiet, oldest
  first, and the notes written in most. The arrow keys move through the days, `t` goes back to
  today, and `b` reads the git history when the calendar starts later than the year it shows.
  The two note lists are rows of the "history" zone, each keyed by the list and the note so the
  same note in both is two rows j and k move through.
-->
<script>
  import { BANDS, QUIET_DAYS, ago, bandOf, daysOf, lastTouch, levels, localDay, streaks, weight } from "../lib/activity.js";
  import * as api from "../lib/api.js";
  import { app, dialogOpen, failed, go, openFirstRun, openNote, refresh, selectRow, toast } from "../lib/store.svelte.js";
  import { MO, addDays, dayOf, leftOut, longDate, plural, shortDate, titleOf, today, weekStart } from "../lib/format.js";
  import Icon from "../lib/ui/Icon.svelte";
  import Kbd from "../lib/ui/Kbd.svelte";

  const WEEKS = 53;
  const QUIET_SHOWN = 10;
  const WEEKDAY_NAMES = ["Mon", "", "Wed", "", "Fri", "", ""];

  const history = $derived(app.history);
  const now = $derived(today());

  /** The days the calendar shows: from the Monday 52 weeks before this week's to today. */
  const days = $derived.by(() => {
    const out = [];
    for (let d = addDays(weekStart(now), -(WEEKS - 1) * 7); d <= now; d = addDays(d, 1)) out.push(d);
    return out;
  });
  const first = $derived(days[0]);
  const read = $derived(history ? daysOf(history) : { byDate: new Map(), estimated: false });
  const byDate = $derived(read.byDate);
  const level = $derived(levels(days.map((d) => weight(byDate.get(d)))));

  /** Each day as a cell of the grid: its column (a week), its row (a weekday), its level, and a month name over a week that starts one. */
  const cells = $derived.by(() => {
    let month = null;
    return days.map((date, i) => {
      const col = Math.floor(i / 7) + 2;
      const m = dayOf(date).getMonth();
      const mo = i % 7 === 0 && m !== month && i / 7 < WEEKS - 2 ? MO[m] : null;
      if (i % 7 === 0) month = m;
      return { date, col, row: (i % 7) + 2, lv: level(weight(byDate.get(date))), mo };
    });
  });

  // ---------- the totals ----------

  const total = (what) => days.reduce((n, d) => n + (byDate.get(d)?.[what] ?? 0), 0);
  const stats = $derived.by(() => {
    const written = days.filter((d) => weight(byDate.get(d)) > 0).length;
    const { current, longest } = streaks(byDate, now);
    return [
      ["Days written", written.toLocaleString(), `of ${days.length}`],
      ["Notes made", total("created").toLocaleString()],
      ["Changes", total("changed").toLocaleString(), "note-days"],
      ["Tasks done", total("tasks_done").toLocaleString()],
      ["Streak", plural(current, "day"), `longest ${longest}`],
    ];
  });

  // ---------- the day picked ----------

  const picked = $derived.by(() => {
    const d = app.histDay ?? now;
    return d < first ? first : d > now ? now : d;
  });

  function pickDay(date) {
    const day = date < first ? first : date > now ? now : date;
    app.histDay = day === now ? null : day;
  }

  const detail = $derived.by(() => {
    const d = byDate.get(picked);
    const parts = d
      ? [
          d.changed && `${plural(d.changed, "note")} changed`,
          d.created && `${plural(d.created, "note")} made`,
          d.tasks_done && `${plural(d.tasks_done, "task")} done`,
          d.tasks_added && `${plural(d.tasks_added, "task")} added`,
          d.opened && `${plural(d.opened, "note")} opened`,
        ].filter(Boolean)
      : [];
    const made = (history?.notes ?? []).filter((n) => localDay(n.first) === picked).map((n) => titleOf(n.path));
    return {
      when: picked === now ? `Today, ${shortDate(picked)}` : longDate(picked),
      what: parts.length ? parts.join(", ") : "Nothing written",
      made: made.length ? `New: ${made.slice(0, 3).join(", ")}${made.length > 3 ? ` and ${made.length - 3} more` : ""}` : null,
    };
  });

  // ---------- the git history ----------

  /** Whether to offer reading the git history: the folder is a git repository and the history doesn't fill the calendar. */
  const offersBackfill = $derived.by(() => {
    if (!history?.git || app.backfilled) return false;
    const start = history.days[0]?.date;
    return !start || start > first;
  });

  let backfilling = $state(false);

  async function backfill() {
    if (backfilling || !offersBackfill) return;
    backfilling = true;
    try {
      await api.historyBackfill();
      await refresh();
      // Said once the calendar shows it.
      app.backfilled = true;
      toast({ glyph: "check", title: "Read the git history", detail: "The calendar now goes back as far as the commits do.", timeout: 4000 });
    } catch (error) {
      failed(error);
    } finally {
      backfilling = false;
    }
  }

  // ---------- the keys ----------

  const KEYS = {
    ArrowLeft: () => pickDay(addDays(picked, -7)),
    ArrowRight: () => pickDay(addDays(picked, 7)),
    ArrowUp: () => pickDay(addDays(picked, -1)),
    ArrowDown: () => pickDay(addDays(picked, 1)),
    t: () => pickDay(now),
    b: () => backfill(),
  };

  /** A key the window's own keymap doesn't take: not while typing, nor with a dialog or the key list open. */
  function onkeydown(e) {
    const run = KEYS[e.key];
    if (!run || e.defaultPrevented || e.ctrlKey || e.metaKey || e.altKey || !history) return;
    if (dialogOpen() || app.keysOpen || app.firstRun) return;
    if (e.target instanceof Element && e.target.closest("input, textarea, select, [contenteditable]")) return;
    e.preventDefault();
    run();
  }

  // ---------- the notes ----------

  const folder = (path) => (path.includes("/") ? path.slice(0, path.lastIndexOf("/")) : "");

  const gone = $derived(
    (history?.notes ?? [])
      .map((note) => ({ note, touch: lastTouch(note) }))
      .filter(({ touch }) => touch.days >= QUIET_DAYS)
      .sort((a, b) => a.touch.at.localeCompare(b.touch.at)),
  );
  const quietRows = $derived(
    (app.quietAll ? gone : gone.slice(0, QUIET_SHOWN)).map(({ note, touch }) => ({
      key: `quiet:${note.path}`,
      path: note.path,
      band: bandOf(touch.days),
      right: `${touch.how} ${ago(touch.days)}`,
    })),
  );
  const busiestRows = $derived(
    [...(history?.notes ?? [])]
      .filter((n) => n.days_changed > 1)
      .sort((a, b) => b.days_changed - a.days_changed || a.path.localeCompare(b.path))
      .slice(0, 8)
      .map((note) => ({ key: `most:${note.path}`, path: note.path, band: bandOf(lastTouch(note).days), right: plural(note.days_changed, "day") })),
  );

  const left = $derived(leftOut(app.summary));
</script>

<svelte:window {onkeydown} />

<header class="view-head">
  <div class="grow">
    <h1>History</h1>
    <div class="sub">How your writing went this past year</div>
  </div>
  <div class="hints">
    <span><Kbd keys={["←", "→", "↑", "↓"]} />days</span>
    <span><Kbd keys={["j", "k"]} />notes</span>
    <span><Kbd keys="Enter" />open</span>
  </div>
</header>

<div class="scroll">
  {#if !app.summary?.notes || !history}
    <div class="empty">
      <Icon name="inbox" size="glyph" />
      <h2>No notes in this folder yet</h2>
      <p>
        lode reads every .md file in {app.ws?.root} and its subfolders, but not hidden folders or a folder with its own .lode.toml or .obsidian/.{left
          ? ` Here, ${left}.`
          : ""} Write a note in your editor and it shows up here at once.
      </p>
      <div>
        <button class="btn" type="button" onclick={() => openFirstRun({ path: app.ws?.root ?? "" })}><Icon name="folder" size="sm" />Choose another folder</button>
      </div>
    </div>
  {:else}
    <div class="history">
      {#if history.problems?.length}
        <div class="early">
          <Icon name="alert" />
          <div class="grow">
            <b>Can't show all of the history</b>
            {#each history.problems as why, i (i)}<p>{why}</p>{/each}
          </div>
        </div>
      {/if}

      <div class="stats">
        {#each stats as [title, big, small] (title)}
          <div class="card stat">
            <h3>{title}</h3>
            <div class="big">{big}{#if small}<small>{small}</small>{/if}</div>
          </div>
        {/each}
      </div>

      <section class="card calcard" aria-label="Calendar">
        {#if read.estimated || offersBackfill}
          <div class="early">
            <Icon name="clock" />
            <div class="grow">
              <b>{read.estimated ? "No history yet" : "A short history"}</b>
              <p>
                {read.estimated
                  ? "lode keeps a log of your writing from now on. Until it has one, this calendar is drawn from your files: the day each note was made and the day it last changed."
                  : `Your history starts on ${longDate(history.days[0].date)}.`}{offersBackfill
                  ? " This folder is a git repository: its commits can fill in the days before."
                  : ""}
              </p>
            </div>
            {#if offersBackfill}
              <button class="btn" type="button" id="backfill" disabled={backfilling} onclick={backfill}>
                <Icon name="back" size="sm" />{backfilling ? "Reading…" : "Read the git history"}<Kbd keys="b" />
              </button>
            {/if}
          </div>
        {/if}
        <div class="year" role="grid" aria-label="Writing by day, a column a week">
          {#each WEEKDAY_NAMES as name, i (i)}
            {#if name}<span class="wd" style:grid-column="1" style:grid-row={i + 2}>{name}</span>{/if}
          {/each}
          {#each cells as cell (cell.date)}
            {#if cell.mo}<span class="mo" style:grid-column={cell.col} style:grid-row="1">{cell.mo}</span>{/if}
            <!-- svelte-ignore a11y_no_static_element_interactions -->
            <div
              class="cell lv{cell.lv}"
              class:picked={cell.date === picked}
              data-date={cell.date}
              aria-hidden="true"
              style:grid-column={cell.col}
              style:grid-row={cell.row}
              onmouseenter={() => pickDay(cell.date)}
            ></div>
          {/each}
        </div>
        <div class="calfoot">
          <div class="detail" id="day-detail" role="status">
            <b>{detail.when}</b>
            <span>{detail.what}</span>
            {#if detail.made}<span class="made">{detail.made}</span>{/if}
          </div>
          <div class="scale" aria-hidden="true">
            Less{#each [0, 1, 2, 3, 4] as n (n)}<i class="cell lv{n}"></i>{/each}More
          </div>
        </div>
      </section>

      <div class="hcols">
        <section class="card">
          <div class="chead">
            <h3>Gone quiet<span class="n">{gone.length}</span></h3>
            <button class="btn ghost" type="button" title="See every note by how recently it was touched" onclick={() => go("map")}>Map<Kbd keys={["g", "m"]} /></button>
          </div>
          <p class="hint">Not changed or opened in lode for three months, the longest first.</p>
          {#if gone.length}
            {@render rows(quietRows, "Gone quiet")}
            {#if gone.length > QUIET_SHOWN}
              <button class="btn ghost more" type="button" onclick={() => (app.quietAll = !app.quietAll)}>
                {app.quietAll ? "Show fewer" : `Show all ${gone.length}`}
              </button>
            {/if}
          {:else}
            <p class="muted">Nothing has gone quiet: every note was changed or opened in the last three months.</p>
          {/if}
        </section>
        <section class="card">
          <div class="chead"><h3>Written in most</h3></div>
          <p class="hint">The days each note was changed on.</p>
          {#if busiestRows.length}
            {@render rows(busiestRows, "Written in most")}
          {:else}
            <p class="muted">No note has been changed on more than one day yet.</p>
          {/if}
        </section>
      </div>
    </div>
  {/if}
</div>

{#snippet rows(list, label)}
  <ul class="qrows" role="listbox" aria-label={label}>
    {#each list as row (row.key)}
      {@const selected = app.sel.history?.key === row.key}
      <!-- The window's keymap moves through these rows and opens the picked one: a row needs no keys of its own. -->
      <!-- svelte-ignore a11y_click_events_have_key_events -->
      <li
        class="qrow"
        class:selected
        data-zone="history"
        data-key={row.key}
        data-path={row.path}
        role="option"
        aria-selected={selected}
        tabindex={selected ? 0 : -1}
        title="{row.path}. Open the note (Enter)"
        onclick={(e) => {
          selectRow(e.currentTarget);
          openNote(row.path);
        }}
      >
        <i class="band b{row.band}" title={BANDS[row.band].name}></i>
        <span class="title">{titleOf(row.path)}</span>
        <span class="folder">{folder(row.path)}</span>
        <span class="ago">{row.right}</span>
      </li>
    {/each}
  </ul>
{/snippet}
