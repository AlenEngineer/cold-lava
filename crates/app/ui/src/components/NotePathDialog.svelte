<!--
  Where a note goes in the mine: a new one while `app.newNote` is set, or the one `app.renameNote`
  holds, renamed or moved. Enter makes the note and opens it in the editor, where its text is
  written, or takes the one renamed there; a refusal is said here and the dialog stays.
-->
<script>
  import { tick } from "svelte";
  import { linkedSaid } from "../lib/format.js";
  import { addNote, app, closeNewNote, closeNoteDialog, renameNote } from "../lib/store.svelte.js";
  import Dialog from "../lib/ui/Dialog.svelte";
  import Kbd from "../lib/ui/Kbd.svelte";
  import Refusal from "../lib/ui/Refusal.svelte";

  const { path, backlinks } = app.renameNote ?? { path: null, backlinks: [] };
  const says = path
    ? { title: "Rename or move note", id: "rename-note-path", button: "Rename", verb: "renamed", close: closeNoteDialog }
    : { title: "New note", id: "new-note-path", button: "Make note", verb: "made", close: closeNewNote };

  let typed = $state(path?.replace(/\.md$/, "") ?? "");
  let error = $state(null);
  let shake = $state(false);
  let writing = $state(false);
  let input = $state(null);

  function nudge(said) {
    error = said;
    shake = false;
    requestAnimationFrame(() => (shake = true));
    tick().then(() => input?.focus());
  }

  async function submit() {
    if (writing) return;
    if (!typed.trim()) return nudge({ reason: "Type a name for the note first" });
    writing = true;
    const refused = await (path ? renameNote(path, typed) : addNote(typed));
    writing = false;
    if (refused) nudge(refused);
  }

  function keys(e) {
    if (e.key !== "Enter" || e.isComposing) return;
    e.preventDefault();
    submit();
  }
</script>

<Dialog title={says.title} top class="compose" onclose={says.close} initialFocus="#{says.id}">
  <input
    bind:this={input}
    bind:value={typed}
    class={["input", "mono", "note-path", shake && "shake"]}
    id={says.id}
    placeholder="Notes/Idea.md"
    aria-label="Where the note goes in the mine"
    aria-describedby="note-goes"
    spellcheck="false"
    autocomplete="off"
    onkeydown={keys}
    oninput={() => (error = null)}
  />
  <p class="tip" id="note-goes">A name, with the folders it is in. A folder that isn't there is made, and .md is added when you leave it out.</p>

  {#if backlinks.length}<p class="linked">{linkedSaid(backlinks)} Renaming won't rewrite {backlinks.length === 1 ? "that link" : "those links"}.</p>{/if}
  {#if error}<Refusal verb={says.verb} {error} />{/if}

  <div class="foot">
    <button type="button" class="btn primary" disabled={writing} onclick={submit}>{says.button} <Kbd keys="↵" /></button>
  </div>
</Dialog>

<style>
  .note-path { height: 38px; font-size: 14px; }
  .shake { animation: shake 320ms ease; }
  .tip { margin: 8px 2px 0; color: var(--text-3); font-size: 12px; }
  .foot { display: flex; justify-content: flex-end; margin-top: 16px; }
  .foot .btn[disabled] { opacity: 0.6; }
</style>
