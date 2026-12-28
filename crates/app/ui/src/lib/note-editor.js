// The CodeMirror setup a note's text is edited in: its look, its keys, and what a paste or a drop
// does. What Enter and Tab do to lists is lines.js's.

import { closeBrackets, closeBracketsKeymap } from "@codemirror/autocomplete";
import { history, historyKeymap, insertNewline, standardKeymap } from "@codemirror/commands";
import { EditorSelection, EditorState, Transaction } from "@codemirror/state";
import { EditorView, keymap } from "@codemirror/view";
import { entered, tabbed } from "./lines.js";

/** The text fills the pane and scrolls by itself, its lines no longer than read well. */
const theme = EditorView.theme({
  "&": { flex: "1", minHeight: "0", fontSize: "13.5px" },
  // The caret shows where the keys go.
  "&.cm-focused, .cm-content:focus-visible": { outline: "none" },
  ".cm-scroller": { flex: "1", minHeight: "0", overflow: "auto", fontFamily: "var(--mono)", lineHeight: "1.65" },
  ".cm-content": { padding: "18px max(var(--note-pad), 100% - 820px) 40px var(--note-pad)", caretColor: "var(--text)" },
  ".cm-line": { padding: "0" },
});

/** The one change that makes `was`, which starts `at`, into `now`: how both start and end is no part of it. */
function changed(was, now, at = 0) {
  const most = Math.min(was.length, now.length);
  let head = 0;
  while (head < most && was[head] === now[head]) head++;
  let tail = 0;
  while (tail < most - head && was.at(-1 - tail) === now.at(-1 - tail)) tail++;
  return { from: at + head, to: at + was.length - tail, insert: now.slice(head, now.length - tail) };
}

const splitLines = (text) => text.match(/[^\n]*\n|[^\n]+$/g) ?? [];

/** Diffs `was` to `now` by whole lines so unchanged lines around the caret stay untouched. */
function lineChanges(was, now) {
  if (was === now) return [];
  const a = splitLines(was);
  const b = splitLines(now);
  let head = 0;
  let offset = 0;
  while (head < a.length && head < b.length && a[head] === b[head]) offset += a[head++].length;
  let tail = 0;
  while (tail < a.length - head && tail < b.length - head && a.at(-1 - tail) === b.at(-1 - tail)) tail++;
  const am = a.slice(head, a.length - tail);
  const bm = b.slice(head, b.length - tail);
  const hunk = (aSlice, bSlice, at) => {
    if (aSlice.length === 1 && bSlice.length === 1) return changed(aSlice[0], bSlice[0], at);
    const fromText = aSlice.join("");
    return { from: at, to: at + fromText.length, insert: bSlice.join("") };
  };
  const m = am.length;
  const n = bm.length;
  if (!m && !n) return [];
  if (m * n > 250_000) return [hunk(am, bm, offset)];
  const cols = n + 1;
  const dp = new Int32Array((m + 1) * cols);
  for (let i = m - 1; i >= 0; i--) {
    for (let j = n - 1; j >= 0; j--) {
      dp[i * cols + j] = am[i] === bm[j] ? dp[(i + 1) * cols + j + 1] + 1 : Math.max(dp[(i + 1) * cols + j], dp[i * cols + j + 1]);
    }
  }
  const out = [];
  let [i, j, at] = [0, 0, offset];
  while (i < m || j < n) {
    if (i < m && j < n && am[i] === bm[j]) {
      at += am[i].length;
      i++;
      j++;
      continue;
    }
    const [i0, j0, at0] = [i, j, at];
    while (i < m || j < n) {
      if (i < m && j < n && am[i] === bm[j]) break;
      if (i < m && (j === n || dp[(i + 1) * cols + j] >= dp[i * cols + j + 1])) at += am[i++].length;
      else j++;
    }
    out.push(hunk(am.slice(i0, i), bm.slice(j0, j), at0));
  }
  return out;
}

/** What makes `state` hold `text`, as read from the file: the caret stays by its words, and undo doesn't take it back. */
export function minimalChange(state, text) {
  const changes = state.changes(lineChanges(state.doc.toString(), text));
  const ranges = state.selection.ranges.map((range) => {
    const line = state.doc.lineAt(range.from);
    // Keep a caret at the start of a non-empty line on that line when new lines are inserted above it.
    const assoc = range.empty && line.from === range.from && line.length > 0 ? 1 : -1;
    return range.map(changes, assoc);
  });
  return {
    changes,
    selection: EditorSelection.create(ranges, state.selection.mainIndex),
    annotations: Transaction.addToHistory.of(false),
  };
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
  history(),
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
