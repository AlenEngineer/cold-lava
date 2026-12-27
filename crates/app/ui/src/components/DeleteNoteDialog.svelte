<!--
  Asks before the note `app.deleteNote` holds is deleted, saying which notes' links to it are left.
  Cancel has the focus, so a stray Enter deletes nothing; a refusal is said here and the dialog stays.
-->
<script>
  import { linkedSaid } from "../lib/format.js";
  import { app, closeNoteDialog, deleteNote } from "../lib/store.svelte.js";
  import Dialog from "../lib/ui/Dialog.svelte";
  import Refusal from "../lib/ui/Refusal.svelte";

  const { path, backlinks } = app.deleteNote;

  let error = $state(null);
  let writing = $state(false);

  async function submit() {
    writing = true;
    error = await deleteNote(path);
    writing = false;
  }
</script>

<Dialog title="Delete note" top class="compose" onclose={closeNoteDialog} initialFocus=".cancel">
  <p class="which">Delete <span class="mono">{path}</span>? Undo brings it back while this mine stays open.</p>

  {#if backlinks.length}<p class="linked">{linkedSaid(backlinks)} Deleting it leaves {backlinks.length === 1 ? "that link" : "those links"} as written.</p>{/if}
  {#if error}<Refusal verb="deleted" {error} />{/if}

  <div class="foot">
    <button type="button" class="btn cancel" onclick={closeNoteDialog}>Cancel</button>
    <button type="button" class="btn danger" disabled={writing} onclick={submit}>Delete</button>
  </div>
</Dialog>

<style>
  .which { margin: 0; overflow-wrap: anywhere; }
  .foot { display: flex; justify-content: flex-end; gap: 8px; margin-top: 16px; }
  .btn.danger { background: var(--danger); border-color: var(--danger); color: var(--raised); font-weight: 600; }
  .btn.danger:hover { filter: brightness(1.06); }
  .btn[disabled] { opacity: 0.6; }
</style>
