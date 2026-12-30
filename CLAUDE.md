# lode — notes for Claude

Notes as data. People write Markdown in an editor; lode reads the workspace into notes and
items (tasks, headings, list items) with stable ids, answers queries, and makes small safe edits
(tick a task, set a field). Every client goes through the engine. lode is becoming its own notes
app whose home is a mine (see Direction).

## Direction

Set by the operator on 2026-12-10: lode "should be it's own app which can import vaults", the
import is "one way", and a lode folder is a mine ("mine as in the place miners go to gather rare
earths"; "let people decide the name by themselves").

- lode becomes its own notes app. An Obsidian vault comes in through an importer; lode
  never writes back to a vault.
- In the app a lode folder is a mine, as Obsidian says vault, and the person names the folder.
  In the code `workspace` stays the word (coordinator's call), and its rules (writes only
  through `write.rs`) cover a mine.
- The engine moved to the mine in step 2 of the plan in TODO.md. It opens only a mine, found the
  way `docs/mine.md` says, reads a task's statuses and fields, links and `%%` as that file says,
  and takes its settings only from `.lode.toml`. New work doesn't go deeper into Obsidian's
  features (coordinator's call).
  `docs/mine.md` is the mine's format (step 1 of the plan in TODO.md); the later steps each wait
  for a go.

Read `LESSONS.md` before touching the engine. The old project (cold-lava) is in git
history, last at commit `baa45eb`; nothing from it comes back without a reason a user would
notice.

## Crates

- `crates/engine` (`lode-engine`): `model.rs` is the contract every client sees as JSON;
  `parse` (text → `Note`, and what an editor marks in it), `follow` (where an editor's caret goes when
  its note changes on disk), `blocks` (the `$$` and `%%` blocks pulldown-cmark doesn't have),
  `fields` (a mine's task fields, docs/mine.md, which `parse` and `edit` both go by), `resolve` (a mine's link rules, docs/mine.md), `mine` (the mine a folder is
  in, or why none opens, and `lode init`), `import` (`lode import`: a vault copied into a new
  mine, translated as docs/mine.md says), `workspace` (scan, backlinks, reload, summary,
  full-text search), `watch`, `settings` (`.lode.toml`), `write` (the only write),
  `edit` (one change to one item, read back), `frontmatter` (one tag or property changed, every
  other byte kept, read back), `query`, `places` (where a task can go, as the
  place picker lists it). No UI dependencies.
- `crates/cli` (`lode`): JSON in and out, for scripts and extensions.
- `crates/app` (`lode-app`): the Tauri desktop app, a client of the engine.

## Commands

```bash
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo run -p lode -- query example-mine --tasks --open --text-output
cargo run -p lode -- init FOLDER   # makes FOLDER a mine
cargo run -p lode -- import VAULT MINE   # copies a vault into a new mine, translated
```

## Working agreement

Set by the operator on 2026-12-10, after the old project drifted: "I can focus in product, you
focus in implementation, I tell you when you're drifting, you tell me when I'm doing too much."
Discussing a product idea is not a go to build it; wait for one. Say so when a request widens
the scope or when shipped work hasn't been used yet.

## Starting out

Set by the operator on 2026-12-10, until lode has a bunch of users.

- "we should choose the better one and not start dragging stuff, that's only if we havea bunch
  of users": no backward-compatible shims, aliases or old formats kept alongside the new shape
  (see "Build on what's there" for reshaping).
- "that's an unnecessary edge case": fix what a person would notice. A case no real workspace
  or action reaches gets no new handling or tests; the PR names it and says why nobody reaches
  it, and where the code still has to say something (an `expect`, a match arm), the reason sits
  beside it, as "Errors and green checks" asks. This doesn't cover failures a person can hit (bad input, I/O, a file changed underneath)
  or anything that could lose or half-write a workspace file: those are decided as "Errors and
  green checks" says, and LESSONS.md's refusals stay.

## Build on what's there

Set by the operator on 2026-12-10, in substance: grow the tower with the blocks it's made of.

- New work extends what exists: a new judgment is another engine module reading the same facts,
  a new client goes through the same CLI, a new field goes in the same history log. Build on
  top of the engine or under it, never beside it.
- When the existing shape no longer fits, reshape it, migrate its callers and delete the old
  one. Don't add a second way of doing the same thing next to the first.
- No patches in other materials: no client-side copy of an engine rule, no parallel store or
  format, no workaround that routes around the engine.

## Errors and green checks

Set by the operator on 2026-12-10, in substance: green has to mean it works.

- Decide what every failure does before testing the happy path: where it surfaces, what the
  person is told, what is left as it was. A test that passes on code with unhandled failures
  proves little.
- No error handling that can hide or crash: no `unwrap`/`expect` outside tests unless the
  invariant is proven right there, no `let _ =` or `.ok()` that drops an error a person needed,
  no empty `catch`. If dropping one is right, say why beside it.
- No `#[allow(...)]` to quiet a lint, `dead_code` above all: delete the code or use it.
- Never change a test, a fixture or a check just to make it pass. Fix the code, or show the
  expectation was wrong and say so in the commit.

## Rules

- `CONTRIBUTING.md` is how a change gets merged, and the `ship` skill runs it.
- Workspace files change only through `write.rs` (`replace`, `create`, `remove` for a file a
  change made, on undo, or a note a person deletes, and `rename` for a note a person renames: one
  atomic `RENAME_NOREPLACE`, so the file keeps its permissions, modified time and inode). Never
  `std::fs::write` a workspace file.
- Keep tests few and behavioural. A test that pins internals gets deleted.
- Don't leave TODOs in code: open an issue.

@AGENTS.md
