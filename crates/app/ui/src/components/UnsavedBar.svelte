<!--
  The question about the unsaved text in the editor, while `app.editor.pendingLeave` holds back what
  the person asked for: over the text, or in the new-task dialog when that is open over it. `of`
  names the note, where it isn't in sight.
-->
<script>
  import { app, keepEditing, leaveEditor, saveEditor } from "../lib/store.svelte.js";
  import Icon from "../lib/ui/Icon.svelte";
  import Kbd from "../lib/ui/Kbd.svelte";

  let { of = null } = $props();

  const saving = $derived(app.editor?.status === "saving");
</script>

<div class="edit-notice" role="alert">
  <Icon name="alert" size="sm" /><span><b>Unsaved changes</b>{of ? ` in “${of}”` : ""}</span>
  <div class="acts">
    <button class="btn primary" type="button" disabled={saving} {@attach (button) => button.focus()} onclick={saveEditor}>Save</button>
    <button class="btn" type="button" disabled={saving} onclick={leaveEditor}>Discard</button>
    <button class="btn" type="button" onclick={keepEditing}>Keep editing<Kbd keys="Esc" /></button>
  </div>
</div>
