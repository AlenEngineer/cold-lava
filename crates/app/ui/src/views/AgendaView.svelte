<!--
  The agenda: every open task that has started, by the day it is planned for (agenda.rs's groups).
  Tasks that start after today wait out of sight until asked for. The pills at the top go to a
  group and mark it for a moment, so the jump is seen even when it barely scrolls. The line under
  the title says which folders the mine leaves out, as Notes does: their tasks aren't here.
-->
<script>
  import EmptyWorkspace from "../components/EmptyWorkspace.svelte";
  import { GROUPS, longDate, plural } from "../lib/format.js";
  import { app, cutShort, showAllRows, someOf } from "../lib/store.svelte.js";
  import Icon from "../lib/ui/Icon.svelte";
  import Kbd from "../lib/ui/Kbd.svelte";
  import TaskRow from "../lib/ui/TaskRow.svelte";

  const HINTS = [
    [["j", "k"], "move"],
    [["x"], "tick"],
    [["n"], "new"],
    [["Enter"], "open note"],
    [["?"], "all keys"],
  ];

  let body = $state(null);

  const now = $derived(app.agenda?.today);
  const n = $derived(app.agenda?.tally ?? { overdue: 0, today: 0, unplanned: 0, week: 0, open: 0, waiting: 0 });
  /** The day each task waiting to start starts (agenda.rs `Waiting`), by id. */
  const waiting = $derived(new Map((app.agenda?.waiting ?? []).map((w) => [w.id, w.starts])));
  const waits = (task) => waiting.get(task.id) ?? null;

  /** Each group with the tasks it shows: the ones waiting to start only once asked for. */
  const groups = $derived(
    (app.agenda?.groups ?? [])
      .map(({ group, items }) => {
        const tasks = app.showUnstarted ? items : items.filter((task) => !waits(task));
        return { bucket: GROUPS.find((g) => g.key === group), tasks, later: tasks.filter(waits).length };
      })
      .filter((g) => g.bucket && g.tasks.length),
  );

  const sub = $derived([now && longDate(now), app.summary?.left_out_why].filter(Boolean).join(" · "));
  const line = $derived(`“- [ ] Call the observatory due:${now}”`);

  function jump(key) {
    const group = body?.querySelector(`#g-${key}`);
    (group ?? body)?.scrollIntoView({ block: "start", behavior: "smooth" });
    if (!group) return;
    // The mark starts again on a second press while it still shows.
    group.classList.remove("jumped");
    void group.offsetWidth;
    group.classList.add("jumped");
  }

  const reveal = () => (app.showUnstarted = !app.showUnstarted);
</script>

{#snippet pill(count, label, key, cls = "")}
  <button class={["pill", cls]} type="button" title="Go to {label}" onclick={() => jump(key)}><b>{count}</b>{label}</button>
{/snippet}

{#snippet empty(glyph, title, text, action)}
  <div class="empty">
    <Icon name={glyph} class="glyph" />
    <h2>{title}</h2>
    <p>{text}</p>
    {#if action}<div>{@render action()}</div>{/if}
  </div>
{/snippet}

{#snippet showThem()}
  <button class="btn" type="button" onclick={reveal}>Show them now</button>
{/snippet}

<header class="view-head">
  <div class="grow">
    <h1>Agenda</h1>
    <div class="sub">{sub}</div>
    {#if app.summary?.notes}
      <div class="summary">
        {#if n.overdue}{@render pill(n.overdue, "overdue", "overdue", "overdue")}{/if}
        {@render pill(n.today, "today", "today")}
        {#if n.unplanned}{@render pill(n.unplanned, "need a date", "unplanned", "unplanned")}{/if}
        {@render pill(n.week, "in the next 7 days", "week")}
        <span class="pill flat" title="Every open task that has started: the groups below add up to it"><b>{n.open}</b>open</span>
        {#if n.waiting}
          <button
            class="pill quiet"
            type="button"
            aria-pressed={app.showUnstarted}
            title={app.showUnstarted ? "Hide the tasks that start after today" : "Show the tasks that start after today"}
            onclick={reveal}><b>{n.waiting}</b>more not started yet</button
          >
        {/if}
      </div>
    {/if}
  </div>
  <div class="hints">
    {#each HINTS as [keys, what] (what)}<span><Kbd {keys} />{what}</span>{/each}
  </div>
</header>

<div class="scroll">
  {#if !app.summary?.notes}
    <EmptyWorkspace />
  {:else}
    <div class="agenda" bind:this={body}>
      {#if !app.open.length}
        {#if app.summary.tasks}
          {@render empty(
            "check",
            "Nothing open",
            `Every task in this workspace is done or cancelled. New tasks show up here as soon as you write them: a line like ${line} in any note.`,
          )}
        {:else}
          {@render empty("check", "No tasks yet", `A task is a checkbox line in a note, like ${line}. Write one in your editor and it shows up here.`)}
        {/if}
      {:else if !n.open && !app.showUnstarted}
        {@render empty(
          "check",
          "Nothing has started yet",
          `${plural(n.waiting, "open task")} ${n.waiting === 1 ? "starts" : "start"} after today and ${n.waiting === 1 ? "shows" : "show"} up here on that day.`,
          showThem,
        )}
      {/if}
      {#each groups as { bucket, tasks, later } (bucket.key)}
        {@const key = `agenda ${bucket.key}`}
        <section class={["group", bucket.key]} id="g-{bucket.key}" aria-label={bucket.name}>
          <div class="group-head">
            <h2>{bucket.name}</h2>
            <span class="n">{n[bucket.key]}</span>
            {#if later}<span class="n">+ {later} not started</span>{/if}
            <span class="range">{bucket.range(now, app.agenda)}</span>
          </div>
          <ul class="rows" role="listbox" aria-label={bucket.name}>
            {#each someOf(key, tasks) as item (item.id)}
              <TaskRow {item} zone="agenda" where group={bucket.key} unstarted={waits(item)} />
            {/each}
          </ul>
          {#if cutShort(key, tasks)}
            <button class="btn more-rows" type="button" onclick={() => showAllRows(key)}>Show all {plural(tasks.length, "task")}</button>
          {/if}
        </section>
      {/each}
    </div>
  {/if}
</div>
