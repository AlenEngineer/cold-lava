<!-- Why a dialog didn't do what was asked, under its fields: `error` is `{ reason, detail?, actions? }`, and `verb` what wasn't done. -->
<script>
  import { sentence, told } from "../format.js";
  import Icon from "./Icon.svelte";
  import Parts from "./Parts.svelte";

  let { verb, error } = $props();
</script>

<div class="err" role="alert">
  <Icon name="alert" size="sm" /><span>
    <b>{sentence(told(verb, error))}</b>
    <Parts parts={error.detail} />
    {#each error.actions ?? [] as action, i (i)}
      <button type="button" class="btn ghost" onclick={action.run}>{action.label}</button>
    {/each}
  </span>
</div>

<style>
  .err { display: flex; gap: 6px; align-items: flex-start; margin-top: 12px; color: var(--danger); font-size: 12.5px; }
  .err span { min-width: 0; overflow-wrap: anywhere; }
  .err :global(.icon) { margin-top: 2px; flex: none; }
</style>
