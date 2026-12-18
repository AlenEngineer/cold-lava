<!--
  A choice of one among `options` (`{ value, label, icon?, muted? }`), as Bits UI's Select: a
  trigger showing the choice, and the list in a portal at the end of <body>, kept on screen by
  Floating UI. Never a native <select>, which ignores lode's theme. `value` is bindable; `onchange`
  gets the new value. `compact`: the smaller trigger toolbars use.
-->
<script>
  import { Select } from "bits-ui";
  import Icon from "./Icon.svelte";

  let {
    value = $bindable(""),
    options = [],
    placeholder = "Choose",
    ariaLabel = undefined,
    onchange = undefined,
    compact = false,
    disabled = false,
    id = undefined,
  } = $props();

  const items = $derived(options.map((o) => ({ value: o.value, label: o.label })));
  const current = $derived(options.find((o) => o.value === value));
</script>

<Select.Root type="single" bind:value {items} {disabled} onValueChange={(v) => onchange?.(v)}>
  <Select.Trigger class={["input", "ui-select", compact && "compact"]} aria-label={ariaLabel} {id}>
    {#if current?.icon}<Icon name={current.icon} size="sm" />{/if}
    <span class={["ui-select-value", (!current || current.muted) && "muted"]}>{current?.label ?? placeholder}</span>
    <Icon name="p-down" size="sm" class="ui-select-caret" />
  </Select.Trigger>
  <Select.Portal>
    <Select.Content class="ui-select-content" sideOffset={4} collisionPadding={8}>
      <Select.Viewport class="ui-select-viewport">
        {#each options as option (option.value)}
          <Select.Item value={option.value} label={option.label} class={["ui-select-item", option.muted && "muted"]}>
            {#snippet children()}
              {#if option.icon}<Icon name={option.icon} size="sm" />{/if}
              <span class="ui-select-label">{option.label}</span>
              {#if option.value === value}<Icon name="check" size="sm" class="ui-select-check" />{/if}
            {/snippet}
          </Select.Item>
        {/each}
      </Select.Viewport>
    </Select.Content>
  </Select.Portal>
</Select.Root>

<style>
  :global(.ui-select) {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    width: auto;
    min-width: 120px;
    background: var(--surface);
    color: var(--text);
    text-align: left;
    cursor: pointer;
  }
  :global(.ui-select.compact) { height: 28px; min-width: 0; padding: 0 8px; font-size: 12.5px; }
  :global(.ui-select[data-state="open"]) { border-color: var(--accent); }
  :global(.ui-select[data-disabled]) { opacity: 0.55; cursor: default; }
  :global(.ui-select .ui-select-value) { flex: 1; min-width: 0; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  :global(.ui-select .ui-select-value.muted) { color: var(--text-3); }
  :global(.ui-select .ui-select-caret) { color: var(--text-3); }
  :global(.ui-select-content) {
    position: relative;
    z-index: 60;
    min-width: var(--bits-select-anchor-width);
    max-height: var(--bits-select-content-available-height);
    padding: 4px;
    border-radius: 8px;
    background: var(--raised);
    color: var(--text);
    border: 1px solid var(--border-strong);
    box-shadow: var(--shadow);
    animation: rise 120ms ease;
  }
  :global(.ui-select-item) {
    display: flex;
    align-items: center;
    gap: 8px;
    height: 30px;
    padding: 0 8px;
    border-radius: 4px;
    font-size: 13px;
    white-space: nowrap;
    cursor: pointer;
    outline: none;
  }
  :global(.ui-select-item.muted) { color: var(--text-3); }
  :global(.ui-select-item[data-highlighted]) { background: var(--hover); }
  :global(.ui-select-item[data-selected]) { font-weight: 600; }
  :global(.ui-select-item .ui-select-label) { flex: 1; }
  :global(.ui-select-item .ui-select-check) { color: var(--accent); }
</style>
