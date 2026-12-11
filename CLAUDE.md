# lode — notes for Claude

Notes as data. lode is its own notes app: its home is a mine, a folder of Markdown notes in
lode's own conventions. The engine reads a mine into notes and items (tasks, headings, list
items) with stable ids, answers queries, and makes small safe edits (tick a task, set a field).
Every client goes through the engine.

## Direction

Set by the operator on 2026-12-10: "it should be it's own app which can import vaults", and the
import is "one way".

- lode's model and a mine's conventions are lode's own, named the way lode thinks about tasks,
  dates, repeats and the inbox. Obsidian's names and syntax don't reach the engine's core.
- An Obsidian vault comes in once, through an importer that translates its syntax and settings
  into a mine and says what it couldn't translate. lode never writes back to a vault.
- "Mine" is the app's word for a lode folder, as Obsidian says "vault"; the person names the
  folder. Until the mine format and importer land, the engine still reads Obsidian syntax as
  described below; new work goes toward the mine, not deeper into Obsidian's features.

Read `LESSONS.md` before touching the engine. The old project (cold-lava) is in git
history, last at commit `baa45eb`; nothing from it comes back without a reason a user would
notice.

## Crates

- `crates/engine` (`lode-engine`): `model.rs` is the contract every client sees as JSON;
  `parse` (text → `Note`), `fields` (the Tasks plugin's emoji, which `parse` and `edit` both
  go by), `resolve` (Obsidian link rules), `workspace` (scan, backlinks, reload, summary,
  full-text search), `watch`, `settings` (`.obsidian/`), `write` (the only write), `edit`
  (one change to one item, read back), `query`. No UI dependencies.
- `crates/cli` (`lode`): JSON in and out, for scripts and extensions.
- `crates/app` (`lode-app`): the Tauri desktop app, a client of the engine.

## Commands

```bash
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo run -p lode -- query example-workspace --tasks --open --text-output
```

## Working agreement

Set by the operator on 2026-12-10, after the old project drifted: "I can focus in product, you
focus in implementation, I tell you when you're drifting, you tell me when I'm doing too much."
Discussing a product idea is not a go to build it; wait for one. Say so when a request widens
the scope or when shipped work hasn't been used yet.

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
- Workspace files change only through `write.rs` (`replace`, `create`, and `remove` for a file
  a change made, on undo). Never `std::fs::write` a workspace file.
- Keep tests few and behavioural. A test that pins internals gets deleted.
- Don't leave TODOs in code: open an issue.
