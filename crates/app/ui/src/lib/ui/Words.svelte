<!--
  An item's words in the parts the engine read them in (model.rs `Part`, format.js partsOf): code
  as code, a #tag as a chip that queries it, a link in the mine as a button that follows it, and a
  link out of it as one that opens it in the browser or the mail app.
-->
<script>
  import * as api from "../api.js";
  import { partsOf } from "../format.js";
  import { failed, followLink, queryTag } from "../store.svelte.js";

  let { item } = $props();

  const stop = (run) => (e) => {
    e.stopPropagation();
    run();
  };
</script>

{#each partsOf(item) as part, i (i)}{#if part.text != null}{part.text}{:else if part.code != null}<code>{part.code}</code>{:else if part.tag != null}<button
      class="chip"
      type="button"
      title="Query #{part.tag}"
      onclick={stop(() => queryTag(part.tag))}>#{part.tag}</button
    >{:else if part.url != null}<button class="wikilink" type="button" title={part.url} onclick={stop(() => api.openUrl(part.url).catch(failed))}
      >{part.shown}</button
    >{:else}<button class="wikilink" type="button" title={part.link} onclick={stop(() => followLink(item, part.link))}>{part.shown}</button>{/if}{/each}
