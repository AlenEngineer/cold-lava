<!--
  A task's times of day (`times`, model.rs's Slots) as a pill that opens a small picker: a box that
  reads `9:30`, `9-10:15` or `9, 21` as `slotsOf` does and says them in words, and a few quick
  picks. `onput`: see Pill.svelte.
-->
<script>
  import { slotsOf, spans, timesSaid } from "../lib/format.js";
  import Pill from "./Pill.svelte";

  let { times = $bindable([]), onput = undefined } = $props();

  let open = $state(false);
  let typed = $state("");
  let wrong = $state(false);

  const read = $derived(typed.trim() ? slotsOf(typed) : null);
  const bad = $derived(Boolean(typed.trim()) && read === null);

  const QUICK = [[{ start: "09:00" }], [{ start: "14:00" }], [{ start: "18:00" }], [{ start: "09:00", end: "10:00" }]];

  /** The popover closes because times were put. */
  let putting = false;

  $effect(() => {
    if (open) {
      typed = "";
      wrong = false;
      putting = false;
    }
  });

  function put(slots) {
    times = slots;
    putting = true;
    open = false;
  }

  function wasPut() {
    const was = putting;
    putting = false;
    return was;
  }

  function keys(e) {
    if (e.key !== "Enter") return;
    e.preventDefault();
    if (!typed.trim()) return put([]);
    if (read) return put(read);
    wrong = false;
    requestAnimationFrame(() => (wrong = true));
  }
</script>

<Pill bind:open icon="clock" label="Time" shown={times.length ? spans(times) : null} onclear={() => (times = [])} put={wasPut} {onput}>
  <div class="time-pop">
    <input
      class={["input", wrong && "shake"]}
      bind:value={typed}
      onkeydown={keys}
      oninput={() => (wrong = false)}
      aria-invalid={bad}
      aria-label="Time"
      placeholder="9:30, 9-10:15, 9, 21"
      spellcheck="false"
      autocomplete="off"
    />
    {#if bad}
      <p class="said bad">Try 9:30, 9-10:15 or 9, 21</p>
    {:else if read?.length}
      <p class="said">{timesSaid(read)}</p>
    {/if}
    <div class="quick">
      {#each QUICK as slots (spans(slots))}
        <button type="button" class={["chip-btn", spans(times) === spans(slots) && "on"]} onclick={() => put(slots)}>{spans(slots)}</button>
      {/each}
    </div>
  </div>
</Pill>

<style>
  .time-pop { display: grid; gap: 8px; }
  .input { height: 30px; font-size: 13px; }
  .input[aria-invalid="true"] { border-color: var(--danger); }
  .shake { animation: shake 320ms ease; }
  .said { margin: -2px 2px 0; font-size: 12px; color: var(--accent); font-variant-numeric: tabular-nums; }
  .said.bad { color: var(--danger); }
  .quick { display: grid; grid-template-columns: repeat(3, 1fr); gap: 4px; }
  .chip-btn {
    height: 26px;
    padding: 0 6px;
    border: 1px solid var(--border);
    border-radius: 6px;
    background: var(--surface);
    color: var(--text-2);
    font: inherit;
    font-size: 12px;
    font-variant-numeric: tabular-nums;
    cursor: pointer;
  }
  .chip-btn:last-child { grid-column: 1 / -1; }
  .chip-btn:hover { border-color: var(--border-strong); color: var(--text); }
  .chip-btn.on { border-color: var(--accent); color: var(--accent); }
</style>
