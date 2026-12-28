// The CodeMirror setup a note's text is edited in: its look, its keys, and what a paste or a drop
// does. What Enter and Tab do to lists is lines.js's.

import { closeBrackets, closeBracketsKeymap } from "@codemirror/autocomplete";
import { history, historyKeymap, insertNewline, standardKeymap } from "@codemirror/commands";
import { Compartment, EditorSelection, EditorState } from "@codemirror/state";
import { EditorView, keymap } from "@codemirror/view";
import { changed, entered, lineChanges, tabbed } from "./lines.js";

/** The text fills the pane and scrolls by itself, its lines no longer than read well. */
const theme = EditorView.theme({
  "&": { flex: "1", minHeight: "0", fontSize: "13.5px" },
  // The caret shows where the keys go.
  "&.cm-focused, .cm-content:focus-visible": { outline: "none" },
  ".cm-scroller": { flex: "1", minHeight: "0", overflow: "auto", fontFamily: "var(--mono)", lineHeight: "1.65" },
  ".cm-content": { padding: "18px max(var(--note-pad), 100% - 820px) 40px var(--note-pad)", caretColor: "var(--text)" },
  ".cm-line": { padding: "0" },
});

const historySlot = new Compartment();

/**
 * Updates `view` to `text` from disk, by the lines that differ (`lineChanges`). The scroll stays in
 * place and undo starts over. A caret or selection stays with its unchanged line, and in a line
 * rewritten as one, with the words around it that didn't change. Where neighbouring lines were
 * rewritten together (`blocks`), nothing says which new line is which old one, even with as many as
 * before: one may be gone and another added. So a selection with any of them in it becomes a caret,
 * or typing could replace one that wasn't selected. It goes to the end of the new line at the same
 * place in the block, or of its last: maybe another task's line, but not the middle of a checkbox
 * or a date. A caret does the same where there are more or fewer lines than before, and otherwise
 * stays with the words around it.
 */
export function reload(view, text) {
  const { state } = view;
  const { changes: raw, blocks } = lineChanges(state.doc.toString(), text);
  const changes = state.changes(raw);
  const next = changes.apply(state.doc);
  const ranges = state.selection.ranges.map((range) => {
    // A selection that only ends where a block starts, or starts where it ends, has none of it.
    const hit = blocks.find(({ from, to, even }) =>
      range.empty ? !even && range.from <= to && range.to >= from : range.from < to && range.to > from,
    );
    if (hit) {
      const place = Math.max(0, state.doc.lineAt(range.head).number - 1 - hit.a0);
      return EditorSelection.cursor(next.line(Math.min(hit.b0 + place, hit.b1 - 1) + 1).to);
    }
    const line = state.doc.lineAt(range.from);
    // A trailing append starts with `\n` at EOF; keep a blank-line caret before it,
    // and every other line-start caret after lines inserted above it.
    const isAppend =
      range.from === state.doc.length &&
      raw.some((c) => c.from === range.from && c.to === range.from && c.insert.startsWith("\n"));
    const assoc = range.empty && line.from === range.from && !isAppend ? 1 : -1;
    const mapped = range.map(changes, assoc);
    // CodeMirror's SelectionRange.map can return from > to when a non-empty selection sat inside
    // replaced text; collapse to a cursor at the replacement start so later edits never throw.
    return mapped.from > mapped.to ? EditorSelection.cursor(mapped.to) : mapped;
  });
  view.dispatch({
    changes,
    selection: EditorSelection.create(ranges, state.selection.mainIndex),
    effects: historySlot.reconfigure([]),
  });
  view.dispatch({ effects: historySlot.reconfigure(history()) });
}

let warmed = false;
/** Builds and destroys one detached view on idle so the first real edit has no CodeMirror warm-up cost. */
export function warmEditor() {
  if (warmed) return;
  warmed = true;
  const view = new EditorView({
    doc: "",
    extensions: extensions({ onChange: () => {}, onPasteImages: () => {} }),
    parent: document.createElement("div"),
  });
  view.destroy();
}

/** Makes an edit as lines.js gives it, one step to undo. */
export function apply(view, { from, to, insert, start, end }, userEvent = "input.list") {
  view.dispatch({
    changes: changed(view.state.sliceDoc(from, to), insert, from),
    selection: { anchor: start, head: end },
    userEvent,
    scrollIntoView: true,
  });
}

/** A key's command that makes the edit `editOf` gives for the text and the selection in it, and leaves the key to the next when it gives none. */
const edits = (editOf) => (view) => {
  const { from, to } = view.state.selection.main;
  const edit = editOf(view.state.doc.toString(), from, to);
  if (edit) apply(view, edit);
  return Boolean(edit);
};

/** Enter goes on with a list or ends it, and Tab and Shift+Tab move its lines in and out, or leave the text. */
const KEYS = [
  { key: "Enter", run: edits((text, from, to) => (from === to ? entered(text, from) : null)) },
  { key: "Enter", run: insertNewline, shift: insertNewline },
  { key: "Tab", run: edits((text, from, to) => tabbed(text, from, to, false)), shift: edits((text, from, to) => tabbed(text, from, to, true)) },
  ...closeBracketsKeymap,
  ...historyKeymap,
  ...standardKeymap,
];

/** The image files a paste holds. */
function imagesIn({ files, items }) {
  const held = files.length ? [...files] : [...items].filter((item) => item.kind === "file").map((item) => item.getAsFile());
  return held.filter((file) => file?.type.startsWith("image/"));
}

/**
 * The editor's extensions. `onChange` hears the text after each change, and `onPasteImages` the
 * image files pasted. Any other paste is the editor's own, and so is one that has text too: a
 * spreadsheet's cells come with a picture of them.
 */
export const extensions = ({ onChange, onPasteImages }) => [
  theme,
  EditorView.lineWrapping,
  EditorView.contentAttributes.of({ "aria-label": "The note's text" }),
  historySlot.of(history()),
  closeBrackets(),
  // Not `'` or a backtick: an apostrophe and a code fence are typed as they are.
  EditorState.languageData.of(() => [{ closeBrackets: { brackets: ["(", "[", "{", '"'] } }]),
  keymap.of(KEYS),
  EditorView.domEventHandlers({
    paste({ clipboardData }) {
      if (!clipboardData || clipboardData.getData("text/plain")) return false;
      const images = imagesIn(clipboardData);
      if (images.length) onPasteImages(images);
      // With no text at all, the editor's own paste would only delete what is selected.
      return images.length > 0 || !clipboardData.getData("text/uri-list");
    },
    // The app hears of files dropped on its window by itself (`droppedOnNote`): their text isn't put in here too.
    drop: ({ dataTransfer }) => Boolean(dataTransfer?.files.length),
  }),
  EditorView.updateListener.of((update) => {
    if (update.docChanged) onChange(update.state.doc.toString());
  }),
];
