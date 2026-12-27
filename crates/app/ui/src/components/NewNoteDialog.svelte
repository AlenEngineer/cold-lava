<!--
  The new-note dialog, while `app.newNote` is set: the note's path in the mine. Enter makes the note
  and opens it in the editor, where its text is written; a refusal is said here and the dialog stays.
-->
<script>
  import { tick } from "svelte";
  import { addNote, closeNewNote } from "../lib/store.svelte.js";
  import Dialog from "../lib/ui/Dialog.svelte";
  import Kbd from "../lib/ui/Kbd.svelte";
  import Refusal from "../lib/ui/Refusal.svelte";

  let typed = $state("");
  let error = $state(null);
  let shake = $state(false);
  let making = $state(false);
  let input = $state(null);

  function nudge(said) {
    error = said;
    shake = false;
    requestAnimationFrame(() => (shake = true));
    tick().then(() => input?.focus());
  }

  async function submit() {
    if (making) return;
    if (!typed.trim()) return nudge({ reason: "Type a name for the note first" });
    making = true;
    const refused = await addNote(typed);
    making = false;
    if (refused) nudge(refused);
  }

  function keys(e) {
    if (e.key !== "Enter" || e.isComposing) return;
    e.preventDefault();
    submit();
  }
</script>

<Dialog title="New note" top class="compose" onclose={closeNewNote} initialFocus="#new-note-path">
  <input
    bind:this={input}
    bind:value={typed}
    class={["input", "mono", shake && "shake"]}
    id="new-note-path"
    placeholder="Notes/Idea.md"
    aria-label="Where the note goes in the mine"
    aria-describedby="new-note-goes"
    spellcheck="false"
    autocomplete="off"
    onkeydown={keys}
    oninput={() => (error = null)}
  />
  <p class="tip" id="new-note-goes">A name, with the folders it is in. A folder that isn't there is made, and .md is added when you leave it out.</p>

  {#if error}<Refusal verb="made" {error} />{/if}

  <div class="foot">
    <button type="button" class="btn primary" disabled={making} onclick={submit}>Make note <Kbd keys="↵" /></button>
  </div>
</Dialog>

<style>
  #new-note-path { height: 38px; font-size: 14px; }
  .shake { animation: shake 320ms ease; }
  .tip { margin: 8px 2px 0; color: var(--text-3); font-size: 12px; }
  .foot { display: flex; justify-content: flex-end; margin-top: 16px; }
  .foot .btn[disabled] { opacity: 0.6; }
</style>
