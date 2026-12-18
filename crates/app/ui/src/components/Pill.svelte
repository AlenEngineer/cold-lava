<!--
  An inline field as a pill that opens a small popover (lib/ui/Popover.svelte) to set it. Unset, it
  is quiet: its icon and `label`. Set, `shown` (the value in a few words) is highlighted in `tone`
  ("accent", "danger" or "warn") with an × beside it that calls `onclear`. `open` is bindable; the
  popover's content is the children. `name`: what the pill is for, as `data-pill` (`label` when
  not given). `onput`: when the popover closes because a value was put (`put` returns true), the
  focus goes where `onput` sends it instead of back to the pill, so Enter goes on to the next step.
-->
<script>
  import Popover from "../lib/ui/Popover.svelte";
  import Icon from "../lib/ui/Icon.svelte";

  let {
    open = $bindable(false),
    icon,
    label,
    name = label,
    shown = null,
    tone = "accent",
    onclear = undefined,
    put = () => false,
    onput = undefined,
    class: cls = "",
    children,
  } = $props();

  function closeFocus(e) {
    if (!put() || !onput) return;
    e.preventDefault();
    onput();
  }

  const set = $derived(shown != null && shown !== "");
</script>

<Popover bind:open class={["pill-pop", cls]} onclosefocus={closeFocus}>
  {#snippet trigger(props)}
    <span class={["pill", set && "set", `tone-${tone}`]} data-pill={name}>
      <button {...props} type="button" class="pill-main" aria-label={set ? `${label}: ${shown}` : label}>
        <Icon name={icon} size="sm" />
        <span class="pill-text">{set ? shown : label}</span>
      </button>
      {#if set && onclear}
        <button type="button" class="pill-x" aria-label="Clear {label}" onclick={onclear}><Icon name="x" size="sm" /></button>
      {/if}
    </span>
  {/snippet}
  {@render children?.()}
</Popover>

<style>
  .pill {
    display: inline-flex;
    align-items: center;
    height: 28px;
    max-width: 100%;
    border-radius: 14px;
    border: 1px solid var(--border);
    background: transparent;
    color: var(--text-3);
    transition: border-color 100ms ease, background 100ms ease;
  }
  .pill:hover { border-color: var(--border-strong); color: var(--text-2); }
  .pill-main {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    height: 100%;
    min-width: 0;
    padding: 0 10px;
    border: 0;
    border-radius: 14px;
    background: transparent;
    color: inherit;
    font: inherit;
    font-size: 12.5px;
    cursor: pointer;
  }
  .pill-main[data-state="open"] { color: var(--text); }
  .pill-text { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .pill.set { --tone: var(--accent); border-color: color-mix(in srgb, var(--tone) 45%, transparent); background: color-mix(in srgb, var(--tone) 12%, transparent); color: var(--tone); }
  .pill.set.tone-danger { --tone: var(--danger); }
  .pill.set.tone-warn { --tone: var(--warn); }
  .pill.set .pill-main { padding-right: 4px; font-weight: 600; }
  .pill-x {
    display: inline-grid;
    place-items: center;
    width: 20px;
    height: 20px;
    margin-right: 4px;
    padding: 0;
    border: 0;
    border-radius: 10px;
    background: transparent;
    color: inherit;
    opacity: 0.7;
    cursor: pointer;
  }
  .pill-x:hover { opacity: 1; background: color-mix(in srgb, var(--tone) 18%, transparent); }
  :global(.pill-pop) { width: 248px; padding: 10px; }
</style>
