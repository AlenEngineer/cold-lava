# Later

Ideas worth doing, not now. Nothing here is a go: the operator picks what gets built (see the
working agreement in CLAUDE.md). Taste goes in `.lode.toml` with a sensible default; judgments
live in the engine so every client agrees.

## First: use what's built

Rounds 3 and 4 are on `main` and barely used. Use them for a while, then pick the next thing
from what got in the way: a stale abstraction to reshape, a behaviour to fix, a feature to
extend. New work grows out of what exists (see "Build on what's there" in
CLAUDE.md).

## The mine: lode as its own app

Direction set by the operator on 2026-12-10 (see "Direction" in CLAUDE.md): lode becomes its own
app, its home will be a mine, and a vault comes in through a one-way importer. Step 1 was
approved on 2026-12-10 ("do step 1 then"); each later step waits for its own go.

1. **The mine format** is `docs/mine.md`, with `example-mine/` (#518).
2. **The engine reads and writes a mine.** Obsidian parsing (Tasks emoji, plugin statuses,
   `.obsidian/` settings, Obsidian link rules) moves out of the core into the importer.
   `example-workspace` becomes the importer's test vault; `example-mine` replaces it elsewhere, in
   the harness and CLAUDE.md's commands. Everything that writes or teaches a `.lode.toml` gains
   `format = 1`: `harness/fixtures.py`, `tools/scale/generate.py`, the README and `lode --help`.
   The contract's names follow the mine: the `recurrence` field (and `repeat`) becomes `every`,
   holding the rule with spaces as `lode repeat` takes it; the status name `In Progress` and kind
   `in-progress` become `doing`; the `non-task` kind goes. `.lode.toml` gains `format` and `date`.
   New behaviour: the engine finds the mine by walking up from the folder, opens only a mine, and
   says what to do otherwise, and `lode init` makes one; a daily `inbox` path lode refuses stops
   adds instead of falling back to `Inbox.md`; a task with an unreadable or repeated field is
   listed and refuses every change to its status or fields, except setting or removing that field,
   until fixed (today only some of these are refused, and an unreadable emoji date is plain text);
   the id key leaves out every field word.
3. **`lode import VAULT MINE`.** Copies notes and attachments, translates task lines and settings,
   reports what it couldn't translate, refuses a folder that isn't empty or that `docs/mine.md`
   says no mine may be made in. Never writes to the vault. Copies `.lode/history` and keeps
   modified times. A test imports `example-workspace` and diffs the result against `example-mine`,
   so the two can't drift. The test vault first gains lines with `[time::]`, `[until::]`, Tasks'
   Dataview fields, a `^block-id`, a custom and a non-task status, a link by a shared name, and a
   daily-notes format other than `YYYY-MM-DD`.
4. **The app.** First run offers "open a mine" or "import a vault"; the person names the
   folder (lode suggests the vault's name).
5. **Issues.** Close or rewrite what assumed lode lives in a vault (#507's settings parts,
   #511, #513's git-style move); triage the pre-rebuild issues #456-#485 on their own.

Cancelled for this on 2026-12-10: #492, #494, #502, #503, #504.

## The weekly review (the next client)

One screen, weekly or on demand, each item with its action inline (plan it, re-date it, break
it down, cancel it), one key each, undoable.

- **Drift.** Tasks whose dates keep moving, inbox tasks older than a week, projects with
  nothing ticked in two weeks.
- **Effort by area.** Completed tasks grouped by area: the folder by default, a frontmatter
  `type:` or tag when set.
- **Quiet notes, told apart.** Cemented (quiet, still linked from active notes), dormant (quiet,
  nothing links to it), maybe outdated (what it depends on changed since).
- **Outdated propagates.** If A links to B and B changed after A did, A may be outdated, and
  doubt keeps spreading, weaker at each step. Age alone means nothing.

## The four judgments it needs

Each is checked against the vault's own history before it ships: replay the log and measure
whether it predicted what the person did next. That replay also sets the defaults.

1. **Survival analysis (Kaplan–Meier) on task lifetimes, for drift.** "A task open after 3
   weeks has an 8% chance of being done here." Reschedules feed the hazard rate.
2. **Community detection (Louvain/Leiden) on links and shared tags, for areas.** The areas notes
   actually form, offered beside folders.
3. **PageRank and HITS on the link graph, for cemented vs dormant.** Authorities that are rarely
   edited but well referenced are cemented. Combine with each note's edit rate under a
   Gamma-Poisson prior, so thin evidence stays quiet.
4. **Doubt propagation, for outdated.** `d = (I − αW)⁻¹ s`: `s` is how much each note changed
   since its dependents last did, `W` how much each note depends on each other one (embeds over
   links, the linked section over the whole note, divided by how many notes it links to), `α`
   how far doubt travels. Fit `α` from the history: when B changed, which notes got edited next.
   Default 0.5 until there's history. How many flags a review shows is taste: config, default 5.

Small data needs priors: a personal vault has few events per note, and a judgment speaks only
when the evidence is there.

## Groundwork those need

- **Richer history, soon.** History not recorded is lost. Each change should carry how big it
  was and which sections it touched, and links added or removed should be moments of their own.
  Git-tracked vaults can rebuild some of it from diffs; nothing else can.
- **The link graph as engine data.** `Workspace::links` and `lode links` give every note's
  links in one call (from the scale test); the judgments should read the graph from there.
- **One module per judgment,** reading the same facts, instead of growing `history.rs`.

## The rest of the menu

For when a client asks for them.

- Betweenness centrality: notes that bridge two areas.
- Link prediction (Adamic–Adar) plus TF-IDF/BM25 similarity: related but unlinked notes.
- MinHash: near-duplicate notes.
- Beta-Binomial completion rate by weekday: "you planned 12, you usually finish 4 to 7".
- Change-point detection: a note or area that was active and stopped.
- EWMA per area: where attention shifted over months.

## Rules

Automations kept as a note (`Rules.md`), plain lines, every write through the engine with a
first-run preview and undo. After the review works: a wrong rule writes for the person.

- When every subtask is done, tick the parent.
- Inbox tasks older than 7 days go to the review.
- Ticking a task in a #project note logs it in the project's log.
- Every Monday, add the weekly checklist.

## Open decisions from earlier rounds

- **amane bar.** It still has its own copy of the agenda's overdue/today rule and priority
  order (`src/data/lode.rs`); `lode agenda` now gives both, grouped and ordered. Open the exact note a task is in (lode-app needs a note argument and to reuse
  its window). A `lode` command that names the last workspace, instead of the bar reading the
  app's own file. Whether quick add dates new tasks today, so they show under Today. Clear the
  bar's Undo line when its tab closes.
- **History.** Edits made while lode was closed count as changes but log no tasks; the scan
  could log done tasks from their `done:` dates. A rename seen in two watcher bursts logs a remove
  and a create, and the next restart doesn't repair it.
- **Picker.** `next:` stays on the line when the times change.
- **Scale (10k notes).** Open, queries, search, edits and the watcher meet their budgets. Still
  over: the History view's engine time (0.5 to 0.7 s; keep the replayed history and update it,
  instead of replaying each call), the Notes list (0.59 s; a cap or a virtual list, a product
  call), and each refresh reloading all open tasks, started tasks and headings (14 MB). Are the
  Map's 2,000 latest-touched notes and the 200-row group cap the right numbers? The app, the CLI
  and the harness each build the notes list their own way; that belongs in the engine.
- **Outside references (asked 2026-12-10, not decided).** A link that resolves to something
  outside the vault: a path, a file and line in a repo that follows the code, a commit, branch,
  issue or PR with its state. From that: tick-on-merge suggestions, effort per project from
  commits, notes linked to changed code as maybe outdated, code `TODO:` comments as items.
  Waiting on a week of keeping project tasks in the vault.
