<!--
  What a notice or an error says: words, or a list of parts, each words, `{ mono }` (a path, in
  the monospace face) or `{ b }` (bold).
-->
<script>
  let { parts } = $props();
  const list = $derived(parts == null ? [] : [parts].flat());
</script>

{#each list as part, i (i)}{#if typeof part === "string"}{part}{:else if part.mono != null}<span class="mono">{part.mono}</span>{:else if part.b != null}<b>{part.b}</b>{/if}{/each}
