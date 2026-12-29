// The CodeMirror setup a note's text is edited in: its look, its keys, and what a paste or a drop
// does. What Enter and Tab do to lists is lines.js's.

import { closeBrackets, closeBracketsKeymap } from "@codemirror/autocomplete";
import { history, historyKeymap, insertNewline, standardKeymap } from "@codemirror/commands";
import { ChangeSet, Compartment, EditorSelection, EditorState, StateEffect, StateField, Transaction } from "@codemirror/state";
import { Decoration, EditorView, keymap, ViewPlugin } from "@codemirror/view";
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

const setMarks = StateEffect.define();
/** What the engine marks in the text, moved along by each edit until it answers again. */
const marksField = StateField.define({
  create: () => Decoration.none,
  update: (marks, tr) => tr.effects.find((e) => e.is(setMarks))?.value ?? marks.map(tr.changes),
  provide: (field) => EditorView.decorations.from(field),
});

/** How long typing rests before the engine is asked again, in ms. */
const TYPING_RESTS = 80;

/** Keeps the text's marks as the engine reads them: `marksOf` gives those of a text (api.js `marks`). */
const marking = (marksOf) =>
  ViewPlugin.fromClass(
    class {
      /** The asks not yet answered, oldest first, each with the edits made since it. */
      asks = [];
      /** Marks that came while an input method composes a word: they wait for its end, so nothing is redrawn under it. */
      waiting = null;

      constructor(view) {
        this.view = view;
        this.ask();
      }

      update({ docChanged, changes, transactions }) {
        if (!docChanged) return;
        for (const ask of this.asks) ask.since = ask.since.composeDesc(changes.desc);
        this.waiting &&= this.waiting.map(changes);
        // What a person does has a user event, and text read from disk (`reload`) none.
        const typed = transactions.some((tr) => tr.annotation(Transaction.userEvent));
        clearTimeout(this.timer);
        this.timer = setTimeout(() => this.ask(), typed ? TYPING_RESTS : 0);
      }

      async ask() {
        const { doc } = this.view.state;
        const ask = { since: ChangeSet.empty(doc.length).desc };
        this.asks.push(ask);
        // A failure costs only colour: the marks there stay, and the next edit asks again.
        const marks = await marksOf(doc.toString()).catch(() => null);
        const at = this.asks.indexOf(ask);
        // Not there: a later ask was answered first, or the editor is gone.
        if (at < 0) return;
        this.asks.splice(marks ? 0 : at, marks ? at + 1 : 1);
        if (!marks) return;
        const ranges = marks.map(({ from, to, kind }) => Decoration.mark({ class: `cm-lode-${kind}` }).range(from, to));
        this.waiting = Decoration.set(ranges, true).map(ask.since);
        this.show();
      }

      show() {
        if (!this.waiting || this.view.compositionStarted) return;
        const effects = setMarks.of(this.waiting);
        this.waiting = null;
        this.view.dispatch({ effects });
      }

      destroy() {
        clearTimeout(this.timer);
        this.asks = [];
        this.waiting = null;
      }
    },
    {
      eventHandlers: {
        // Once the editor has read the word composed, which it does right after this event.
        compositionend() {
          setTimeout(() => this.show());
        },
      },
    },
  );

const historySlot = new Compartment();

/**
 * Updates `view` to `text` from disk, by the lines that differ (`lineChanges`). The scroll stays in
 * place and undo starts over. A caret or selection that no change touches stays with its text. Text
 * put in right at such a caret goes ahead of it, unless it starts with whitespace after the line's
 * indent and any `>`, or lines are only added after it at the note's end. A selection with any of a
 * change in it, and a caret touching text replaced on its own line, or lines deleted or rewritten as
 * more or fewer (`blocks`), becomes a caret at the end of the line it ended on, never inside a
 * checkbox or a date. A selection of whole lines ended on the last of them. In `blocks` that line is
 * the new one at the same place, or the block's or the note's last. Where neighbouring lines change
 * together, or over 2,000 edits come at once, it may now be another task's (#764).
 */
export function reload(view, text) {
  const { state } = view;
  const { changes: raw, blocks } = lineChanges(state.doc.toString(), text);
  const changes = state.changes(raw);
  const next = changes.apply(state.doc);
  const ranges = state.selection.ranges.map((range) => {
    const cut = !range.empty && raw.some((c) => c.from < range.to && c.to > range.from);
    // A selection of whole lines ends at the start of the next one, which isn't in it.
    const wholeLines = cut && range.head === range.to && state.doc.lineAt(range.to).from === range.to;
    const head = wholeLines ? range.to - 1 : range.head;
    const line = state.doc.lineAt(head);
    const atEnd = head === state.doc.length ? raw.filter((c) => c.from === head && c.to === head) : [];
    const isAppend = atEnd.length > 0 && atEnd.every((c) => c.insert.startsWith("\n"));
    // Text put in at the caret goes ahead of it, unless it starts with a space after the line's indent and any `>`, or is an EOF append.
    const spaced =
      /[^\s>]/.test(state.doc.sliceString(line.from, head)) &&
      raw.every((c) => c.from !== head || c.to !== head || /^\s/.test(c.insert));
    const assoc = spaced || isAppend ? -1 : 1;
    if (range.empty || cut) {
      const hit = blocks.find(({ from, to }) => from <= head && head <= to);
      if (hit) {
        const place = line.number - 1 - hit.a0;
        const target = hit.b0 === hit.b1 ? Math.min(hit.b0, next.lines - 1) : Math.min(hit.b0 + place, hit.b1 - 1);
        return EditorSelection.cursor(next.line(target + 1).to);
      }
      if (cut || raw.some((c) => c.from >= line.from && c.from < c.to && c.from <= head && c.to >= head)) {
        return EditorSelection.cursor(next.lineAt(changes.mapPos(head, assoc)).to);
      }
    }
    return range.map(changes, assoc);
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
    extensions: extensions({ onChange: () => {}, onPasteImages: () => {}, marksOf: async () => [] }),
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
 * The editor's extensions. `onChange` hears the text after each change, `marksOf` gives a text's
 * marks (api.js `marks`), and `onPasteImages` hears the image files pasted. Any other paste is the
 * editor's own, and so is one that has text too: a spreadsheet's cells come with a picture of them.
 */
export const extensions = ({ onChange, onPasteImages, marksOf }) => [
  theme,
  marksField,
  marking(marksOf),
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
