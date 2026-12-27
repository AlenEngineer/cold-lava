// A note's text as the editor's <textarea> holds it, every line ending in `\n`, and back to the
// line endings the file has. No DOM.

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
