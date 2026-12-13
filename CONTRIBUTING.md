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
   `design-reviewer` agent, against `CLAUDE.md` and `LESSONS.md`). Each review sorts its
   findings into two parts. A finding is **about the PR** when it concerns a line the diff
   adds or changes, a behaviour the PR claims, or a test of that behaviour; anything else
   is **everything else**, even when the PR's new code is what brought it to light.
   - Every finding about the PR, must-fix or should-fix, is dealt with in the PR, and nothing
     else is fixed there (set by the owner on 2026-12-12: "after every review, yall should
     only fix the stuff pertinent to the PR itself, any other finding goes into a monolithic
     issue with the findings of that PR"). Dealt with means a fix, or, for a case CLAUDE.md's
     "Starting out" says nobody reaches, the PR naming it and saying why.
   - Everything else goes into one issue for the PR, made after its first reviews and
     linked from its Reviews section. Later reviews of the same PR add to that issue. No
     issue when there is nothing else.
   - When the two reviews sort one finding differently, the PR's author decides and says
     why on the PR.

   Fixes are new commits on the same PR, and both reviews run again. A pushed branch is
   never rebased or force-pushed; bring `main` in with a merge commit.
5. **Merge** with a squash once CI is green and neither review has a finding about the PR
   left. No one else has to approve it. The owner can say "hold" on any PR, and then it
   waits.

## Releases

Draft a release's notes with `scripts/changelog-draft.sh`, which lists the PRs merged since
the last tag, and rewrite the list for users: a short paragraph on what matters, then Added,
Changed, Fixed, and anything breaking in bold. There is no release process yet: `./install.sh` builds and installs from a checkout.
