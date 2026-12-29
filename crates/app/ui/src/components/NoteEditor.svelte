<!--
  The text of the note `app.editor` holds when this is mounted, to edit. Mounted anew for each
  `app.editor`, so one note's undo never reaches another's text. What is typed goes to its draft,
  and a draft changed from outside, as when the file is read again, comes back into the text.
-->
<script>
  import { EditorView } from "@codemirror/view";
  import { onMount } from "svelte";
  import { marks, notes } from "../lib/api.js";
  import { apply, extensions, reload } from "../lib/note-editor.js";
  import { addImages, app, holdText } from "../lib/store.svelte.js";

  const editor = app.editor;
  let host;
  let view;
  /** The text as `view` has it. */
  let held = editor.draft;

  onMount(() => {
    const onChange = (text) => (editor.draft = held = text);
    // With nothing selected, keep cut and copy from reaching CodeMirror's line-wise handler
    // without preventDefault, which would clear the clipboard.
    const noEmptyClip = (event) => {
      if (view.state.selection.ranges.every((r) => r.empty)) event.stopPropagation();
    };
    host.addEventListener("cut", noEmptyClip, true);
    host.addEventListener("copy", noEmptyClip, true);
    view = new EditorView({
      doc: held,
      extensions: extensions({ onChange, onPasteImages: addImages, marksOf: marks, notesFor: notes, tagsNow: () => app.summary?.tags ?? [] }),
      parent: host,
    });
    const letGo = holdText({
      focus(at) {
        if (at !== null) view.dispatch({ selection: { anchor: at }, scrollIntoView: true });
        view.focus();
      },
      insert(text, over) {
        const { from, to } = view.state.selection.main;
        const start = over ? from : to;
        const end = start + text.length;
        view.focus();
        apply(view, { from: start, to, insert: text, start: end, end }, "input.paste");
      },
    });
    return () => {
      letGo();
      host.removeEventListener("cut", noEmptyClip, true);
      host.removeEventListener("copy", noEmptyClip, true);
      view.destroy();
    };
  });

  $effect(() => {
    const next = editor.draft;
    if (next !== held) {
      reload(view, next);
      held = next;
    }
  });
</script>

<div class="note-editor" id="note-text" bind:this={host}></div>

<style>
  .note-editor { flex: 1; min-height: 0; display: flex; flex-direction: column; }
</style>
