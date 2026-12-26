<!--
  The notices at the foot of the window (`toasts`, store.svelte.js): what was done, with Undo or
  another action, and the warnings that stay until dismissed.
-->
<script>
  import { dismissToast, toasts } from "../store.svelte.js";
  import Icon from "./Icon.svelte";
  import Kbd from "./Kbd.svelte";
  import Parts from "./Parts.svelte";

  function run(t, action) {
    dismissToast(t.id);
    action.run();
  }
</script>

<div class="toasts" id="toasts" aria-live="polite">
  {#each toasts as t (t.id)}
    <div class={["toast", t.kind, t.out && "out", t.actions.length > 2 && "many"]} role={t.kind === "warn" ? "alert" : "status"} data-glyph={t.glyph}>
      <Icon name={t.glyph} />
      <div>
        <div class="t">{t.title}</div>
        {#if t.detail}<div class="d"><Parts parts={t.detail} /></div>{/if}
      </div>
      <div class="acts">
        {#each t.actions as action, i (i)}
          <button class="btn ghost" type="button" onclick={() => run(t, action)}
            >{#if action.glyph}<Icon name={action.glyph} size="sm" />{/if}{action.label}{#if action.key}<Kbd keys={action.key} />{/if}</button
          >
        {/each}
        <button class="x" type="button" aria-label="Dismiss" onclick={() => dismissToast(t.id)}><Icon name="x" size="sm" /></button>
      </div>
    </div>
  {/each}
</div>
