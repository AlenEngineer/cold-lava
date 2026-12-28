// A note's text as the editor holds it, every line ending in `\n`, and back to the
// line endings the file has; and what Enter and Tab do to its lists. No DOM.

const linesOf = (text) => text.match(/[^\r\n]*(?:\r\n?|\n)|[^\r\n]+$/g) ?? [];

/** `text` as the editor holds it. */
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

const indentOf = (line) => /^[ \t]*/.exec(line)[0];

/** `line` with its first `upToCol` columns of indent made `delta` more, or fewer. What comes after them stays byte for byte. */
function shiftIndent(line, upToCol, delta) {
  const indent = indentOf(line);
  let taken = 0;
  while (taken < indent.length && columns(indent.slice(0, taken)) < upToCol) taken++;
  const cols = columns(indent.slice(0, taken));
  const before = Math.min(cols, upToCol);
  // A tab that goes on past them leaves the rest of its columns as spaces.
  return " ".repeat(Math.max(0, before + delta) + cols - before) + line.slice(taken);
}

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
  return { column, inside: column + mark.length + 1 + (more > 3 ? 0 : more), number: Number(number), punct, rest: line.slice(indent.length + mark.length) };
}

/** Takes from `open` the items a line at `column` is not in: the outermost of them, which it comes right after. */
function leave(open, column) {
  let left;
  while (open.at(-1)?.inside > column) left = open.pop();
  return left;
}

/** Whether `column` isn't so far past what it is in that a line there is code, or more of the words above it. */
const near = (open, column) => column - (open.findLast((item) => item.inside <= column)?.inside ?? 0) < 4;

/** What ends a list with no blank line before it, being no more of its last item's words. */
const BLOCK = /^[ \t]*(?:#{1,6}(?: |$)|>|`{3,}[^`]*$|~~~|<|\$\$|%%[ \t]*$|([-*_])\1{2,}[ \t]*$)/;

/** A line that opens a code block: its fence. */
const FENCE = /^[ \t]*(`{3,}(?=[^`]*$)|~{3,})/;

/** Whether `item`, right after `left` if anything, is an item: a list right under words starts at no number but 1 (docs/mine.md). */
const stands = (at, item, left) => Boolean(left?.stands || !at.words || !item.punct || item.number === 1);

/**
 * Reads the line that comes next into `at`: `open`, the items it could be in or come right after,
 * outermost first; `words`, whether an unindented line would go on with the words above; and
 * `fence`, the code block it is in. Gives the line's `item`; the one it is in, `holder`; the one it
 * comes right after, `left`; whether it `starts` an item or block, being no code nor more words;
 * the `fence` whose code it is; and `text`, the column past which its indent is the code's own.
 */
function read(at, line) {
  if (!line.trim()) {
    at.words = false;
    return {};
  }
  const column = columns(indentOf(line));
  const { fence } = at;
  if (fence && column >= (at.open.at(-1)?.inside ?? 0)) {
    const [mark, after] = [FENCE.exec(line)?.[1] ?? "", line.trim()];
    if (mark === after && mark.startsWith(fence.mark)) at.fence = null;
    return { fence, text: fence.column };
  }
  at.fence = null;
  const item = itemOf(line);
  const words = item ? item.rest : line;
  const close = near(at.open, column);
  const block = close && BLOCK.test(words);
  const goesOn = at.words && !block && !(item && close);
  const left = goesOn ? undefined : leave(at.open, column);
  const holder = at.open.at(-1);
  if (item) item.stands = close && stands(at, item, left);
  const starts = item ? item.stands : close && !goesOn;
  const code = !close && !at.words;
  if (close) {
    if (item) at.open.push(item);
    // Of the blocks, only a quote's words go on in an unindented line.
    at.words = !block || /^[ \t]*>/.test(words);
    const mark = FENCE.exec(words)?.[1];
    if (mark) at.fence = { mark, column: item?.inside ?? column };
  }
  return { item, holder, left, starts, text: code ? (holder?.inside ?? 0) + 4 : column };
}

/** What `read` knows after `text`, which is empty or ends a line. */
function readTo(text) {
  const at = { open: [], words: false, fence: null };
  for (const line of text.split("\n").slice(0, -1)) {
    read(at, line);
    // Code is read as any other lines, so that Tab nests a list written in it too.
    at.fence = null;
  }
  return at;
}

/**
 * What Tab, or Shift+Tab when `back`, does with the selection from `start` to `end`, as `entered`
 * says it: its items go into the item right before the first, or out of the one they are in, with
 * what is in them. A numbered one goes on from the item it then comes after, or is 1, as is one
 * left below that is now the first in them: a list right under an item's words starts at no other
 * number (docs/mine.md). Items with nowhere to go stay, and what is left below moves only when it
 * would turn into code or an item's words. Null unless every line is a list's, so that Tab still
 * leaves the text from any other.
 */
export function tabbed(text, start, end, back) {
  const from = lineStart(text, start);
  // A selection that ends where a line starts holds nothing of that line.
  const last = lineEnd(text, end > start && text[end - 1] === "\n" ? end - 1 : end);
  const selectedCount = text.slice(from, last).split("\n").length;
  const lines = text.slice(from).split("\n");
  if (!lines.slice(0, selectedCount).every((line) => ITEM.test(line))) return null;
  // What is open at each line, as it was and as it becomes. An item in `was` has where it went as its `moved`.
  const was = readTo(text.slice(0, from));
  const now = { ...was, open: [...was.open] };
  const moved = [];
  for (const line of lines) {
    const selected = moved.length < selectedCount;
    const { item, holder, left, starts, fence, text: upTo } = read(was, line);
    let shift = 0;
    if (fence) shift = fence.shift;
    else if (holder?.moved) shift = holder.moved.inside - holder.inside;
    else if (selected && back) shift = (was.open.findLast((open) => open.column < item.column)?.column ?? 0) - item.column;
    else if (selected && left?.stands) shift = (left.moved?.column ?? left.inside) - item.column;
    if (!fence && starts && !near(now.open, (item?.column ?? upTo) + shift)) {
      // Would land too far in to stay what it was: put it in the item it comes after.
      const column = item?.column ?? upTo;
      const under = now.open.find(({ inside }) => inside > column + shift) ?? now.open.at(-1);
      shift = (under?.inside ?? 0) - column;
    }
    if (!moved.length && !shift) return { from, to: from, insert: "", start, end };
    let written = shift ? shiftIndent(line, selected && item ? item.column : upTo, shift) : line;
    if (item?.punct && (selected || starts)) {
      const at = itemOf(written);
      const open = [...now.open];
      const after = leave(open, at.column);
      let { number } = item;
      if (selected && !holder?.moved) number = after?.stands && after.punct === item.punct ? after.number + 1 : 1;
      else if (starts && !stands({ ...now, open }, at, after)) number = 1;
      if (number !== item.number) written = written.replace(/\d+/, number);
    }
    read(now, written);
    if (item) item.moved = itemOf(written);
    if (was.fence) was.fence.shift ??= item ? item.moved.inside - item.inside : shift;
    moved.push(written);
    // With the same open in both and no moved item or carried fence still open, nothing further down is affected.
    const same =
      !was.fence?.shift &&
      was.open.length === now.open.length &&
      was.open.every((open, i) => open.inside === now.open[i].inside && (!open.moved || open.moved.inside === open.inside));
    if (moved.length >= selectedCount && same) break;
  }
  /** Where a place in the text goes: with its line's words, or to its line's start from an indent taken out. */
  const placed = (place) => {
    let [at, goes] = [from, place];
    for (let i = 0; i < selectedCount; i++) {
      if (at <= place) goes += Math.max(moved[i].length - lines[i].length, at - place);
      at += lines[i].length + 1;
    }
    return goes;
  };
  const insert = moved.join("\n");
  const replaced = lines.slice(0, moved.length).join("\n");
  return { from, to: from + replaced.length, insert, start: placed(start), end: placed(end) };
}

/** The one change that makes `was`, which starts `at`, into `now`: how both start and end is no part of it. */
export function changed(was, now, at = 0) {
  const most = Math.min(was.length, now.length);
  let head = 0;
  while (head < most && was[head] === now[head]) head++;
  let tail = 0;
  while (tail < most - head && was.at(-1 - tail) === now.at(-1 - tail)) tail++;
  return { from: at + head, to: at + was.length - tail, insert: now.slice(head, now.length - tail) };
}

/**
 * Myers O((N+M)D) diff returning differing `[i0, i1, j0, j1]` hunks between `a` and `b` (lines or
 * tokens). Edit distance `d` counts insertions plus deletions (an edited item is two), capped at
 * 2,000 (~16 MB worst-case trace); above that, one hunk covers the remaining slice.
 */
function myersHunks(a, b) {
  const [m, n] = [a.length, b.length];
  if (!m && !n) return [];
  if (!m || !n) return [[0, m, 0, n]];
  const limit = Math.min(m + n, 2000);
  const off = limit;
  const v = new Int32Array(2 * limit + 1);
  const trace = [];
  let found = -1;
  for (let d = 0; d <= limit; d++) {
    trace.push(v.slice(off - d, off + d + 1));
    for (let k = -d; k <= d; k += 2) {
      let x = k === -d || (k !== d && v[off + k - 1] < v[off + k + 1]) ? v[off + k + 1] : v[off + k - 1] + 1;
      let y = x - k;
      while (x < m && y < n && a[x] === b[y]) {
        x++;
        y++;
      }
      v[off + k] = x;
      if (x >= m && y >= n) {
        found = d;
        break;
      }
    }
    if (found >= 0) break;
  }
  if (found < 0) return [[0, m, 0, n]];
  const eq = [];
  let [x, y] = [m, n];
  for (let d = found; d > 0; d--) {
    const prev = trace[d];
    const k = x - y;
    const prevK = k === -d || (k !== d && prev[d + k - 1] < prev[d + k + 1]) ? k + 1 : k - 1;
    const prevX = prev[d + prevK];
    const prevY = prevX - prevK;
    while (x > prevX && y > prevY) eq.push([--x, --y]);
    x = prevX;
    y = prevY;
  }
  while (x > 0 && y > 0) eq.push([--x, --y]);
  eq.reverse();
  const hunks = [];
  let [i, j] = [0, 0];
  for (const [ex, ey] of eq) {
    if (i < ex || j < ey) hunks.push([i, ex, j, ey]);
    i = ex + 1;
    j = ey + 1;
  }
  if (i < m || j < n) hunks.push([i, m, j, n]);
  return hunks;
}

const TOKENS = /\n|[^\S\n]+|\p{L}+|\p{N}+|[^\s\p{L}\p{N}]/gu;
const WORDS = /[\p{L}\p{N}]+(?::[\p{L}\p{N}_-]+)*/gu;
const HAS_WORD = /[\p{L}\p{N}]/u;

/** Refines a changed slice `[from, to]` of `was` against `insert` by word, space and punctuation tokens. */
function tokenChanges(was, from, to, insert) {
  const oldTokens = was.slice(from, to).match(TOKENS) ?? [];
  const newTokens = insert.match(TOKENS) ?? [];
  const starts = new Int32Array(oldTokens.length + 1);
  for (let i = 0, pos = from; i < oldTokens.length; i++) {
    starts[i] = pos;
    pos += oldTokens[i].length;
  }
  starts[oldTokens.length] = to;
  return myersHunks(oldTokens, newTokens).map(([i0, i1, j0, j1]) =>
    changed(was.slice(starts[i0], starts[i1]), newTokens.slice(j0, j1).join(""), starts[i0]),
  );
}

/** Word-bag summary of a line, used to match a selection line against new lines in its changed region. */
function lineBag(text) {
  const counts = new Map();
  let total = 0;
  let letters = "";
  for (const w of text.match(WORDS) ?? []) {
    counts.set(w, (counts.get(w) ?? 0) + 1);
    total += w.length;
    letters += w;
  }
  return { counts, total, letters };
}

/** Shared word characters between two `lineBag`s. */
function wordOverlap(aBag, bBag) {
  let shared = 0;
  for (const [w, n] of aBag.counts) {
    const m = bBag.counts.get(w);
    if (m) shared += Math.min(n, m) * w.length;
  }
  return shared;
}

/** True when another old line in `aBags` shares strictly more word characters with `bBag` than `minShared`. */
function claimedByOther(aBags, bBag, skipPi, minShared) {
  for (let k = 0; k < aBags.length; k++) {
    if (k !== skipPi && wordOverlap(aBags[k], bBag) > minShared) return true;
  }
  return false;
}

/**
 * Picks the line in `bBags[lo..hi)` that best matches `aBags[pi]`: most shared word characters,
 * skipping lines claimed strictly better by another old line, breaking ties by closest relative
 * index then Dice. Falls back to >=50% shared word characters (Dice first) when no whole word matches.
 */
function bestMatch(pi, lo, hi, aBags, bBags) {
  const aBag = aBags[pi];
  let best = -1;
  let bestShared = 0;
  let bestDist = Infinity;
  let bestTie = -1;
  for (let j = lo; j < hi; j++) {
    const bBag = bBags[j];
    const shared = wordOverlap(aBag, bBag);
    if (!shared) continue;
    const dist = Math.abs(j - pi);
    const tie = (2 * shared) / (aBag.total + bBag.total);
    const better =
      shared > bestShared || (shared === bestShared && (dist < bestDist || (dist === bestDist && tie > bestTie)));
    if (!better || claimedByOther(aBags, bBag, pi, shared)) continue;
    best = j;
    bestShared = shared;
    bestDist = dist;
    bestTie = tie;
  }
  if (best >= 0) return { j: best, shared: bestShared };
  if (!aBag.total) return { j: -1, shared: 0 };
  const chars = new Map();
  let aChars = 0;
  for (const ch of aBag.letters) {
    chars.set(ch, (chars.get(ch) ?? 0) + 1);
    aChars++;
  }
  for (let j = lo; j < hi; j++) {
    const bBag = bBags[j];
    if (!bBag.total || claimedByOther(aBags, bBag, pi, 0)) continue;
    const left = new Map(chars);
    let shared = 0;
    let bChars = 0;
    for (const ch of bBag.letters) {
      bChars++;
      const n = left.get(ch) ?? 0;
      if (n > 0) {
        shared++;
        left.set(ch, n - 1);
      }
    }
    if (shared * 2 < aChars) continue;
    const tie = (2 * shared) / (aChars + bChars);
    const dist = Math.abs(j - pi);
    const better =
      tie > bestTie || (tie === bestTie && (shared > bestShared || (shared === bestShared && dist < bestDist)));
    if (!better) continue;
    best = j;
    bestShared = shared;
    bestDist = dist;
    bestTie = tie;
  }
  return { j: best, shared: bestShared };
}

/**
 * Pairs `relAnchors` (sorted old-line indices in `aSlice`) monotonically with lines in `bSlice`,
 * locking the anchor with the highest preserved word share first so a removed first selection line
 * cannot push the selection end onto an unselected task.
 */
function anchorPairs(aSlice, bSlice, relAnchors) {
  if (!relAnchors.length) return [];
  const aBags = aSlice.map(lineBag);
  const bBags = bSlice.map(lineBag);
  const pairs = [];
  const solve = (aLo, aHi, bLo, bHi) => {
    if (aLo >= aHi || bLo >= bHi) return;
    let pick = -1;
    let pickJ = -1;
    let pickShare = -1;
    let pickShared = -1;
    for (let idx = aLo; idx < aHi; idx++) {
      const pi = relAnchors[idx];
      const { j, shared } = bestMatch(pi, bLo, bHi, aBags, bBags);
      if (j < 0) continue;
      const share = shared / (aBags[pi].total || 1);
      if (share > pickShare || (share === pickShare && shared > pickShared)) {
        pick = idx;
        pickJ = j;
        pickShare = share;
        pickShared = shared;
      }
    }
    if (pick < 0) return;
    solve(aLo, pick, bLo, pickJ);
    pairs.push([relAnchors[pick], pickJ]);
    solve(pick + 1, aHi, pickJ + 1, bHi);
  };
  solve(0, relAnchors.length, 0, bBags.length);
  return pairs;
}

/**
 * Diffs `was` to `now` (both `\n`-only) by matching unchanged lines with Myers (merging hunks
 * separated only by wordless lines), anchoring each 0-indexed `anchorLines` entry directly to its
 * best-matching unclaimed new line, and refining paired lines and non-empty unpaired blocks by tokens.
 */
export function lineChanges(was, now, anchorLines = []) {
  if (was === now) return [];
  const a = was.split("\n");
  const b = now.split("\n");
  const starts = new Int32Array(a.length);
  for (let i = 0, pos = 0; i < a.length; i++) {
    starts[i] = pos;
    pos += a[i].length + 1;
  }
  const anchors = [...new Set(anchorLines.filter((line) => line >= 0 && line < a.length))].sort((x, y) => x - y);
  let head = 0;
  while (head < a.length && head < b.length && a[head] === b[head]) head++;
  let tail = 0;
  while (tail < a.length - head && tail < b.length - head && a.at(-1 - tail) === b.at(-1 - tail)) tail++;
  const rawHunks = myersHunks(a.slice(head, a.length - tail), b.slice(head, b.length - tail));
  const hunks = [];
  for (const h of rawHunks) {
    const prev = hunks.at(-1);
    if (prev && a.slice(head + prev[1], head + h[0]).every((line) => !HAS_WORD.test(line))) {
      prev[1] = h[1];
      prev[3] = h[3];
    } else {
      hunks.push([...h]);
    }
  }
  const out = [];
  for (const [i0, i1, j0, j1] of hunks) {
    const [a0, a1, b0, b1] = [head + i0, head + i1, head + j0, head + j1];
    if (a0 === a1) {
      const extra = b.slice(b0, b1).join("\n");
      if (a0 < a.length) out.push({ from: starts[a0], to: starts[a0], insert: `${extra}\n` });
      else out.push({ from: was.length, to: was.length, insert: `\n${extra}` });
    } else if (b0 === b1) {
      if (a1 < a.length) out.push({ from: starts[a0], to: starts[a1], insert: "" });
      else out.push({ from: starts[a0] - 1, to: was.length, insert: "" });
    } else {
      const emitUnpaired = (from, to, insert) => {
        if (from < to && insert) out.push(...tokenChanges(was, from, to, insert));
        else if (from < to || insert) out.push({ from, to, insert });
      };
      const regionFrom = starts[a0];
      const regionTo = a1 < a.length ? starts[a1] - 1 : was.length;
      const aSlice = a.slice(a0, a1);
      const bSlice = b.slice(b0, b1);
      const relAnchors = anchors.filter((line) => line >= a0 && line < a1).map((line) => line - a0);
      const pairs = anchorPairs(aSlice, bSlice, relAnchors);
      if (!pairs.length) {
        emitUnpaired(regionFrom, regionTo, bSlice.join("\n"));
        continue;
      }
      const [firstP, firstQ] = pairs[0];
      if (firstP > 0 || firstQ > 0) {
        emitUnpaired(regionFrom, starts[a0 + firstP], firstQ > 0 ? `${bSlice.slice(0, firstQ).join("\n")}\n` : "");
      }
      for (let k = 0; k < pairs.length; k++) {
        const [pi, pj] = pairs[k];
        const lineStart = starts[a0 + pi];
        out.push(...tokenChanges(was, lineStart, lineStart + aSlice[pi].length, bSlice[pj]));
        if (k + 1 < pairs.length) {
          const [npi, npj] = pairs[k + 1];
          emitUnpaired(starts[a0 + pi + 1], starts[a0 + npi], npj > pj + 1 ? `${bSlice.slice(pj + 1, npj).join("\n")}\n` : "");
        }
      }
      const [lastP, lastQ] = pairs.at(-1);
      emitUnpaired(
        starts[a0 + lastP] + aSlice[lastP].length,
        regionTo,
        lastQ + 1 < bSlice.length ? `\n${bSlice.slice(lastQ + 1).join("\n")}` : "",
      );
    }
  }
  return out;
}
