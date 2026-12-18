<!-- What a view shows when the mine holds no notes yet: what lode reads, what it leaves out, and a way to another folder. -->
<script>
  import { app, openFirstRun } from "../lib/store.svelte.js";
  import { leftOut } from "../lib/format.js";
  import Icon from "../lib/ui/Icon.svelte";

  const left = $derived(leftOut(app.summary));
</script>

<div class="empty">
  <Icon name="inbox" class="glyph" />
  <h2>No notes in this folder yet</h2>
  <p>
    lode reads every .md file in {app.ws?.root} and its subfolders, but not hidden folders or a folder with its own
    .lode.toml or .obsidian/.{left ? ` Here, ${left}.` : ""} Write a note in your editor and it shows up here at once.
  </p>
  <div>
    <button class="btn" type="button" onclick={() => openFirstRun({ path: app.ws?.root ?? "" })}>
      <Icon name="folder" size="sm" />Choose another folder
    </button>
  </div>
</div>
