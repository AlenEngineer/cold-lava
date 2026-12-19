<!--
  A panel beside its trigger, as Bits UI's Popover: rendered in a portal at the end of <body> and
  kept on screen by Floating UI, flipping to the other side when it doesn't fit. `trigger`: a
  snippet given the trigger's props (`{#snippet trigger(props)}<button {...props}>…</button>{/snippet}`).
  `open` is bindable. `onclosefocus`: Bits UI's onCloseAutoFocus, to send the focus elsewhere than
  back to the trigger.
-->
<script>
  import { Popover } from "bits-ui";

  let { open = $bindable(false), align = "start", side = "bottom", sideOffset = 6, class: cls = "", onclosefocus = undefined, trigger, children } = $props();
</script>

<Popover.Root bind:open>
  <Popover.Trigger>
    {#snippet child({ props })}{@render trigger(props)}{/snippet}
  </Popover.Trigger>
  <Popover.Portal>
    <Popover.Content class={["ui-popover", cls]} {side} {align} {sideOffset} collisionPadding={8} onCloseAutoFocus={onclosefocus}>
      {@render children?.()}
    </Popover.Content>
  </Popover.Portal>
</Popover.Root>

<style>
  :global(.ui-popover) {
    position: relative;
    z-index: 60;
    max-width: calc(100vw - 16px);
    max-height: var(--bits-popover-content-available-height);
    overflow: auto;
    padding: 10px 12px;
    border-radius: 8px;
    background: var(--raised);
    color: var(--text);
    border: 1px solid var(--border-strong);
    box-shadow: var(--shadow);
    animation: rise 120ms ease;
  }
  :global(.ui-popover:focus) { outline: none; }
</style>
