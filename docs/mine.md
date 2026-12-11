# The mine format

A mine is the folder lode keeps a person's notes in. The person names it. This file is what lode
reads and writes in a mine. `example-mine/` is a mine made from `example-workspace/` by these
rules.

Until the engine reads a mine (step 2 of "The mine" in `TODO.md`), lode reads the Obsidian
flavour that LESSONS.md describes. Where this file and LESSONS.md disagree, this file is the mine
and LESSONS.md is what the importer translates.

## A folder with a `.lode.toml` is a mine

- Notes are `.md` files anywhere in the folder. Every other file is an attachment.
- `.lode.toml` sits at the root. It may be empty. Opening an empty folder as a mine writes one.
- `.lode/` holds lode's own data, such as the history log. A person never edits it.
- Names starting with `.` are not notes or attachments.

## Settings are `.lode.toml`

| Key | Value | Default |
| --- | --- | --- |
| `inbox` | Where `lode add` writes: one note (`"Inbox.md"`) or a note a day (`"Journal/{date}.md"`). `.md` is added when missing. | `"Inbox.md"` |

No other file holds settings.

## Notes are Markdown

The rules for code, tags, frontmatter and block ids are the ones lode reads today:

- Code blocks, inline code, math and HTML comments hold no links, tags or tasks.
- A tag is `#` then letters, digits, `_`, `-` and `/`. It is not all digits (`#42`) and does not
  follow a word character (`a#b`).
- Frontmatter is YAML between `---` lines at the top. `tags` adds tags and `aliases` adds names
  the note is linked by. Every other key is a property.
- `^block-id` at the end of a line names that line. lode never moves or removes one.

## Links resolve by path or by a name only one note has

A link is `[[target]]`, `[[target|shown text]]`, `[[target#Heading]]`, `[[target#^block-id]]`,
an embed `![[target]]`, or a Markdown link `[text](path)`.

lode resolves `target` in this order, ignoring case:

1. A path from the mine's root, with or without `.md`: `[[Projects/Assay Log]]`.
2. A path relative to the linking note's folder, when it starts with `./` or `../`.
3. A note whose file name or alias is `target`, or an attachment whose file name is `target`,
   when exactly one has it.

A name two or more notes share resolves to none of them. lode lists the link as ambiguous with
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

Ticking a todo or doing task makes it done. Ticking a done or cancelled task makes it todo and
takes away its `done:` or `cancelled:` date. A box with any other symbol is a todo task that lode
does not change. lode says why when asked to.

## Fields are `name:value` words

A field is one word of the task's text: a field name, a colon, and a value with no spaces.
Fields can sit anywhere after the checkbox. lode writes a new field at the end of the line,
before a `^block-id`, and changes an existing field where it is.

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
- Ticking a task with `every` works as it does today: lode writes the next occurrence above it
  and marks this one done.
- lode does not write `created` on new tasks. The history log records when a task first
  appeared. lode reads `created` when a person or the importer wrote it.
- A word with a field name, a colon and a value lode can't read (`due:friday`) is text. lode
  lists the task as having a field it couldn't read. A second field of the same name is the
  same.
- Write `due:2026-12-12` as text inside inline code: `` `due:2026-12-12` ``.
- Names are lowercase. `Due:2026-12-12` is text.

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
| `.obsidian/` settings (daily notes, templates, graph) | The daily notes folder and format become `inbox`. The rest is reported and not copied. |
| The Tasks plugin's emoji fields | `name:value` fields. |
| `🆔`, `⛔` and `🏁` (task ids, dependencies, on completion) | No field. Left as text and reported. |
| The Tasks plugin's custom statuses and global filter | The four statuses above. Every checkbox item is a task. |
| Dataview fields, `[key:: value]` | `time`, `next` and `until` become fields. Others stay as text and are reported. |
| A link to a name several notes share, resolved shallowest first | Ambiguous until the person writes the path. |
