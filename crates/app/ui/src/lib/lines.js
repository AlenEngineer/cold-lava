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

/**
 * What Tab, or Shift+Tab when `back`, does with the selection from `start` to `end`, as `entered`
 * says it: each line goes two spaces in, or up to two spaces or a tab out. Null unless every line
 * is a list's, so that Tab still leaves the text from any other.
 */
export function tabbed(text, start, end, back) {
  const from = lineStart(text, start);
  // A selection that ends where a line starts holds nothing of that line.
  const to = lineEnd(text, end > start && text[end - 1] === "\n" ? end - 1 : end);
  const lines = text.slice(from, to).split("\n");
  if (!lines.every((line) => ITEM.test(line))) return null;
  const moved = lines.map((line) => (back ? line.replace(/^(?: {1,2}|\t)/, "") : `  ${line}`));
  const after = (place) => {
    let [at, to] = [from, place];
    lines.forEach((line, i) => {
      // A place in the indent taken out goes to its line's start.
      if (at <= place) to += Math.max(moved[i].length - line.length, at - place);
      at += line.length + 1;
    });
    return to;
  };
  const insert = moved.join("\n");
  // The last line's words stay out of the edit: undoing it selects what it replaced.
  const kept = Math.min(lines.at(-1).length, moved.at(-1).length);
  return { from, to: to - kept, insert: insert.slice(0, insert.length - kept), start: after(start), end: after(end) };
}
