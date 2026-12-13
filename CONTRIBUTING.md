# How a change gets merged

One request is one PR, squash-merged. `main` takes no direct pushes: a ruleset requires a PR
with the `check` job of `.github/workflows/ci.yml` passing. Agents run the whole sequence
below with the `ship` skill.

1. **Order.** Only work the owner asked for: CLAUDE.md's working agreement says discussing an idea is not a go, and `TODO.md` lists ideas, none of them a go. Say in the PR if the work depends on another PR.
2. **Check locally what you touched**: `cargo fmt --all --check`, `cargo clippy --workspace --all-targets -- -D warnings` and `cargo test -p CRATE` for the crates changed. A change to the app's UI (`crates/app/ui`) also runs the harness on the scenarios it touches, `node harness/shots.mjs OUT_DIR SCENARIO,...`, which runs the binary `LODE` names (else `target/debug/lode`) and runs one at a time on a machine. CI runs fmt, clippy and the tests, not the harness.

   Never share one `CARGO_TARGET_DIR` between worktrees: it has handed a check another worktree's
   build, so the check passed or failed on code that wasn't the branch's. If you set
   `CARGO_TARGET_DIR`, set `LODE=$CARGO_TARGET_DIR/debug/lode` for the harness too.
3. **Open the PR** from the template (`.github/pull_request_template.md`). The title is one
   line a user would understand, because the release notes are written from the titles. A
   user-visible change updates the README in the same PR.

   Verification holds results, not promises, before the reviews start, so the reviews read
   them. A run still going waits, or Verification lists it as not checked. Each result is in
   Verification itself, or in a comment it links, as the numbers or log lines that show it
   and the commit it ran on, not only a path on one machine. A run another thread or agent
   owns counts only once its result is there: #540's run was another thread's, which
   deleted its output. A later commit that touches what a result covers runs it again or
   lists it as not checked. A result added or a promise taken out after a review round is
   one the reviews haven't read (step 5).
4. **Two reviews by two different agents, neither the PR's author**, posted on the PR:
   behaviour (the PR's `lode` and app built in a worktree beside `main`'s, since CI uploads no builds yet, run on the same workspace, and the harness for the app, trying to break what the PR claims) and design (the
   `design-reviewer` agent, against `CLAUDE.md` and `LESSONS.md`). Each reviewer reads the
   PR's description, every comment on it and its findings issue, and sorts its findings and
   the issue's items into two parts by this definition, the one every brief points to. A
   finding is **about the PR** when it concerns a line the diff adds or changes, the PR's
   title or description, a behaviour the PR claims, or a test of that behaviour, including
   when an older bug is what breaks that behaviour. Anything else is **everything else**. If
   either review calls a finding about the PR, it is, unless the owner's answer moved it to
   the findings issue (step 5).
5. **Findings.** Set by the owner on 2026-12-12: "after every review, yall should only fix
   the stuff pertinent to the PR itself, any other finding goes into a monolithic issue with
   the findings of that PR".
   - Every finding about the PR, must-fix or should-fix, is dealt with in the PR, and nothing
     else is fixed there. Dealt with means one of:
     - a fix, as a new commit, or as an edit when the finding is about the title or
       description;
     - dropping the change the finding is about;
     - for a case CLAUDE.md's "Starting out" says nobody reaches, the PR's description
       naming it and saying why; never a case that section excludes;
     - for a finding whose claim is wrong (not its sorting), the author showing why in a
       PR comment.

     A finding that needs the owner's call goes to the owner. The author posts the owner's
     answer as a PR comment, and that answer deals with it: by one of these, or by moving it
     to the findings issue, where the author adds it (making the issue if there is none) and
     it stays. The next review checks each fix, naming and showing, and reports the finding
     again when its evidence still shows the failure or the naming or showing doesn't hold.
     Otherwise it doesn't report again a finding that is dealt with, or one already in the
     findings issue unless it sorts that one as about the PR, which an item the owner's
     answer moved there never is. When a review sorts a finding in the issue as about the
     PR, the author deals with it in the PR and takes it out of the issue.
   - Everything else goes into one issue for the PR, whose body is the list. The author
     makes it in the first round that has something else, links it from the PR's Reviews
     section, and edits the body to add each round's other findings (leaving out what it
     already holds) and to remove one that moves into the PR. No issue when there is nothing
     else. It stays open after the merge, for the owner to decide what to do with it.
   - When a round has findings about the PR, including one the owner's answer then moved
     to the issue, or Verification (the section, or a comment it links) changed after the
     round, both reviews run again on the current head once all of them are dealt with.
     Linking a review under Reviews is not a change to Verification. A pushed branch is
     never rebased or force-pushed; bring `main` in with a merge commit.
6. **Merge** with a squash once CI is green, the latest round of both reviews has no finding
   about the PR and ran after Verification's last change, any of that round's other
   findings are in the findings issue, and the description promises nothing still to come:
   read it once more just before merging. #540 said a run's result would go in a comment
   before merge, merged 12 seconds after its last review, and the comment never came. No
   one else has to approve it. The owner can say "hold" on any PR, and then it waits.

## Releases

Draft a release's notes with `scripts/changelog-draft.sh`, which lists the PRs merged since
the last tag, and rewrite the list for users: a short paragraph on what matters, then Added,
Changed, Fixed, and anything breaking in bold. There is no release process yet: `./install.sh` builds and installs from a checkout.
