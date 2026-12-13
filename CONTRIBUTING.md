# How a change gets merged

One request is one PR, squash-merged. `main` takes no direct pushes: a ruleset requires a PR
with the `check` job of `.github/workflows/ci.yml` passing. Agents run the whole sequence
below with the `ship` skill.

1. **Order.** Only work the owner asked for: CLAUDE.md's working agreement says discussing an idea is not a go, and `TODO.md` lists ideas, none of them a go. Say in the PR if the work depends on another PR.
2. **Check locally what you touched**: `cargo fmt --all --check`, `cargo clippy --workspace --all-targets -- -D warnings` and `cargo test -p CRATE` for the crates changed. A change to the app's UI (`crates/app/ui`) also runs the harness on the scenarios it touches, `node harness/shots.mjs OUT_DIR SCENARIO,...`, which runs the binary `LODE` names (else `target/debug/lode`) and runs one at a time on a machine. CI runs the full suite.

   Never share one `CARGO_TARGET_DIR` between worktrees: it has handed a check another worktree's
   build, so the check passed or failed on code that wasn't the branch's. If you set
   `CARGO_TARGET_DIR`, set `LODE=$CARGO_TARGET_DIR/debug/lode` for the harness too.
3. **Open the PR** from the template (`.github/pull_request_template.md`). The title is one
   line a user would understand, because the release notes are written from the titles. A
   user-visible change updates the README in the same PR.
4. **Two reviews by two different agents, neither the PR's author**, posted on the PR:
   behaviour (the PR's `lode` and app built in a worktree beside `main`'s, since CI uploads no builds yet, run on the same workspace, and the harness for the app, trying to break what the PR claims) and design (the
   `design-reviewer` agent, against `CLAUDE.md` and `LESSONS.md`). A must-fix from either blocks the
   merge. Fixes are new commits on the same PR, and both reviews run again. A pushed branch
   is never rebased or force-pushed; bring `main` in with a merge commit. Each review sorts
   its findings into two parts: those about the PR's own change, and everything else. Every
   finding about the PR's own change, must-fix or should-fix, is fixed in the PR before it
   merges. Everything else goes into one issue per PR that holds all of that PR's other
   findings (set by the owner on 2026-12-12: "after every review, yall should only fix the
   stuff pertinent to the PR itself, any other finding goes into a monolithic issue with the
   findings of that PR").
5. **Merge** with a squash once CI is green and both reviews have nothing left about the PR's own change. No one else
   has to approve it. The owner can say "hold" on any PR, and then it waits.

## Releases

Draft a release's notes with `scripts/changelog-draft.sh`, which lists the PRs merged since
the last tag, and rewrite the list for users: a short paragraph on what matters, then Added,
Changed, Fixed, and anything breaking in bold. There is no release process yet: `./install.sh` builds and installs from a checkout.
