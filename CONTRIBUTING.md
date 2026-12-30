# Contributing

This file is the one place the rules for changes, issues and releases are written; the other
docs and the agents' skills point here. Whether an idea is already planned, decided or turned
down: [AGENTS.md](AGENTS.md#where-to-look) lists where each answer is, in the order to look.

## Issues and labels

Every issue has one type: `type:bug` (it doesn't do what the docs or the code say),
`type:feature` (something new), `type:finding` (noticed by a review or an agent, and not
fixed on the PR it came from) or `type:root` (a root cause found by five whys). The issue
forms set it. Findings and root causes also get an area, and findings a severity and a
reach. `scripts/labels.sh` is the one list of labels and what each means, severities and
reaches worst first: read them there, change them there, then run it.

An idea or feature decided against is closed as not planned with a one-line reason and the
`wontfix` label, never silently, so whoever has it next finds the answer.

| To see | Run |
|---|---|
| Issues with no type yet | `gh issue list --search '-label:"type:bug" -label:"type:feature" -label:"type:finding" -label:"type:root"'` |
| Bugs, features | `gh issue list --label type:bug`, `gh issue list --label type:feature` |
| Findings waiting for five whys | `gh issue list --label needs-5whys` |
| Findings whose cause is below the bar for a root (step 2), read again each pass | `gh issue list --label candidate-root` |
| Root causes not ranked yet | `gh issue list --label type:root --search '-label:scheduled'` |
| Root causes ranked (in the order of the [roadmap](TODO.md#root-causes)) | `gh issue list --label type:root --label scheduled` |
| Findings closed into a root cause (each root's own are on its checklist) | `gh issue list --state closed --label rooted` |
| Ideas decided against | `gh issue list --state closed --label wontfix` |
| Findings closed as not reachable in use | `gh issue list --state closed --label reach:contrived` |

### Areas and scopes

The areas are also the scopes. Each `area:` line in `scripts/labels.sh` gives what the area
covers and the paths it lives in, so the one list says both. An area is a concern, not always
a directory: two areas' paths can overlap, and a change can fall in two.

- A commit's [Conventional Commits](https://www.conventionalcommits.org/) scope and a branch's
  topic start with an area's name: `fix(<area>): …`, `fix/<area>-<topic>`. A change in two
  areas takes the one it is about. `git diff --name-only origin/main... | scripts/areas.sh`
  names the areas its paths fall in.
- Each PR gets the `area:` labels of the paths it touches, from the same list, by
  `.github/workflows/areas.yml`. It only adds; a wrong one is taken off by hand. No check
  fails on an area or a scope.
- A new file or directory, or a moved one, goes into an area's paths in the same PR, or onto
  the unmapped list in `scripts/labels.sh` with the reason it is in no area:
  `scripts/check-labels.sh` fails on a tracked file that is in neither, and on a path that
  matches no file.

## How a change gets merged

One request is one PR, squash-merged. `main` takes no direct pushes: a ruleset requires a PR
with the `check` job of `.github/workflows/ci.yml` passing. Agents run the whole sequence
below with the `ship` skill.

1. **Order.** Only work the owner asked for: CLAUDE.md's working agreement says discussing an
   idea is not a go, and `TODO.md` lists ideas, none of them a go. Say in the PR if the work
   depends on another PR.

   Before work starts, the owner agrees to its size: the expected lines (±), the new commands
   or contract fields, the change a user would see, and the smallest fix a user would notice
   beside it. At about twice the lines, or when the work needs something the estimate didn't
   name, stop and ask again. The PR's Size line holds the estimate and the current count, or
   says that none was agreed.
2. **Check locally what you touched**: `cargo fmt --all --check`,
   `cargo clippy --workspace --all-targets -- -D warnings`, and `cargo test -p CRATE` for the
   crates changed. A change to the app's UI (`crates/app/ui`) also runs the harness on the
   scenarios it touches, `node harness/shots.mjs OUT_DIR SCENARIO,...`, which runs the binary
   `LODE` names (else `target/debug/lode`) and runs one at a time on a machine. CI runs the
   `check` job of `.github/workflows/ci.yml` — not the harness.

   Never share one `CARGO_TARGET_DIR` between worktrees: it has handed a check another
   worktree's build, so the check passed or failed on code that wasn't the branch's. If you
   set `CARGO_TARGET_DIR`, set `LODE=$CARGO_TARGET_DIR/debug/lode` for the harness too.
3. **Open the PR** from the template (`.github/pull_request_template.md`). The title is one
   line a user would understand, because the release notes are written from the titles. A
   user-visible change updates the README in the same PR.

   Verification holds results, not promises, before the reviews start, so the reviews read
   them. The reviews wait for a run the PR's claim rests on, so one long run doesn't cost two
   rounds. Any other run still going is listed as not checked, with why. Each result is in
   Verification itself, or in a comment it links, as the numbers or log lines that show it
   and the commit it ran on, not only a path on one machine. A run another thread or agent
   owns counts only once its result is there. (#540's run was another thread's, which deleted
   its output.) A later commit that touches what a result covers runs it again or lists it as
   not checked.

   Verification also names, for each behaviour that Change or Decided promises, the test that
   fails without it, or says "not tested" and why.

   Whoever wants a heavy build or run (a second release build, a benchmark), author or
   reviewer, first says what it would settle and about how long it takes, and skips it when a
   build or result already there settles that.
4. **Reviews by different agents, none of them the PR's author**, one per lens, posted on the
   PR. Two run on every PR: behaviour (the PR's `lode` and app beside `main`'s, run on the same
   workspace, and the harness for the app, trying to break what the PR claims) and design
   (against `CLAUDE.md`, `LESSONS.md` and `docs/mine.md`). Others run when the diff matches:
   tests (test files), resilience (async, I/O, queues, saved state), contract (formats,
   interfaces, configs, a linked issue), and any in `.claude/lenses/`. Each report shows what it
   checked and the proof, what it tried beyond that, and what it couldn't prove.

   The behaviour review uses the author's prebuilt binaries of the PR's head, which Verification
   names with the commit SHA they were built from, since CI uploads no builds yet. It builds only
   what is missing (`main`'s, or a head nobody built), in a worktree, one build at a time and
   under a memory cap (`systemd-run --user --scope -p MemoryMax=SIZE -p MemorySwapMax=0`).

   Each reviewer reads the PR's description and every comment on it. It writes each finding's
   scenario: who is hurt, as a severity, and how it is reached in use, as a reach (both in
   `scripts/labels.sh`), with what someone is doing when it happens. And it sorts its findings
   so:
   - **About the PR**: a line it adds or changes, its title or description, or a behaviour it
     claims or changes, even when an older bug is what breaks it. A reviewer reads the whole
     function or file a changed line is in, but a flaw in its unchanged lines is about the PR
     only when the change makes it worse or it breaks such a behaviour.
   - **Must-fix**: a finding about the PR where the PR breaks or doesn't deliver what it
     claims, makes anything worse than on `main` (any correctness regression it introduces,
     however small; for performance, only when measured in a release build it breaks a stated
     budget, worsens complexity such as O(n) to O(n²), or adds noticeable latency — e.g.
     ≥10–15 ms on an interactive action or ≥10% on a hot batch path; set by the user on
     2026-12-29: "this seems more sensible" / "yeah please change that wording"), leaves a doc
     wrong or incomplete about what the PR itself changes, goes
     against a recorded decision (AGENTS.md, "Where to look") without saying so, or can lose a
     user's data or work. One exception: a `reach:unusual` regression first found after round
     3 that can't lose or miswrite data may be filed, as every other finding is, instead of
     blocking the merge (set by the user on 2026-12-28: "yes to all", cold-lava CM6 wave retro,
     T3 thread d155167c). A must-fix is dealt with in one of three ways:
     - Fixed on the PR as new commits, at its cause: the rule it breaks, on every path that
       reaches it, not only the case the review saw. A second must-fix on the same operation
       isn't patched again. It gets the one premise check the operation is allowed, which
       names the fact being guessed and who owns it, and the operation is reshaped to go
       through one function that holds the rule. If another must-fix follows on the same
       operation, stop and ask the owner **only** when the reshape isn't converging (genuinely
       stuck or guessing) or fixing/skipping requires a real product or contract tradeoff
       (narrowing a promise, changing user-facing behavior, or accepting a limitation); if the
       fix is clear, small, and strictly better with no tradeoff, apply it and keep moving
       without pausing for a rubber stamp. Set by the user on 2026-12-30 ("I'm not liking this
       workflow, it is asking of my opinion when the better answer it already knows" / "yes,
       update it"). (The reshape itself was approved by the owner on 2026-12-20, "yes, do
       both", from #626.)
     - Shown wrong in a PR comment.
     - Settled by the owner's answer, when it needs their call.
   - **The owner's call.** A must-fix, or any choice the PR makes, needs it when it would
     change what lode does or promises its users (the CLI's JSON and the mine's format
     included) beyond what the owner asked for, or reverse a decision of theirs. So does a
     must-fix whose handling would leave a regression or another known cost in place, except
     the late regression above, which the author may file. The PR waits for the answer, which
     is posted on it in the owner's words, recorded in Decided, and settles the finding:
     "accept it as is" needs no commit, and "later" files it as a finding. No later round
     raises it again unless a later commit makes it worse.
   - **Calls the owner can overturn.** Every other choice is the author's: it goes in Decided
     as (agent) and stands until overturned. One that knowingly leaves something wrong, or
     asks the owner a question still unanswered at the merge, also gets an issue, linked from
     its line in Decided.
   - **Every other finding.** Chosen by the owner on 2026-12-18 (#629), from the global
     `ship` skill's text, which came from another project's five-whys pass: small, localized
     should-fixes on lines this PR itself adds or changes (a doc typo, a missing re-export, a
     one-line nit, splitting a helper the PR just added) may be fixed alongside a must-fix
     round instead of filing an issue. Everything else, wider refactors and anything outside
     the PR's new lines, is never fixed on the PR. It is filed as
     [Findings and root causes](#findings-and-root-causes) says, and listed in the PR's
     Findings line. Agent additions (#552): the PR's Findings line also lists each should-fix
     fixed on the PR, and a round with no must-fix fixes none (they are filed, so a clean
     round is the last; confirmed by the owner on 2026-12-28, "go aheadwith the 4 of em",
     #718).
   - **Rounds.** A round is all reviews for the PR (behaviour, design, and each other lens the
     diff matches) of one commit, the PR's head when the round starts, and each report names it.
     Nothing is pushed until all reports for the round are in; a push before that voids the
     round. The rerun is a new round: it covers the lines changed since the last non-voided
     round (or the whole PR when there is none), and findings from a voided round's report
     count as earlier-round findings. Each report is saved to a file as soon as it comes in,
     then posted. Round 1 reviews the whole PR. When a round has must-fixes, once all are
     dealt with, push any fixes, wait for CI, and run all reviews again. From round 2 each
     review checks that findings from its own earlier rounds were dealt with (each lens
     re-checks its own), reviews the lines changed since the last non-voided round (or the
     whole PR when there is none), and raises any must-fix it sees in the PR and any late
     `reach:unusual` regression the exception above lets the author file; nothing else.

   A pushed branch is never rebased or force-pushed; bring `main` in with a merge commit.
5. **Merge** with a squash once CI is green, a round has no must-fix, and every finding of
   every round has ended in the PR's finding ledger. It ends as `fixed` (a later round checked
   it), `shown wrong`, `owner's call` (with a link to their answer), `filed #N`, `decided` (a
   recorded decision settles it, linked), `contrived`, or `same as <ID>`. One that is missing
   or still `open` blocks it. No one else has to approve it. The owner can say "hold" on any
   PR, and then it waits. Before merging, re-check every finding issue filed or commented on in
   earlier rounds against the final head, closing any that later commits fixed and updating
   moved line references. Read the description and the PR's comments once more: neither
   promises anything still to come. (#540 said a run's result would go in a comment before
   merge, merged 12 seconds after its last review, and the comment never came.) Then whoever
   merges (for agents, the `ship` flow) fills in the end of the description's Reviews section:
   how many rounds the reviews took, the time from opened to merged, the finding issues filed,
   and any should-fixes fixed on the PR. It also checks that Decided holds every must-fix's
   rule and every answer from the owner. The description becomes the merged commit's message
   unchanged, so a later five-whys pass can measure whether rounds converge and `git blame` on
   a line reaches its reason.

## Findings and root causes

A finding fixed where it was seen tends to come back somewhere else. So the findings that
aren't fixed on their PR are collected, and fixed at the cause several of them share.

1. **One issue per finding.** Search the open issues first: a duplicate gets a comment there.
   Otherwise file it with the finding form, or from a shell with `scripts/file-finding.sh`,
   which reads the title from a file and checks the labels against `scripts/labels.sh`:
   `type:finding`, `needs-5whys`, an area, a severity and a reach, and a body that names the PR
   it came from, where it was seen, how to see it and its scenario. A `reach:contrived`
   finding, one only constructed inputs reach, is not filed: the PR's Findings line lists it as
   "contrived, not filed". A finding that a recorded decision settles is not filed either
   (unless the owner answered "later"): one against the owner's decision is put to the owner
   with the decision quoted ("reopen it?"), and one against an agent's decision is filed naming
   it. Agents use the `file-finding` skill.
2. **Five whys** run over every open `needs-5whys` and `candidate-root` issue when ten or more
   `needs-5whys` are open, and before each release (agents: the `root-causes` skill). Only the
   owner waives a pass that is due, and the waiver, in the PR's Decided, quotes their whole
   sentence word for word and names the PRs it covers. For any other PR the pass is still due.
   Set by the user on 2026-12-28: "yes to all" (cold-lava CM6 wave retro, T3 thread d155167c).

   First a triage gives each of them a reach label, if it has none. A `reach:contrived` one is
   closed as not planned with "Not reachable in use: <why>.", keeping its reach label and not
   `wontfix` (that is for ideas decided against), and goes no further. A root cause that an
   open `type:root` issue already names becomes a checkbox on it. Any other becomes a
   `type:root` issue only when it explains three or more findings, two or more that include one
   of the two worst severities, or one with the worst severity and `reach:normal`, counting
   open `candidate-root` findings with the same cause; a `cause:process` root, found from how
   the work went, is filed with none. When a closed root already names the cause, no new root
   is filed: tick any stale boxes on the closed one, then reopen it if its new findings meet
   that bar by themselves. Otherwise each waits as `candidate-root`, and its comment names that
   closed root. Set by the user on 2026-12-28: "go aheadwith the 4 of em" (cold-lava five-whys
   pass).

   Each root has an area and one `cause:` label (`scripts/labels.sh` says what each means). Its
   body holds the chain, the fix at the root, a small first step, and a checklist of the
   findings it explains. Each finding is then closed as a duplicate of its root, with the
   `rooted` label, or closed with the reason it doesn't hold on `main`. Closing a finding, for
   whatever reason, removes the status label it held (`needs-5whys` or `candidate-root`).

   A finding whose cause is below that bar stays open: it moves from `needs-5whys` to
   `candidate-root`, with a comment naming its cause. It no longer counts toward the ten, and
   each later pass reads it again, so later findings with the same cause can lift it over the
   bar. Any change to the findings pipeline's state labels moves every open finding to the
   new labels in the same PR.
3. **Ranking.** Root causes are ranked in the [roadmap](TODO.md#root-causes), and labelled
   `scheduled` once there; the first is next. A finding scores its severity's points times its
   reach's weight. The worst severity scores as many points as there are levels, the least 1
   (3, 2 and 1 for three). The weights are 2 for `reach:normal`, 1 for `reach:unusual` and 0
   for `reach:contrived`. A root's score is the sum over its open (unticked) findings (a box is
   ticked only once its fix is on `main`), and the higher score ranks first. A tie goes to the
   root with the most severe open finding, then to the one with more open findings, then to the
   older issue. Roots with no scored finding (usually `cause:process`,
   found from how the work went) rank after every scored root, the one seen in more PRs
   first, then the older issue.
4. **A root's fix** is an ordinary PR. The PR that finishes it takes the root off the roadmap.
   It writes the rule that keeps the class away as one line in `LESSONS.md`'s "Rules from root
   causes", which the design review reads (a `cause:process` root's rule goes in the step of
   this file it governs), and where a check can express the rule (a compiler or linter rule, a
   type, a test or a CI grep that fails the next time the cause appears) it adds that check to
   CI in the same PR and marks the line **(check)**. Until a line's root is fixed, the line
   covers only what a PR adds. When a fix merges, the fixer ticks what it fixed on the root's
   checklist and adds any finding filed on that PR with the root's cause. A root closes only
   when every box is ticked or moved to another issue. Set by the user on 2026-12-28: "go
   aheadwith the 4 of em" (cold-lava five-whys pass).
5. **Working a finding on its own.** Nobody fixes a finding issue directly unless it has the
   worst severity, `sev:data`, and `reach:normal`. Every other finding waits for its root.

## Releases

Each release fixes at least one root cause: a `type:root` issue closed as completed since the
last tag. A release that can't wait for one gives its reason, written where the root causes
would have been. Nothing checks it yet: whoever releases looks with
`gh issue list --state closed --label type:root`.

Before a release, run the [five whys](#findings-and-root-causes) over the open findings. Draft
its notes with `scripts/changelog-draft.sh`, which lists the PRs merged since the last tag, and
rewrite the list for users: a short paragraph on what matters, then Added, Changed, Fixed, and
anything breaking in bold. There is no release process yet: `./install.sh` builds and installs
from a checkout.
