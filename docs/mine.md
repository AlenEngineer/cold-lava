# The mine format

A mine is the folder lode keeps a person's notes in. The person names it. This file is what lode
reads and writes in a mine. `example-mine/` is a mine made from `example-workspace/` by these
rules.

Until the engine reads a mine (step 2 of "The mine" in `TODO.md`), lode reads the Obsidian
flavour that LESSONS.md describes. Where this file and LESSONS.md disagree, this file is the mine
and LESSONS.md is what the importer translates.

## A folder with a `.lode.toml` is a mine

- Notes are `.md` files anywhere in the folder. Every other file is an attachment, and lode never
  reads what is inside one: a task line in a `.csv` is not a task.
- `.lode.toml` sits at the root. It may be empty. When the app opens a folder without one, it
  asks before writing one.
- A folder with `.obsidian/` is a vault, even when it also has a `.lode.toml`. The engine
  refuses to open a vault as a mine, so no client writes into one. A vault is only imported.
- `.lode/` holds lode's own data, such as the history log. A person never edits it.
- lode skips names starting with `.`, folders named `node_modules`, and symlinks.

## Settings are `.lode.toml`

| Key | Value | Default |
| --- | --- | --- |
| `inbox` | Where `lode add` writes: one note (`"Inbox.md"`) or a note a day (`"Journal/{date}.md"`). `.md` is added when missing. | `"Inbox.md"` |
| `date` | How `{date}` in `inbox` is written: `YYYY`, `YY`, `MMMM`, `MMM`, `MM`, `M`, `DDDD`, `DDD`, `DD`, `D`, `dddd`, `ddd`, `d`, `E`, `WW`, `W`, `GGGG`, text in `[brackets]`, and digits, spaces and punctuation as themselves. It may hold `/`. Any other letter makes `.lode.toml` unreadable. | `"YYYY-MM-DD"` |

No other file holds settings. When lode can't read `.lode.toml`, it says why and refuses to add
to the inbox until it can, as it does today, so a task never lands in a note the person didn't
set.

## Notes are Markdown

- Code blocks, inline code, math and HTML comments hold no links, tags or tasks.
- A tag is `#` then letters (Unicode letters count), digits, `_`, `-` and `/`. It is not all digits (`#42`), and it does
  not follow a word character (`a#b`) or a `\`, or sit inside a URL.
- Frontmatter is YAML between `---` lines at the top. Every key is a property. `tags` also adds
  tags.
- `%%` is text. Obsidian's `%%comments%%` mean nothing in a mine.
- `^block-id` at the end of a line names that line. An edit to the line keeps it. Moving the line
  carries it, and deleting the line deletes it.

## Links resolve by path or by a name only one note has

A link is `[[target]]`, `[[target|shown text]]`, `[[target#Heading]]`, `[[target#^block-id]]`,
an embed `![[target]]`, or a Markdown link `[text](path)`. `[[#Heading]]` links into the same
note.

lode resolves `target` in this order, ignoring case:

1. A path from the mine's root, with or without `.md`: `[[Projects/Assay Log]]`.
2. A path relative to the linking note's folder, when it starts with `./` or `../`.
3. A note whose file name is `target`, or an attachment whose file name is `target`, when
   exactly one has it.

A target that is a path from the root is that note, even when another note has the same file
name: `[[Lode]]` is `Lode.md` when the root has one. Otherwise, a name two or more notes share
resolves to none of them. lode lists the link as ambiguous with
the notes it could mean, and the person writes the path. A Markdown link resolves by step 1 or 2
only, its path percent-decoded.

## Tasks are checkbox list items

Every list item that starts with a checkbox is a task. The symbol in the box is its status:

| Line | Status |
| --- | --- |
| `- [ ] Pack the kit` | todo |
| `- [/] Pack the kit` | doing |
| `- [x] Pack the kit` | done (lode also reads `[X]`) |
| `- [-] Pack the kit` | cancelled |

- Ticking a todo or doing task makes it done and adds `done:` with today's date.
- Cancelling a task makes it cancelled and adds `cancelled:` with today's date.
- Ticking a done or cancelled task makes it todo and removes its `done:` or `cancelled:`.
- A box with any other symbol, such as `[?]`, is a todo task. lode refuses to tick it, because it
  can't know what the symbol means. Other edits work as on any task.

## Fields are `name:value` words on the task's line

A field is one word of the task's first line: a field name, a colon, and a value with no spaces,
with a space or the line's start or end on each side. Fields can sit anywhere after the checkbox.
A word inside a link or inline code is never a field. lode writes a new field at the end of the
line, before a `^block-id`, and changes an existing field where it is.

| Field | Value | Example |
| --- | --- | --- |
| `due` | a day, `YYYY-MM-DD` | `due:2026-12-12` |
| `scheduled` | a day | `scheduled:2026-12-13` |
| `start` | a day | `start:2026-12-15` |
| `created` | a day | `created:2026-12-01` |
| `done` | a day | `done:2026-12-05` |
| `cancelled` | a day | `cancelled:2026-12-03` |
| `priority` | `highest`, `high`, `medium`, `low`, `lowest` | `priority:high` |
| `every` | a repeat rule, its spaces written as `-` | `every:week-on-tuesday,friday` |
| `until` | the last day a repeating task comes back | `until:2027-03-01` |
| `time` | `HH:MM`, a span `HH:MM-HH:MM`, or several joined by `,` | `time:09:00,21:00` |
| `next` | which of a task's times it is at now | `next:21:00` |

- `every` takes the rules `lode repeat` follows, without the leading "every": `every:day`,
  `every:2-weeks`, `every:weekday`, `every:month-on-the-last-friday`, `every:week-when-done`.
  lode writes rules lowercase, with nothing after a comma: `every:week-on-tuesday,friday`.
- Ticking a task with `every` works as it does today: lode writes the next occurrence above it
  and marks this one done.
- lode does not write `created` on new tasks. The history log records when a task first
  appeared. lode reads `created` when a person or the importer wrote it.
- Names are lowercase. `Due:2026-12-12` is text, and so is `next:` with nothing after it. Both
  are common in prose ("Note: call Bob"), so lode says nothing about them.
- Write `due:2026-12-12` as text inside inline code: `` `due:2026-12-12` ``.

A field lode can't trust stops edits to its task:

- A field word whose value lode can't read (`due:friday`, `due:2026-12-12,`) stays text.
- When a name appears twice on a line, the first counts.
- In both cases lode lists the task with the field it couldn't read or the repeated name. It
  refuses to tick, cancel or set any other field of that task until the line is fixed. Without
  that refusal, a tick could drop an `every` rule nobody saw was unreadable.
- Setting the field the problem is in is the fix: lode writes the value at the first word with
  that name and removes the others. Deleting or moving the task works as usual.
- A task's id leaves out every word with a field name, a colon and a value, readable or not, so
  fixing a field doesn't change the id.

The same task in a vault and in a mine:

| Vault | Mine |
| --- | --- |
| `- [ ] Book the rental truck 🔺 📅 2026-12-09` | `- [ ] Book the rental truck priority:highest due:2026-12-09` |
| `- [ ] Check the weather ⏳ 2026-12-13 📅 2026-12-14` | `- [ ] Check the weather scheduled:2026-12-13 due:2026-12-14` |
| `- [ ] Log every sample in [[Assay Log]] 🔁 every day 📅 2026-12-15` | `- [ ] Log every sample in [[Assay Log]] every:day due:2026-12-15` |
| `- [-] Visit a working mine ❌ 2026-12-03` | `- [-] Visit a working mine cancelled:2026-12-03` |
| `- [ ] Take the pills [time:: 09:00, 21:00] 🔁 every day ⏳ 2026-12-09` | `- [ ] Take the pills time:09:00,21:00 every:day scheduled:2026-12-09` |

## What a mine doesn't have

Each of these is a vault feature. The importer translates it or reports it.

| Vault | In a mine |
| --- | --- |
| Daily notes settings | `inbox` and `date`. A format with a token `date` doesn't have (`Do`, `dd`) is reported, and the importer writes `inbox = "Inbox.md"`, so the person sees where tasks go. |
| The templates folder | Not copied, and reported. A template's empty task would show as an open task. |
| Other `.obsidian/` settings (graph, plugins) | Not copied, and reported. |
| The Tasks plugin's emoji fields | `name:value` fields. A value the mine can't read (`📅 friday`) is copied as `due:friday` and reported, and lode lists the task until it is fixed. |
| `🆔`, `⛔` and `🏁` (task ids, dependencies, on completion) | No field. Left as text and reported. |
| The Tasks plugin's custom statuses | Each becomes the status of its type: todo `[ ]`, in progress `[/]`, done `[x]`, cancelled `[-]`. A line with a non-task status becomes a plain list item without its box, and is reported. |
| The Tasks plugin's global filter | None. Every checkbox item is a task. |
| Dataview fields, `[key:: value]` and `(key:: value)` | One whose name is a mine field becomes that field. The Tasks plugin's Dataview names `completion` and `repeat` become `done` and `every`. Others stay as text and are reported. |
| Links by a shared name, a partial path (`[[Sub/Note]]`), a `/`-rooted path, or a Markdown link by name | Rewritten to the path of the note Obsidian resolved them to. |
| `aliases` in frontmatter | A property. lode doesn't resolve a link by an alias, in a vault or a mine. |
| `%%comments%%`, and plugin data kept in them (Kanban settings) | Copied as text, and reported. |
