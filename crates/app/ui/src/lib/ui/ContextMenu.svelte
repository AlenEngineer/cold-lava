<!--
  The row menu: every action on the task `app.contextMenu` names, with its key, at the pointer
  where it was asked for. Bits UI's DropdownMenu, anchored to that point, kept on screen by
  Floating UI and moved through with the arrow keys. Mount it once, beside the views.
-->
<script>
  import { DropdownMenu } from "bits-ui";
  import { act, app, closeContextMenu, menuEntries, syncSelection } from "../store.svelte.js";
  import Kbd from "./Kbd.svelte";

  const menu = $derived(app.contextMenu);
  const entries = $derived(menu ? menuEntries(menu.item) : []);
  const anchor = $derived.by(() => {
    if (!menu) return null;
    const { x, y } = menu;
    return { getBoundingClientRect: () => new DOMRect(x, y, 0, 0) };
  });

  function run(entry) {
    const id = menu.item.id;
    closeContextMenu();
    act(entry.name, id);
  }
</script>

<DropdownMenu.Root open={Boolean(menu)} onOpenChange={(open) => open || closeContextMenu()}>
  <DropdownMenu.Portal>
    <DropdownMenu.Content
      class="menu ui-menu"
      customAnchor={anchor}
      side="bottom"
      align="start"
      sideOffset={2}
      collisionPadding={8}
      onCloseAutoFocus={(e) => {
        // The picked row takes the focus back, as it holds it whenever nothing else does.
        e.preventDefault();
        syncSelection();
      }}
    >
      {#each entries as entry, i (entry.name)}
        {#if entry.danger && i}<DropdownMenu.Separator class="ui-menu-sep" />{/if}
        <DropdownMenu.Item class={["ui-menu-item", entry.danger && "danger"]} onSelect={() => run(entry)}>
          <span>{entry.label}</span>
          <span class="k"><Kbd combo={entry.key} /></span>
        </DropdownMenu.Item>
      {/each}
    </DropdownMenu.Content>
  </DropdownMenu.Portal>
</DropdownMenu.Root>

<style>
  :global(.ui-menu) { position: relative; z-index: 45; outline: none; }
  :global(.ui-menu-item) {
    display: flex;
    align-items: center;
    gap: 16px;
    height: 30px;
    padding: 0 8px;
    border-radius: 4px;
    color: var(--text);
    font-size: 13px;
    white-space: nowrap;
    cursor: pointer;
    outline: none;
  }
  :global(.ui-menu-item[data-highlighted]) { background: var(--hover); }
  :global(.ui-menu-item.danger) { color: var(--danger); }
  :global(.ui-menu-sep) { margin: 4px 6px; border-top: 1px solid var(--border); }
</style>
