<!--
  Keys to press together, each a <kbd> chip. `keys`: the keys (`["Alt", "↓"]`) or one key; or
  `combo`: a key as the keymap names it (`Shift+Delete`), shown as `Shift` `Del`.
-->
<script>
  import { keysOf } from "../format.js";

  let { keys = [], combo = null } = $props();
  const shown = $derived(combo != null ? keysOf(combo) : [keys].flat());
</script>

{#each shown as key, i (i)}<kbd>{key}</kbd>{/each}
