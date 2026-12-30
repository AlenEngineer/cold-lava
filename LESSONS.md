# Lessons from cold-lava

What 108k lines and ~480 PRs taught, kept so the rebuild doesn't relearn them. The old code is
on `main` (`git show main:crates/engine/src/<file>`); read it for the rule, port only the rule.

## Files other programs share

- Other programs (Obsidian, Vim, git, sync) write the same files at the same time. Never
  replace bytes you didn't read. A write is "replace if still X": compare, then swap.
- A compare followed by a rename still loses a write that lands in between. The old engine
  swapped atomically (`renameat2(RENAME_EXCHANGE)` on Linux, `renameatx_np(RENAME_SWAP)` on
  macOS), compared what came out, and swapped back if it wasn't what it read
  (`main:crates/engine/src/write/replace.rs`, `write/os_rename.rs`). Staged files are
  `.Name.lode-PID-N.tmp` beside the target, so the rename stays on one file system.
- Never `std::fs::write` a workspace file. Never follow a symlink when writing: a link at
  the path is refused. The scan skips symlinks too, so nothing read came through one.
- Read back after every write: parse the file again and check the item holds what was
  meant and every other item's id is unchanged.
- Edit lines, never re-serialize a file. Keep every byte you don't mean to change: other
  fields, trailing spaces, line endings (`\r\n` stays `\r\n`).

## Ids

- An item's id is FNV-1a of `path \0 kind \0 key`. Key: its `^block-id` when it has one; for
  a heading, the path of headings above it plus its own text; otherwise its text (without
  status, field words, readable or not, and block id) under its parent's key. The nth repeat
  of a key gets `.n` (n from 1) appended.
- Twins (items with the same key) can swap addresses when one above is removed: an edit held
  by id can land on the wrong twin. The rev (hash of the item's lines) catches it only when
  the lines differ. Refuse an edit whose rev doesn't match.
- Ticking a task changes its text (`done:` and the date): the key must not include fields, or
  the id moves on every tick.
- An edit to a line keeps its `^block-id`. Moving the line carries it; deleting the line deletes it.

## Markdown, the way Obsidian reads it

What the importer translates from a vault (see Direction in CLAUDE.md). The engine reads a mine
as docs/mine.md says: where this list differs, that file is right.

- Code blocks, inline code, math, HTML comments and `%%comments%%` hold no links, tags or
  tasks.
- A tag is `#` then letters, digits, `_`, `-`, `/`; not all digits (`#42` is not a tag);
  not after a word character (`a#b`). Unicode letters count.
- Wikilinks: `[[target#sub|display]]`, `![[...]]` embeds. `|` inside a table cell is
  written `\|`. Markdown links are percent-encoded and may be relative (`./`, `../`).
- Link resolution, for wikilinks and Markdown links alike: a path from the linking note's
  folder, then from the root (with or without `.md`), wins; otherwise the shallowest file
  whose path ends with the target, so a name or a partial path (`[[Sub/Note]]`), then
  alphabetical. `./` and `../` resolve only from the linking note's folder, `/` only from the
  root. Case-insensitive. That a wikilink, like a Markdown link, tries the note's folder before
  the root is inferred, not checked against Obsidian.
- A checkbox list item is a task only when the Tasks plugin's global filter (if set) is in
  its text. Statuses and what toggling does come from the Tasks plugin's `data.json`. The
  engine reads neither: every checkbox item is a task, with one of the mine's four statuses.
- Tasks emoji: 📅 due, ⏳ scheduled, 🛫 start, ➕ created, ✅ done, ❌ cancelled, 🔁 recurrence,
  ⏫🔼🔽🔺⏬ priority; 🆔 and ⛔ tie a task to those it waits for. Dataview fields:
  `[key:: value]`, `(key:: value)`. The engine reads none of them: docs/mine.md says what each
  becomes in a mine.
- Recurring tasks: toggling one in Obsidian writes a new line for the next occurrence, and lode
  does the same. A rule lode can't follow is refused rather than half done.

## Text from outside

- File contents and names are shown to a person: strip control characters (keep tab) and
  U+2028/2029 before printing to a terminal: `model::shown`, or `model::shown_json` for JSON,
  which escapes them instead.
- Search folds both sides (lowercase, accents, ʻokina): `fold::search_key`.

## The note editor

Decided by the owner on 2026-12-28 with "yes to all", answering the retro of the editor PRs
(#763, #768, #770; T3 thread d155167c).

- The editor is CodeMirror 6, and it closes brackets as you type.
- The engine says what to highlight and the editor draws it. `lode marks`, `lode notes --links`
  and `lode tags` stay in the CLI's JSON.
- After a sync changes the open note, the engine says where the lines of the caret's item's words
  went (#764) and where those words end before the fields or block id that end a line (#766):
  `follow` in `lode read-note --was`. It matches items by their words: twins, what is nested in one,
  items rewrapped onto more or fewer lines, the lines below an item's words, and a line the sync
  left unchanged, even when `follow` places its task elsewhere, go by the editor's line diff. When a
  task is reworded and a new one gets the exact words it had, the caret goes to the new one (#803).
  The owner accepted that on 2026-12-29 with "sure your recommendation".
- Approved, not built: highlighting bold, italic and YAML frontmatter (#787), and a short check in
  WebKitGTK, the engine the Linux app runs in, required when `note-editor.js` changes: type,
  paste, cut, compose, accept a completion, and time the first edit (#788).

## Rules from root causes

One line per fixed root cause, written by its fix (CONTRIBUTING.md, "A root's fix"), with its
`type:root` issue; **(check)** marks a line a CI check enforces.

- A rule or constant has one owner, and every other site imports it or asks it; a copy a PR
  adds is handled as CONTRIBUTING.md's "How a change gets merged" step 4 says. No check: rustc
  and clippy can't see a copy that means the same, so the design review looks for it (#551).
- A fact the engine decides and a client shows travels in the contract, and the client draws it
  and holds no copy: a new one a PR adds goes into the engine's result first, and the harness's
  `server.py` gets every app command's answer from `lode`. **(check)** `scripts/check-harness.sh`
  fails on an app command `server.py` has no route for, and on a route that answers without
  `lode` unless the script lists it as a fake, with why. The script can't see a copy in
  JavaScript, or one inside a route that also asks `lode`, so the design review looks for those.
  Intermediate: the copies already in the app and the fakes left in `server.py` go one by one
  (#556).
- Text a person reads leaves through one writer that sanitizes it, `say_err` and `say_json` in the
  CLI, and is worded once: an error with `Display`, never `{:?}`, lode's own sentence before a
  library's words, one helper for a message two places say (the app's `told`). **(check)**
  `scripts/check-cli-output.sh` fails on a second place in the CLI that writes to stderr, prints
  with `println!`, calls `to_writer*`, or serializes JSON outside `say_json`. It can't see how
  a message is worded or check `--text-output`, so the design review looks for those (#554).
- Process rules (review sorting, merge steps, and the findings pipeline) live once in
  `CONTRIBUTING.md`, and CI steps live once in `.github/workflows/ci.yml`; `AGENTS.md`,
  `TODO.md`, issue templates, and skills point there instead of restating them. **(check)**
  `scripts/check-labels.sh` fails when a hyphenated findings pipeline status label from
  `scripts/labels.sh` is named, or a plain-word one is queried with `--label` or `label:`,
  outside `CONTRIBUTING.md`, `scripts/labels.sh`, `scripts/check-labels.sh`,
  `scripts/file-finding.sh`, `.github/`, and `.claude/skills/`. It can't see prose
  restatements of review, merge, or pipeline rules, or global skills and agents in `~/.claude`,
  so the design review looks for those (#553).
- A review, merge or findings rule in `CONTRIBUTING.md` covers every way its step can end, not
  only the usual one: a PR that adds an outcome, a status or a wait says who settles it, where
  that is recorded, and what the next round or pass does with it. No check: a script can't see
  a missing case, so the design review looks for it (#552).
- Matches on the engine's enums name every variant, a name means one thing in its scope (except
  rebinding a transformed local), a module no client calls is private, and a result becomes a
  bool or `None` only with the reason in a `//` beside it. **(check)**
  `scripts/check-code-rules.sh` fails on `.is_ok()`, `matches!(…, Ok(…))` or `unwrap_or(false)`
  without one, and `#![deny(clippy::wildcard_enum_match_arm)]` fails on a wildcard in
  `history.rs`. They can't see `.ok()`, `is_ok_and`, `if let Ok`, `is_err`, a shadowed name, a
  `pub mod` with no client caller, or a wildcard in another module, so the design review looks
  for those. Intermediate: existing wildcards in `cli/main.rs` and `import.rs`, `is_ok_and`
  sites in `write.rs`/`workspace.rs`/`history.rs`, `born` shadowing at `history.rs:167`, and
  #697 remain (#648).
- A view says what a person must see in it, one line each in its harness scenario's `mustSee`
  list, which fails on horizontal/vertical clipping, clipping by a hidden-overflow ancestor, or
  child box spill at 640, 900 or 1280 wide; marks and echoes give way to those, and a change to
  the mine that takes tasks out of a view is said in that view. A PR that adds a view, a mark or
  an echo adds its line. No check: CI doesn't run the harness and `mustSee` can't see sibling
  overlap or occlusion, so the design review and visual screenshot inspection cover those.
  Intermediate: Notes, Query, History, Map and Settings have no list yet, and Day and Query
  don't say which folders are left out (#558).
- A test's setup comes from its crate's shared helpers: `write::tests` in the engine (`folder`,
  `put`, `mine`, `workspace`, `MINE`, `rel`; `history::tests::line` for a log line), `command`,
  `folder`, `put` and `mine(name, files)` atop `cli.rs`, and the functions above `SCENARIOS` in
  the harness. Setup a second test needs moves there, cases that differ only in data are rows
  that each start fresh, and a PR that touches an area deletes the tests another one covers. No
  check: a script can't see two setups that mean the same, so the test review looks for them
  (#564).
- A Notes list row says its kind and its place (`kind`, `place: { path, line }`) where it is
  built, and what outlives the row (the pick, the history) keeps both. A key only tells rows
  apart: nobody reads a path out of it or guesses a kind from which fields are there, and one
  function (`kept`) says where a pick goes when its row is gone. No check: JavaScript has no
  types here to hold it, so the design review looks for it (#555).
- A change to the UI takes the CSS it leaves unused with it, and an element with an ARIA role holds
  what that role asks for: a grid rows of cells, a listbox options, a menu items. A
  `svelte-ignore` that can't go says why in its own comment. **(check)** `scripts/check-css.sh`
  fails on a class or id in `style.css` or a `:global(...)` whose name appears nowhere in the UI's
  markup or strings, and the harness's `rolesFit` fails on roles that don't fit in what it
  screenshots. CI doesn't run the harness, and neither sees a name reused in scoped styles or
  strings, a selector whose names never meet, a missing reason, or dropped copy, so the design
  review looks for those. Intermediate: the New task tip (#611) and extending `CLAUDE.md`'s lint
  rule to `svelte-ignore` wait for the owner's call (#623).
- `docs/mine.md` states the exact syntax of every construct a mine has, and the engine follows
  it where `pulldown-cmark` or Obsidian reads otherwise: a construct a PR adds or changes gets
  its syntax there and a row in the test that covers it. No check: a script can't see an unstated
  default, so the design review looks for it (#565).
- What an item accepts, and the way past a refusal, are data in the contract: `Item::tick` comes
  from the function `Change::Toggle` goes by, a way past that is an edit is a `Change` in `fixes`
  (on `FieldProblem` and `EditError::Refused`), and a refusal a client acts on has a kind
  (`Unopened`), so no client matches its words. A refusal never names an op that refuses the same
  thing. No check: a script can't tell a remedy in prose from a reason, so the design review looks
  for it. Intermediate: `typed` (`edit.rs`) still says its way past, writing the word inside inline
  code, only in prose: no `Change` in `fixes` does it (#557).
- A range from one text reaches another only through a function that can say no. **(check)** A
  seeded test in `parse.rs` reads notes of math, wide characters and Unicode spaces, and fails on
  a panic. It can't see a range that fits but means another place, so the design review looks for
  that. Intermediate: two can't say no. `Masked::events` (`blocks.rs`) passes the mask's ranges on
  as the note's, safe while the space after every masked block is blanked with it, which the
  seeded test guards; `Words::in_written` (`parse.rs`) maps the other way, from the note to
  `written` (#783).
- A read never writes what a person chose. No CI check: the harness's `notesEditor` and `search`
  scenarios hold a read open while another note is picked or words are typed, and the behaviour
  review runs them (#782).

## How the old project went wrong

- Seven refactor tracks gated every feature; every review spawned a "what X left" issue. The
  product never got used. Here: ship what you'd use this week, fix design in the PR or drop it.
- An extension host with permissions, owners, views and a closed alphabet made the simplest
  extension hard to write. Here: a client is any program that calls the CLI or the library.
- Tests are tools, not monuments. Keep the ones that pin behaviour a user would notice;
  delete the rest when they get in the way.
