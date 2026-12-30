// The CodeMirror setup a note's text is edited in: its look, its keys, the notes and tags it
// offers, and what a paste or a drop does. What Enter and Tab do to lists is lines.js's.

import { acceptCompletion, autocompletion, closeBrackets, closeBracketsKeymap, closeCompletion, completionStatus, moveCompletionSelection } from "@codemirror/autocomplete";
import { history, historyKeymap, insertNewline, invertedEffects, standardKeymap } from "@codemirror/commands";
import { ChangeSet, Compartment, EditorSelection, EditorState, Prec, StateEffect, StateField, Text, Transaction } from "@codemirror/state";
import { Decoration, EditorView, keymap, runScopeHandlers, showTooltip, ViewPlugin } from "@codemirror/view";
import { bestFirst, folderOf, plural } from "./format.js";
import { changed, entered, lineChanges, tabbed } from "./lines.js";

/** The list of notes and tags offered. */
const LIST = ".cm-tooltip.cm-tooltip-autocomplete";

/** The text fills the pane and scrolls by itself, its lines no longer than read well. What it offers looks as the app's menus do. */
const theme = EditorView.theme({
  "&": { flex: "1", minHeight: "0", fontSize: "13.5px" },
  // The caret shows where the keys go.
  "&.cm-focused, .cm-content:focus-visible": { outline: "none" },
  ".cm-scroller": { flex: "1", minHeight: "0", overflow: "auto", fontFamily: "var(--mono)", lineHeight: "1.65" },
  ".cm-content": { padding: "18px max(var(--note-pad), 100% - 820px) 40px var(--note-pad)", caretColor: "var(--text)" },
  ".cm-line": { padding: "0" },
  [LIST]: { border: "1px solid var(--border-strong)", borderRadius: "8px", background: "var(--raised)", color: "var(--text)", boxShadow: "var(--shadow)" },
  [`${LIST} > ul`]: { maxHeight: "260px", padding: "4px", fontFamily: "var(--font)", fontSize: "13px" },
  [`${LIST} > ul > li`]: { display: "flex", gap: "16px", padding: "4px 8px", borderRadius: "var(--radius)", lineHeight: "1.45" },
  [`${LIST} > ul > li[aria-selected]`]: { background: "var(--sel)", color: "var(--text)" },
  ".cm-completionLabel": { minWidth: "0", overflow: "hidden", textOverflow: "ellipsis" },
  // A long folder is cut before the note's title is.
  ".cm-completionDetail": { marginLeft: "auto", maxWidth: "45%", flexShrink: "1", overflow: "hidden", textOverflow: "ellipsis", whiteSpace: "nowrap", color: "var(--text-3)", fontSize: "11.5px", fontStyle: "normal" },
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
        const styled = marks.filter(({ kind }) => kind !== "ignored");
        const ranges = styled.map(({ from, to, kind }) => Decoration.mark({ class: `cm-lode-${kind}` }).range(from, to));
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

/** `ask`, asked once while the text stays the same: the marks and what is offered share an answer. */
function sharing(ask) {
  let last = {};
  return (text) => {
    if (last.text !== text) last = { text, answer: ask(text) };
    return last.answer;
  };
}

/** Puts the link picked in place of the target the caret is in, and the caret after the `]]`, which is added when the engine has no `mark` of a link there, or before the heading or shown text it keeps. */
const putLink = (mark) => (view, { label }, from, to) => {
  const bare = mark && mark.to === mark.target_end + 2;
  const insert = mark ? label : `${label}]]`;
  view.dispatch({
    changes: { from, to, insert },
    selection: { anchor: from + insert.length + (bare ? 2 : 0) },
    userEvent: "input.complete",
    scrollIntoView: true,
  });
};

/**
 * The mark of the wikilink `typed` opens, with the caret at `pos` in its target, or undefined when none is
 * closed there. `marks` are the whole text's, with `letter` at the caret. Where they have none, as in a
 * footnote or a table cell cut at a `|`, the engine is asked about the line from the `[[` alone.
 */
async function linkMark(marksOf, state, typed, pos, letter, marks) {
  const whole = marks.find(({ from, target_end }) => from <= typed.from && pos <= target_end);
  if (whole) return whole;
  const start = typed.from;
  const rest = state.sliceDoc(start, pos) + letter + state.sliceDoc(pos, state.doc.lineAt(pos).to);
  const mark = (await marksOf(rest)).find(({ from, target_end }) => from === 0 && pos - start <= target_end);
  return mark && { ...mark, from: start, to: mark.to + start, target_end: mark.target_end + start };
}

/** Whether notes or tags are offered on screen, for the words typed or, until the engine answers, for those before. */
const offersShown = (state) => state.facet(showTooltip).some(Boolean);

/** The keys that act on what is offered, but for Esc. */
const HELD_KEYS = ["ArrowDown", "ArrowUp", "Enter", "Tab"];
/** The keys that do nothing by themselves: another key, or a word composed, comes after them. */
const BARE_KEYS = ["Shift", "Control", "Alt", "Meta", "AltGraph", "CapsLock", "Dead", "Process"];

/**
 * Holds the keys for a list on screen that waits for a newer answer. A key held always acts, by
 * `press`, unless Esc drops it: on the list once the answer comes, or on the text when nothing is
 * offered or the person does something else first.
 */
const holding = ViewPlugin.fromClass(
  class {
    held = [];

    constructor(view) {
      this.view = view;
    }

    update({ state }) {
      // Not here: an update can't make another.
      if (this.held.length && completionStatus(state) !== "pending") queueMicrotask(() => this.press());
    }

    /** The one way out of the wait: presses the keys held, on the text when the list still waits, which closes it. */
    press() {
      const { held, view } = this;
      if (!held.length) return;
      this.held = [];
      if (completionStatus(view.state) === "pending") closeCompletion(view);
      for (const event of held) {
        const ran = runScopeHandlers(view, event, "editor");
        // The browser's own Tab leaves the text, and was stopped when the key was held.
        if (!ran && event.key === "Tab") return view.contentDOM.blur();
      }
    }

    destroy() {
      this.held = [];
    }
  },
  {
    eventHandlers: {
      keydown(event, { state }) {
        if (BARE_KEYS.includes(event.key)) return false;
        const plain = !(event.shiftKey || event.ctrlKey || event.altKey || event.metaKey);
        const holds = plain && HELD_KEYS.includes(event.key) && offersShown(state) && completionStatus(state) === "pending";
        if (holds) this.held.push(event);
        else if (event.key === "Escape") this.held = [];
        else this.press();
        return holds;
      },
      // What else a person does before the answer comes after the keys held, as it was done.
      mousedown() {
        this.press();
      },
      compositionstart() {
        this.press();
      },
      blur() {
        this.press();
      },
    },
  },
);

/**
 * What typing `[[` and `#` offers: the notes `notesFor` finds for the words after `[[`, best first,
 * and the tags `tagsFor` finds for the start of the one the caret is in. What is a link or a tag, and
 * where none is read, is as `marksOf` says of the text now: the marks on screen may be of the text before the last keys.
 */
function offering(marksOf, { notesFor, tagsFor }) {
  const links = async ({ state, pos }, typed) => {
    const words = typed.text.slice(2);
    // `[[]]` is no link: with no words yet, the engine is asked as though a letter were there.
    const letter = words ? "" : "x";
    const text = state.sliceDoc(0, pos) + letter + state.sliceDoc(pos);
    const [found, marks] = await Promise.all([notesFor(words, true), marksOf(text)]);
    if (marks.some(({ kind, from, to }) => (kind === "code" || kind === "ignored") && from <= typed.from && typed.from < to)) return null;
    const mark = await linkMark(marksOf, state, typed, pos, letter, marks);
    const apply = putLink(mark);
    const options = bestFirst(found).filter((note) => note.link).map(({ link, title, path }) => ({ label: link, displayLabel: title, detail: folderOf(path), apply }));
    return { from: typed.from + 2, to: mark ? mark.target_end - letter.length : pos, options };
  };
  const tags = async ({ state, pos }, typed) => {
    const [found, marks] = await Promise.all([tagsFor(typed.text.slice(1)), marksOf(state.doc.toString())]);
    const mark = marks.find(({ kind, from, to }) => kind === "tag" && from < pos && pos <= to);
    if (!mark) return null;
    // Written in full already: Enter is for a new line, and a `/` offers the tags under it.
    const whole = pos === mark.to ? found : await tagsFor(state.sliceDoc(mark.from + 1, mark.to));
    if (whole.some((t) => t.exact)) return null;
    return { from: mark.from + 1, to: mark.to, options: found.map(({ tag, notes }) => ({ label: tag, detail: plural(notes, "note") })) };
  };
  /** The source that asks `find` once `typed` is before the caret. Unfiltered, so what it finds stays in its order. */
  const after = (typed, find) => async (context) => {
    const match = context.matchBefore(typed);
    if (!match) return null;
    // A failed ask costs only the offer: what is typed stays as it is, and the next key asks again.
    const offer = await find(context, match).catch(() => null);
    // No options rather than null: after a null, CodeMirror doesn't ask about what was typed meanwhile.
    return { from: match.from, options: [], ...offer, filter: false };
  };
  const offers = autocompletion({
    override: [after(/\[\[[^[\]|#]*/, links), after(/#[^\s#]+/, tags)],
    defaultKeymap: false,
    icons: false,
    activateOnTypingDelay: 0,
    interactionDelay: 0,
  });
  return [Prec.highest(holding), offers];
}

/** What reads the text as the engine does: its marks and what it offers, both by `marksOf`. */
const marksAndOffers = (marksOf, lists) => [marking(marksOf), offering(marksOf, lists)];

const historySlot = new Compartment();

const setTail = StateEffect.define();
/**
 * The fields or block id that end the line of a caret `reload` put before them, `{ from, to, text }`,
 * with the space ahead of them, while the caret stays there: words typed at `from` go ahead of them.
 * An edit keeps them while the caret's line still ends in `text` with the caret before it, however
 * much else it replaces (Tab on a task with subtasks puts in all their lines again), and so does a
 * key that leaves the caret where it was or moves it forward, up to `from`. Null once the caret moves
 * back or past `from`, or they are edited.
 */
const tailField = StateField.define({
  create: () => null,
  update(tail, tr) {
    // Undoing several edits at once has the effect of each, the first edit's last.
    const set = tr.effects.findLast((e) => e.is(setTail));
    const held = set ? set.value : tail;
    if (!held) return null;
    const { empty, head } = tr.newSelection.main;
    if (!tr.docChanged) {
      const stays = set || (empty && tr.startState.selection.main.head <= head && head <= held.from);
      return stays ? held : null;
    }
    // One set with an edit is checked too: redoing Tab can put the caret on a subtask's line.
    const { text, to } = tr.newDoc.lineAt(head);
    const from = to - held.text.length;
    // Typing may leave the caret short of `from`, inside a bracket closed for it.
    return empty && text.endsWith(held.text) && head <= from ? { from, to, text: held.text } : null;
  },
});

/**
 * Keeps a line's tail (`tailField`) on it: of what is put in at the caret before the tail, by any
 * key or paste, a line break and what follows it goes after the tail. Undo brings the tail back with
 * the text; redo after it doesn't.
 */
const keepsTail = [
  tailField,
  EditorState.transactionFilter.of((tr) => {
    const tail = tr.startState.field(tailField);
    if (!tail || !tr.isUserEvent("input")) return tr;
    const edits = [];
    tr.changes.iterChanges((from, to, _from, _to, insert) => edits.push({ from, to, insert: insert.toString() }));
    const [{ from, to, insert } = {}, ...others] = edits;
    const at = insert?.indexOf("\n") ?? -1;
    // Text dropped elsewhere goes where it was dropped.
    if (at < 0 || others.length || to !== tr.startState.selection.main.head) return tr;
    return {
      changes: [
        { from, to, insert: insert.slice(0, at) },
        { from: tail.to, insert: insert.slice(at) },
      ],
      selection: { anchor: tail.to - (to - from) + insert.length },
      effects: setTail.of(null),
      userEvent: tr.annotation(Transaction.userEvent),
      scrollIntoView: tr.scrollIntoView,
    };
  }),
  invertedEffects.of((tr) => {
    const [was, now] = [tr.startState.field(tailField), tr.state.field(tailField)];
    return tr.docChanged && was !== now ? [setTail.of(was)] : [];
  }),
];

/**
 * Where a caret at `head` in `doc` goes in `next`, which `lineChanges` gives `raw` and `blocks` for.
 * Text put in right at it goes ahead of it, unless it starts with whitespace after the line's indent
 * and any `>`, or lines are only added after it at the text's end. One that touches text replaced on
 * its own line, or whose selection was `cut`, goes to its line's end. In `blocks` that line is the
 * new one at the same place, or the block's or the text's last.
 */
function caretIn(doc, head, cut, { changes: raw, blocks }, next) {
  const line = doc.lineAt(head);
  const hit = blocks.find(({ from, to }) => from <= head && head <= to);
  if (hit) {
    const place = line.number - 1 - hit.a0;
    const target = hit.b0 === hit.b1 ? Math.min(hit.b0, next.lines - 1) : Math.min(hit.b0 + place, hit.b1 - 1);
    return next.line(target + 1).to;
  }
  const atEnd = head === doc.length ? raw.filter((c) => c.from === head && c.to === head) : [];
  const isAppend = atEnd.length > 0 && atEnd.every((c) => c.insert.startsWith("\n"));
  const spaced =
    /[^\s>]/.test(doc.sliceString(line.from, head)) &&
    raw.every((c) => c.from !== head || c.to !== head || /^\s/.test(c.insert));
  const at = ChangeSet.of(raw, doc.length).mapPos(head, spaced || isAppend ? -1 : 1);
  const replaced = raw.some((c) => c.from >= line.from && c.from < c.to && c.from <= head && c.to >= head);
  return cut || replaced ? next.lineAt(at).to : at;
}

/**
 * Updates `view` to `text` from disk, by the lines that differ (`lineChanges`). The scroll stays in
 * place and undo starts over. A caret or selection on lines no change touches stays with its text,
 * and a selection with any of a change in it becomes a caret on the line it ended on: of whole
 * lines, the last of them. A caret on a changed line of an item the engine finds in `text` too
 * (`moved`, model.rs `Follow`) goes with the item, wherever its line is now, and any other as the
 * lines around it changed; where on the line is as `caretIn` says, never inside a checkbox or a
 * date. A caret at the end of its line, before or after, goes before the fields or block id that
 * end the line, where the words end (`ends`), so the next words typed join neither: when the line
 * changed, when a changed selection became the caret, or when it was before them already. One that
 * `caretIn` leaves ahead of words the sync added (`- [ ] Boots▮`, now `- [ ] Boots for Ana
 * due:2026-12-30`) stays there, and Enter splits the line there. With no words there, it stays last.
 * While the caret stays there, `keepsTail` keeps them on their line through typing, a line break, a
 * paste, Tab and undo, but not through the redo of a line break, a paste or Tab on a task with
 * subtasks, and a caret before them still counts as at the line's end when the note is read once more.
 */
export function reload(view, text, { moved, ends }) {
  const { doc, selection } = view.state;
  const diff = lineChanges(doc.toString(), text);
  const changes = view.state.changes(diff.changes);
  const next = changes.apply(doc);
  const before = view.state.field(tailField);
  let tail = null;
  const ranges = selection.ranges.map((range) => {
    const cut = !range.empty && diff.changes.some((c) => c.from < range.to && c.to > range.from);
    if (!range.empty && !cut) return range.map(changes);
    // A selection of whole lines ends at the start of the next one, which isn't in it.
    const wholeLines = cut && range.head === range.to && doc.lineAt(range.to).from === range.to;
    const head = wholeLines ? range.to - 1 : range.head === before?.from ? before.to : range.head;
    const line = doc.lineAt(head);
    const start = changes.mapPos(line.from, 1);
    const kept = next.lineAt(start).from === start && next.lineAt(start).text === line.text;
    const goes = kept ? undefined : moved.find(({ was }) => was === line.number - 1);
    let at;
    if (goes) {
      const to = next.line(goes.now + 1);
      at = to.from + caretIn(Text.of([line.text]), head - line.from, cut, lineChanges(line.text, to.text), Text.of([to.text]));
    } else at = caretIn(doc, head, cut, diff, next);
    const on = next.lineAt(at);
    const wordsEnd = ends.find((end) => on.from <= end && end < on.to);
    const atEnd = head === line.to || at === on.to;
    const goesBefore = at >= wordsEnd && atEnd && (cut || !kept || before);
    // Or it is still inside a bracket closed for it, before the tail.
    if (goesBefore || (before && at < wordsEnd)) tail = { from: wordsEnd, to: on.to, text: next.sliceString(wordsEnd, on.to) };
    return EditorSelection.cursor(goesBefore ? wordsEnd : at);
  });
  view.dispatch({
    changes,
    selection: EditorSelection.create(ranges, selection.mainIndex),
    effects: [historySlot.reconfigure([]), setTail.of(tail)],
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
    extensions: extensions({ onChange: () => {}, onPasteImages: () => {}, marksOf: async () => [], notesFor: async () => [], tagsFor: async () => [] }),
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

/** Closes the offers on screen, those waiting for a newer answer too; with none, Esc is left to the app. */
const closeOffers = (view) => offersShown(view.state) && closeCompletion(view);

/** With notes or tags offered, the arrows move through them, Enter and Tab take one and Esc closes them. */
const OFFER_KEYS = [
  { key: "Escape", run: closeOffers },
  { key: "ArrowDown", run: moveCompletionSelection(true) },
  { key: "ArrowUp", run: moveCompletionSelection(false) },
  { key: "Enter", run: acceptCompletion },
  { key: "Tab", run: acceptCompletion },
];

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
 * marks (api.js `marks`), `notesFor` the notes some words find, with their links when asked (api.js `notes`), `tagsFor` the
 * tags that start with some text (api.js `tags`), and `onPasteImages` hears the image files pasted. Any other paste is
 * the editor's own, and so is one that has text too: a spreadsheet's cells come with a picture of them.
 */
export const extensions = ({ onChange, onPasteImages, marksOf, notesFor, tagsFor }) => [
  theme,
  marksField,
  keepsTail,
  marksAndOffers(sharing(marksOf), { notesFor, tagsFor }),
  EditorView.lineWrapping,
  EditorView.contentAttributes.of({ "aria-label": "The note's text" }),
  historySlot.of(history()),
  closeBrackets(),
  // Not `'` or a backtick: an apostrophe and a code fence are typed as they are.
  EditorState.languageData.of(() => [{ closeBrackets: { brackets: ["(", "[", "{", '"'] } }]),
  keymap.of([...OFFER_KEYS, ...KEYS]),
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
