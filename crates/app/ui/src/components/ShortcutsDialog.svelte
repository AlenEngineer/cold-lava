<!-- The list of keys: those that work anywhere, in lists, in Day, in History and Map, in a note, and every action on a task (`ACTIONS`). -->
<script>
  import { ACTIONS, app } from "../lib/store.svelte.js";
  import Dialog from "../lib/ui/Dialog.svelte";
  import Kbd from "../lib/ui/Kbd.svelte";

  /** Each part of the left column, and NOTE under the tasks' keys: its heading and its `[keys, what they do]`, the words a string or a list of words and `{ kbd }`. */
  const PARTS = [
    [
      "Anywhere",
      [
        [["g", "n"], "Notes"],
        [["g", "a"], "Agenda"],
        [["g", "d"], "Day"],
        [["g", "q"], "Query"],
        [["g", "h"], "History"],
        [["g", "m"], "Map"],
        [["Ctrl", "K"], ["Jump to or create a note, as ", { kbd: "Ctrl" }, { kbd: "P" }, " does"]],
        ["N", "New note"],
        ["/", "Search notes, or the query's text"],
        [",", "Settings"],
        ["?", "This list"],
        ["Esc", "Close, leave a field, go back"],
        [["Alt", "←", "→"], "Back, forward through what you looked at"],
        [["Ctrl", "Z"], ["Undo, as ", { kbd: "u" }, " does"]],
      ],
    ],
    [
      "Lists",
      [
        [["j", "k"], "Next, previous row"],
        ["Enter", "Open the note (in a note: its tasks)"],
        ["o", "Open in Obsidian"],
        ["e", "Open in your editor"],
      ],
    ],
    [
      "Day",
      [
        [["[", "]"], "Previous, next day"],
        ["t", "Back to today"],
        [["Alt", "↑", "↓"], "A task's time 15 minutes earlier, later; here they never move it in its note"],
      ],
    ],
    [
      "History and Map",
      [
        [["←", "→", "↑", "↓"], "Another day; on the map, the next note that way"],
        ["b", "Read the git history, when offered"],
        [["+", "-", "0"], "Zoom the map in, out, to every note"],
      ],
    ],
  ];

  const NOTE = [
    "A note in Notes",
    [
      ["i", "Edit its text"],
      ["Enter", "In a list, the next item; on an empty one, the end of the list"],
      ["Tab", "In a list, into the item above; with Shift, back out of it"],
      [["Ctrl", "V"], "Paste text, or an image, kept beside the note; one can be dropped in too"],
      [["Ctrl", "S"], "Save it"],
      ["Esc", "Back to reading; asks about unsaved text first"],
    ],
  ];
</script>

{#snippet part([heading, rows])}
  <h4>{heading}</h4>
  <dl>
    {#each rows as [keys, what] (what)}
      <dt><Kbd {keys} /></dt>
      <dd>{#each [what].flat() as part, i (i)}{#if typeof part === "string"}{part}{:else}<kbd>{part.kbd}</kbd>{/if}{/each}</dd>
    {/each}
  </dl>
{/snippet}

{#if app.keysOpen}
  <Dialog title="Keyboard" id="keys" initialFocus={"[aria-label='Close']"} onclose={() => (app.keysOpen = false)}>
    <div class="keymap">
      <div>
        {#each PARTS as each (each[0])}{@render part(each)}{/each}
      </div>
      <div>
        <h4>Tasks</h4>
        <dl id="task-keys">
          {#each Object.entries(ACTIONS) as [name, action] (name)}
            <dt><Kbd combo={action.keys[0]} /></dt>
            <dd>{action.label}</dd>
          {/each}
        </dl>
        <p class="keys-note">Right-click a task for the same, with the mouse.</p>
        {@render part(NOTE)}
      </div>
    </div>
  </Dialog>
{/if}
