# lode, for agents

Notes as data: reads a Markdown mine into tasks, headings and list items with stable ids,
answers queries, and makes small safe edits ([README.md](README.md)). How a change gets
merged, how findings are filed and how releases are made is [CONTRIBUTING.md](CONTRIBUTING.md);
the `ship` skill runs its merge steps.

## What to do next

Asked "what should we do", "what's next" or "where are we", run the `whats-next` skill: it reads
the open PRs, findings, root causes and release state live, and recommends by CONTRIBUTING's
rules and its own order for weighing them. A doc's "next" line or an earlier session's summary
is never the answer alone: check it against the live state.

## Where to look

To answer "is X planned, was X decided, how does X work, why is X like this", look in this
order, and say what each place said:

1. [The roadmap](TODO.md): what is planned, and the root causes ranked for fixing.
2. Open issues: `gh issue list --search "<words>"`, and by type, area or state with the queries
   in CONTRIBUTING's [Issues and labels](CONTRIBUTING.md#issues-and-labels).
3. Closed issues and merged PRs, for what was decided, turned down and why:
   `gh issue list --state closed --search "<words>"`, with `--label wontfix` for the ideas
   decided against, each closed with its reason; `gh pr list --state merged --search "<words>"`,
   and `gh pr view N --comments` for a PR's reviews.
4. [docs/mine.md](docs/mine.md), [CLAUDE.md](CLAUDE.md) and [LESSONS.md](LESSONS.md): the mine
   format, goals and non-goals, how each part works, and the design decisions.
5. [README.md](README.md): how it behaves, as promised to its users.
6. `git log -S "<text>"`, `git log -L` and `git blame`: when and why the code became what it
   is. Each merged commit's **Decided** section holds the choices its PR made and why.
7. `type:root` issues, open and closed: the structural causes already known
   (`gh issue list --state all --label type:root`).

Together these are the **decision record**. Each decision says who made it: the owner (their
words, or a link to where they said it) or an agent (the run or PR it came from). An agent may
question an agent's decision; an owner's decision changes only when the owner says so.

A new idea goes through these, in this order, before it is proposed, and is then filed with the
feature form. The `propose-idea` skill does both. Ideas, and the talk about them, live in
`type:feature` issues.

## In this repo

- Skills: `ship` (CONTRIBUTING's merge steps), `file-finding` (one issue per finding, or a
  comment on its duplicate), `propose-idea` (is it planned, decided or turned down; then a
  feature issue), `root-causes` (five whys over the `needs-5whys` issues, filing `type:root`
  issues) and `whats-next` (where the tracked work stands, and what to do next). These
  currently run from the global skills (`~/.claude/skills/`); a copy in `.claude/skills/` is
  followed instead if added, since each global skill checks for it first.
