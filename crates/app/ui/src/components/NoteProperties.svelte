<!--
  The tags and frontmatter of `page`, the note in the pane: a tag or property is added in a field
  below the others, a value is edited in its place, and `×` takes one out. What a name or value may
  be is the engine's to say (frontmatter.rs): a change it refuses keeps its field open.
-->
<script>
  import { tick } from "svelte";
  import { editFrontmatter, queryTag, syncSelection } from "../lib/store.svelte.js";
  import Icon from "../lib/ui/Icon.svelte";

  let { page } = $props();

  const tags = $derived(page.note.tags ?? []);
  const properties = $derived(page.note.properties ?? {});
  /** The numbers among them, as the note writes them: `2.50`, where `properties` has 2.5. */
  const numbers = $derived(page.number_texts ?? {});
  const props = $derived(Object.entries(properties).filter(([key]) => key !== "tags"));

  /**
   * The tag or property being typed, as the `PropChange` (model.rs) it makes: `{ op, tag }`, or
   * `{ op, key, value }`, with `was`, the value the note holds as text, when it is typed over.
   */
  let typed = $state(null);
  let sending = false;

  /**
   * The exact one-line text a field for the property `key` can open on, or `null` when its value
   * can't be held in a one-line input without losing something (lists, mappings, multi-line text,
   * or a number the engine doesn't give the text of).
   */
  function editableText(key) {
    const v = properties[key];
    if (v === null) return "";
    if (typeof v === "string") return /[\n\r]/.test(v) ? null : v;
    if (typeof v === "number") return numbers[key] ?? null;
    if (typeof v === "boolean") return String(v);
    return null;
  }

  const addTag = () => (typed = { op: "add-tag", tag: "" });
  const addProperty = () => (typed = { op: "add-property", key: "", value: "" });
  function editProperty(key) {
    const text = editableText(key);
    if (text === null) return;
    typed = { op: "set-property", key, value: text, was: text };
  }

  // Another program changed the value being typed over: what was typed stays, an untouched field
  // takes the new editable text (or closes if it is no longer one-line editable), and one whose
  // property is gone closes.
  $effect(() => {
    if (typed?.op !== "set-property") return;
    if (!Object.hasOwn(properties, typed.key)) return void endTyping();
    const now = editableText(typed.key);
    if (now === typed.was) return;
    if (typed.value === typed.was) {
      if (now === null) return void endTyping();
      typed.value = now;
    }
    typed.was = now;
  });

  /** Puts what was being typed away, with the keys back in the list. */
  async function endTyping() {
    typed = null;
    await tick();
    syncSelection();
  }

  /** Enter in a field makes the change; the field stays when it wasn't made. */
  async function submitTyped() {
    if (sending) return;
    const mine = typed;
    const { was, ...change } = mine;
    if (change.value === was && was != null) return endTyping();
    sending = true;
    const made = await editFrontmatter(change);
    sending = false;
    if (made && typed === mine) endTyping();
  }

  /** Enter and Esc in a field are its own; the window's keys leave the rest to it (`inField`, App.svelte). */
  function typedKeys(e) {
    if (e.isComposing || (e.key !== "Enter" && e.key !== "Escape")) return;
    e.preventDefault();
    if (e.key === "Enter") submitTyped();
    else endTyping();
  }

  /** Puts the keys in a field just shown. */
  function takeKeys(field) {
    field.focus();
    field.select();
  }
</script>

{#snippet value(key, v)}
  {#if v == null || v === ""}
    <span class="muted">empty</span>
  {:else if Array.isArray(v)}
    {#each v as each, i (i)}<span class="chip">{typeof each === "object" ? JSON.stringify(each) : String(each)}</span>{/each}
  {:else if typeof v === "object"}
    <span class="mono">{JSON.stringify(v)}</span>
  {:else if typeof v === "number"}
    <span class="mono">{numbers[key] ?? v}</span>
  {:else}
    {String(v)}
  {/if}
{/snippet}

<!-- A field for one word or value of `typed`. `first`: it takes the keys when it is shown. -->
{#snippet field(name, label, first)}
  <input
    class="input"
    type="text"
    aria-label={label}
    placeholder={name === "key" ? "name" : name}
    spellcheck="false"
    autocomplete="off"
    bind:value={typed[name]}
    onkeydown={typedKeys}
    {@attach first && takeKeys}
  />
{/snippet}

{#snippet removes(label, change)}
  <button class="x" type="button" aria-label={label} title={label} onclick={() => editFrontmatter(change)}><Icon name="x" size="sm" /></button>
{/snippet}

{#snippet tagAdder()}
  {#if typed?.op === "add-tag"}
    {@render field("tag", "New tag", true)}
  {:else}
    <button class="btn ghost" type="button" onclick={addTag}><Icon name="plus" size="sm" />Tag</button>
  {/if}
{/snippet}

{#if tags.length || props.length}
  <table class="props">
    <tbody>
      {#if tags.length}
        <tr>
          <th>tags</th>
          <td colspan="2">
            <div class="prop-line">
              {#each tags as tag (tag)}
                <span class="prop-tag">
                  <button class="chip" type="button" title="Query #{tag}" onclick={() => queryTag(tag)}>#{tag}</button>
                  {#if page.frontmatter_tags.includes(tag)}{@render removes(`Remove #${tag}`, { op: "remove-tag", tag })}{/if}
                </span>
              {/each}
              {@render tagAdder()}
            </div>
          </td>
        </tr>
      {/if}
      {#each props as [key, v] (key)}
        <tr>
          <th>{key}</th>
          <td>
            {#if typed?.op === "set-property" && typed.key === key}
              {@render field("value", `Value of ${key}`, true)}
            {:else if editableText(key) !== null}
              <button class="prop-value" type="button" title="Edit {key}" onclick={() => editProperty(key)}>{@render value(key, v)}</button>
            {:else}
              {@render value(key, v)}
            {/if}
          </td>
          <td class="prop-end">{@render removes(`Remove property ${key}`, { op: "remove-property", key })}</td>
        </tr>
      {/each}
    </tbody>
  </table>
{/if}
<div class="prop-line">
  {#if !tags.length}{@render tagAdder()}{/if}
  {#if typed?.op === "add-property"}
    {@render field("key", "Property name", true)}
    {@render field("value", "Property value")}
  {:else}
    <button class="btn ghost" type="button" onclick={addProperty}><Icon name="plus" size="sm" />Property</button>
  {/if}
</div>
