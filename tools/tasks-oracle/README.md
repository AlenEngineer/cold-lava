# Tasks oracle

lode reads and writes the Tasks plugin's emoji format, so a task written in Obsidian means the
same thing in lode. This checks that claim against the plugin's own code: it reads every line
of a corpus with the Tasks plugin and with lode, and every repeat rule with both, and lists where
they differ.

```bash
bun tools/tasks-oracle/check.ts              # exits 1 on a divergence the allowlist doesn't explain
bun tools/tasks-oracle/check.ts --show 20    # more examples per group
bun tools/tasks-oracle/check.ts --dump d.json  # every divergence, as JSON
```

It needs `bun`, `cargo` and the network on its first run. It builds `lode` with `cargo build -p
lode` (into `$CARGO_TARGET_DIR` when set).

## What it runs

- `fetch.sh` downloads the Tasks plugin release it pins (`TAG`, now 8.7.0) to
  `~/.cache/lode-tasks-oracle/` and installs its packages there, without their install scripts.
  Nothing of it is in this repository.
- `tasks-driver.ts` is copied into that source and run with bun. It reads lines with
  `Task.fromLine` under the default settings (emoji format, no global filter, default statuses),
  and rules with `Recurrence.fromText` and `next`, ticking a task five times from a start date.
  The `obsidian` package holds only types; its imports go to the mock Tasks' own tests use.
- lode reads the same lines through `lode note`, one list item each in one note, and the rules
  through `lode repeat RULE --from DAY -n 5`. Nothing of lode's reading is redone in JavaScript.

## The corpus

- Task lines quoted in the Tasks plugin's tests (`tests/**/*.ts`, `*.json`) and docs
  (`docs/`, `resources/`).
- The task lines of lode's `example-workspace`.
- 4000 generated lines (seeded, so every run reads the same ones): every Tasks field, its other
  emoji (`📆`, `🗓️`, `⌛`, `⏫️`), valid and invalid dates, ids and id lists, `🏁`, in any order,
  with spaces, double spaces, tabs or nothing between an emoji and its value, among tags, text,
  block ids, lode's `[time:: …]`, `[next:: …]`, `[until:: …]` and other Dataview fields, under
  every list marker and with unknown status symbols.
- Repeat rules: those in the corpus and a generated set (intervals, weekdays, days of the month,
  months, `when done`), each from six start days chosen for month ends and a leap day.

For each line it compares whether it is a task, the status symbol, the description, the block
id, and each field the Tasks plugin knows: `due`, `scheduled`, `start`, `created`, `done`,
`cancelled`, `priority`, `recurrence`, `id`, `dependsOn`, `onCompletion`. For each rule it
compares whether each accepts it and, when both do, the next five due dates.

## Where lode differs on purpose

`allowlist.json` names each difference that is meant, with why. An entry holds the divergence's
`kind` and optional regexes on the `line`, the `tasks` reading and the `lode` reading; `strip`
is a regex taken out of the Tasks reading, after which the two must be equal. The check fails on
an entry that explains nothing, so the list can't outlive what it explains.

- **Dataview fields.** lode reads `[name:: value]` and `(name:: value)` anywhere on a line and
  takes them out of the text: its own `[time:: …]`, `[next:: …]` and `[until:: …]`, and fields
  named like a Tasks field (`[due:: 2026-01-01]`, as the Tasks plugin's Dataview format writes
  them). The Tasks plugin's emoji format leaves them in the description. Like the Tasks plugin,
  lode reads no emoji before one: lode writes its fields before the emoji.
- **A block id after a tab.** lode reads Obsidian's `^id` after any space or tab. The Tasks
  plugin wants a space before it; after a tab it is description, so the Tasks plugin reads no
  field before it, and neither does lode.
- **`- [ ]text`.** Obsidian draws a checkbox only when a space or the line's end follows `]`,
  and lode goes by Obsidian. The Tasks plugin reads it as a task.
- **Repeat rules the Tasks plugin misreads.** Its rule parser (rrule's `parseText`) drops words
  it can't read and repeats by the rest: `every day schedule` is `every day`, `every weekend` is
  `every week`, `every year on March 1` is `every March` on the start's day, `every hour` moves a
  day, and `for 3 times` starts counting again on each new task. lode refuses these rules and
  says why. These belong to `recur.rs`; its owner decides whether any should be read.
