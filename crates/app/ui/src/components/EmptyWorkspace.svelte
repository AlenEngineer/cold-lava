<!-- What a view shows when the mine holds no notes yet: what lode reads, what it leaves out, and a way to another folder. -->
<script>
  import { app, chooseMine, openNewNote } from "../lib/store.svelte.js";
  import Icon from "../lib/ui/Icon.svelte";

  const left = $derived(app.summary?.left_out_why);
</script>

<div class="empty">
  <Icon name="inbox" class="glyph" />
  <h2>No notes in this folder yet</h2>
  <p>
    lode reads every .md file in {app.ws?.root} and its subfolders, but not hidden folders or a folder with its own
    .lode.toml or .obsidian/.{left ? ` Here, ${left}.` : ""} Make a note here, or write one in your editor and it shows up at once.
  </p>
  <div>
    <button class="btn primary" type="button" onclick={openNewNote}><Icon name="plus" size="sm" />New note</button>
    <button class="btn" type="button" onclick={chooseMine}>
      <Icon name="folder" size="sm" />Choose another folder
    </button>
  </div>
</div>
