// A note's text as the editor's <textarea> holds it, every line ending in `\n`, and back to the
// line endings the file has; and what Enter and Tab do to its lists. No DOM.

const linesOf = (text) => text.match(/[^\r\n]*(?:\r\n?|\n)|[^\r\n]+$/g) ?? [];

/** `text` as a <textarea> holds it. */
export const shown = (text) => text.replace(/\r\n?/g, "\n");

/**
 * `draft`, edited from `was` (the file's text), as the file keeps it. The lines above and below
 * what was changed stay as they are in `was`, whichever ending each has; the ones between end in
 * `\r\n` when `crlf`, else `\n`.
 */
export function asFile(draft, was, crlf) {
  const [old, now] = [linesOf(was), linesOf(draft)];
  const most = Math.min(old.length, now.length);
  let head = 0;
  while (head < most && shown(old[head]) === now[head]) head++;
  let tail = 0;
  while (tail < most - head && shown(old.at(-1 - tail)) === now.at(-1 - tail)) tail++;
  const ended = (text) => (crlf ? text.replaceAll("\n", "\r\n") : text);
  const text = [...old.slice(0, head), ended(now.slice(head, now.length - tail).join("")), ...old.slice(old.length - tail)].join("");
  // A line kept with a lone `\r` for its ending makes one ending with a `\n` put right after it.
  return shown(text) === draft ? text : ended(draft);
}

/** A list line: its indent, its bullet or its number and what follows that, its checkbox, and its text. */
const ITEM = /^([ \t]*)(?:([-*+])|(\d+)([.)])) (\[.\](?: |$))?(.*)$/su;

const lineStart = (text, at) => (at ? text.lastIndexOf("\n", at - 1) + 1 : 0);
const lineEnd = (text, at) => (text.indexOf("\n", at) + 1 || text.length + 1) - 1;

/**
 * What Enter does with the caret `at` in a list line: `{ from, to, insert, start, end }`, the text
 * to put between `from` and `to` and the selection after it. The next line is an item too, not
 * ticked and numbered one on; an item with no text ends the list instead, its line left empty.
 * Null anywhere else, where Enter only breaks the line.
 */
export function entered(text, at) {
  const [from, to] = [lineStart(text, at), lineEnd(text, at)];
  const item = ITEM.exec(text.slice(from, to));
  if (!item) return null;
  const [line, indent, bullet, number, punct, box, words] = item;
  if (at < from + line.length - words.length) return null;
  if (!words.trim()) return { from, to, insert: "", start: from, end: from };
  const insert = `\n${indent}${bullet ?? `${Number(number) + 1}${punct}`} ${box ? "[ ] " : ""}`;
  return { from: at, to: at, insert, start: at + insert.length, end: at + insert.length };
}

/** How many columns the spaces and tabs of `indent` take. */
const columns = (indent) => [...indent].reduce((at, char) => at + (char === "\t" ? 4 - (at % 4) : 1), 0);

/**
 * A list line's item: the column it starts at, and `inside`, the one its words start at. A line
 * indented to `inside` is in the item (docs/mine.md). Null for any other line.
 */
function itemOf(line) {
  const item = ITEM.exec(line);
  if (!item) return null;
  const [, indent, bullet, number, punct, box, words] = item;
  const mark = bullet ?? number + punct;
  // Up to four spaces after the mark come before the words; with more, all but one are the words'.
  const more = box || !words.trim() ? 0 : words.search(/[^ ]/);
  const column = columns(indent);
  return { column, inside: column + mark.length + 1 + (more > 3 ? 0 : more), mark, number: Number(number), punct, rest: line.slice(indent.length + mark.length) };
}

/** Takes from `open` the items a line at `column` is not in: the outermost of them, which it comes right after. */
function leave(open, column) {
  let left;
  while (open.at(-1)?.inside > column) left = open.pop();
  return left;
}

/** Puts `item` in `open`, unless it is indented so far past what it is in that it is code or more of its words. */
const enter = (open, item) => item.column - (open.at(-1)?.inside ?? 0) < 4 && open.push(item);

/** What ends a list with no blank line before it, being no more of its last item's words. */
const BLOCK = /^[ \t]*(?:#{1,6}(?: |$)|>|```|~~~|<|\$\$|%%[ \t]*$|([-*_])\1{2,}[ \t]*$)/;

/** The items a line after `text` could be in or come right after, outermost first. */
function itemsAt(text) {
  const open = [];
  let blank = false;
  for (const line of text.split("\n")) {
    const item = itemOf(line);
    if (item) {
      leave(open, item.column);
      enter(open, item);
    } else if (line.trim() && (blank || BLOCK.test(line))) leave(open, columns(/^[ \t]*/.exec(line)[0]));
    blank = !line.trim();
  }
  return open;
}

/**
 * What Tab, or Shift+Tab when `back`, does with the selection from `start` to `end`, as `entered`
 * says it: its items go into the item right before the first, or out of the one they are in, with
 * what is in them. A numbered one goes on from the item it then comes after, or is 1, as is one
 * left below that is now the first in them: a list right under an item's words starts at no other
 * number (docs/mine.md). Items with nowhere to go stay. Null unless every line is a list's, so that
 * Tab still leaves the text from any other.
 */
export function tabbed(text, start, end, back) {
  const from = lineStart(text, start);
  // A selection that ends where a line starts holds nothing of that line.
  const last = lineEnd(text, end > start && text[end - 1] === "\n" ? end - 1 : end);
  const lines = text.slice(from, last).split("\n");
  if (!lines.every((line) => ITEM.test(line))) return null;
  // The items open at each line, as they were and as they become.
  const was = itemsAt(text.slice(0, from));
  const now = [...was];
  const moved = [];
  for (const line of lines) {
    const item = itemOf(line);
    const before = leave(was, item.column);
    const parent = was.at(-1);
    let column = item.column;
    if (parent?.moved) column += parent.moved.inside - parent.inside;
    else if (back) column = parent?.column ?? 0;
    else if (before) column = before.moved?.column ?? before.inside;
    if (!moved.length && column === item.column) return { from, to: from, insert: "", start, end };
    const after = leave(now, column);
    let { mark } = item;
    if (item.punct && !parent?.moved) mark = `${after?.punct === item.punct ? after.number + 1 : 1}${item.punct}`;
    const written = " ".repeat(column) + mark + item.rest;
    item.moved = itemOf(written);
    enter(was, item);
    enter(now, item.moved);
    moved.push(written);
  }
  const below = last < text.length ? text.slice(last + 1).split("\n") : [];
  const anchor = was.at(-1);
  const shift = anchor.moved.inside - anchor.inside;
  // Unselected lines inside the last selected item move with it by the same column shift.
  let endChild = 0;
  let blank = false;
  for (let i = 0; i < below.length; i++) {
    const line = below[i];
    if (!line.trim()) {
      blank = true;
      continue;
    }
    const col = columns(/^[ \t]*/.exec(line)[0]);
    const inside = itemOf(line) ? col >= anchor.inside : (!blank && !BLOCK.test(line)) || col >= anchor.inside;
    if (!inside) break;
    blank = false;
    endChild = i + 1;
  }
  for (let i = 0; i < endChild; i++) {
    const line = below[i];
    lines.push(line);
    if (!line.trim()) {
      moved.push(line);
      continue;
    }
    const indent = /^[ \t]*/.exec(line)[0];
    const col = Math.max(0, columns(indent) + shift);
    moved.push(" ".repeat(col) + line.slice(indent.length));
  }
  const rest = below.slice(endChild);
  const next = rest.findIndex((line) => !line.trim() || ITEM.test(line) || BLOCK.test(line));
  const first = next < 0 ? null : itemOf(rest[next]);
  const holder = now.at(-1);
  if (first?.punct && first.number !== 1 && !leave(now, first.column) && holder === anchor.moved) {
    lines.push(...rest.slice(0, next + 1));
    moved.push(...rest.slice(0, next), rest[next].replace(/\d+/, "1"));
  }
  /** Where a place in the text goes: with its line's words, or to its line's start from an indent taken out. */
  const placed = (place) => {
    let [at, goes] = [from, place];
    lines.forEach((line, i) => {
      if (at <= place) goes += Math.max(moved[i].length - line.length, at - place);
      at += line.length + 1;
    });
    return goes;
  };
  const insert = moved.join("\n");
  // What stays the same at the end is no part of the edit: undoing it selects what it replaced.
  const replaced = lines.join("\n");
  let kept = 0;
  while (kept < Math.min(replaced.length, insert.length) && replaced.at(-1 - kept) === insert.at(-1 - kept)) kept++;
  return { from, to: from + replaced.length - kept, insert: insert.slice(0, insert.length - kept), start: placed(start), end: placed(end) };
}
