<!--
  A modal dialog, as Bits UI's Dialog: rendered in a portal at the end of <body> over a scrim, the
  window behind it inert and focus kept inside, Escape and a click outside closing it. Mount it
  while the dialog is open; `onclose` is called when the person closes it (Escape, the Esc button,
  a click outside), and `open` is bindable for a parent that keeps it mounted.

  `title`: its heading, with the Esc button beside it (`header` false leaves both out; `ariaLabel`
  then names it). `glass`: the frosted translucent panel Settings is. `wide`: wider than the
  usual 620px. `top`: high in the window, as the pickers are, rather than in its middle.
  `id`: the dialog's, for a hook. `class`: the dialog's own (style.css's `picker`, `compose`, `when`). `initialFocus`: a selector
  for what takes the focus on opening, else the first field or button. `onkeydown`: keys the
  dialog answers itself.
-->
<script>
  import { Dialog } from "bits-ui";
  import Kbd from "./Kbd.svelte";

  let {
    open = $bindable(true),
    title = "",
    onclose = undefined,
    glass = false,
    wide = false,
    top = false,
    header = true,
    ariaLabel = undefined,
    id = undefined,
    class: cls = "",
    initialFocus = null,
    onkeydown = undefined,
    children,
  } = $props();

  let content = $state(null);

  function focusFirst(e) {
    if (!initialFocus) return;
    const target = content?.querySelector(initialFocus);
    if (!target) return;
    e.preventDefault();
    target.focus();
    target.select?.();
  }
</script>

<Dialog.Root bind:open onOpenChange={(now) => now || onclose?.()}>
  <Dialog.Portal>
    <Dialog.Overlay class={["ui-overlay", glass && "glass"]} />
    <Dialog.Content
      bind:ref={content}
      {id}
      class={["dialog", "ui-dialog", glass && "settings-panel", wide && "wide", top && "top", cls]}
      aria-label={header ? undefined : ariaLabel}
      onOpenAutoFocus={focusFirst}
      {onkeydown}
    >
      {#if header}
        <Dialog.Title level={2} class="dialog-head">
          <span>{title}</span>
          <Dialog.Close class="btn ghost" aria-label="Close"><Kbd keys="Esc" /></Dialog.Close>
        </Dialog.Title>
      {/if}
      {@render children?.()}
    </Dialog.Content>
  </Dialog.Portal>
</Dialog.Root>

<style>
  :global(.ui-overlay) { position: fixed; inset: 0; z-index: 40; background: var(--scrim); }
  :global(.ui-overlay.glass) { background: var(--glass-scrim); }
  :global(.ui-dialog) {
    position: fixed;
    inset: 0;
    z-index: 41;
    margin: auto;
    height: fit-content;
    max-width: calc(100vw - 32px);
    animation: rise 140ms ease;
  }
  :global(.ui-dialog.settings-panel) { animation: floatIn 170ms cubic-bezier(0.2, 0.8, 0.2, 1); }
  :global(.ui-dialog.wide) { width: min(860px, calc(100vw - 32px)); }
  :global(.ui-dialog.top) { inset: 12vh 0 auto; margin: 0 auto; max-height: calc(88vh - 16px); }
  :global(.ui-dialog .dialog-head) {
    margin: 0 0 12px;
    font-size: 16px;
    font-weight: 650;
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 12px;
  }
  :global(.ui-dialog:focus) { outline: none; }
</style>
