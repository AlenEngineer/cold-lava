# The mine format

A mine is the folder lode keeps a person's notes in. The person names it. This file is what lode
reads and writes in a mine. `example-mine/` is a mine made from `example-workspace/` by these
rules.

lode moved to the mine in step 2 of "The mine" in `TODO.md`. It opens only a mine, found by the
table below, reads a task's statuses and fields, links and `%%` as this file says, and takes its
settings only from `.lode.toml`. `lode init` makes a mine, and `lode import` makes one from a vault
(step 3), and the app makes one from its first screen. Where this file and LESSONS.md disagree, this file is the mine and LESSONS.md is
what the importer translates.

## A folder whose `.lode.toml` says `format = 1` is a mine

- Notes are `.md` files anywhere in the folder. Every other file is an attachment, and lode never
  reads what is inside one: a task line in a `.csv` is not a task.
- `.lode.toml` sits at the root and holds `format = 1`. lode before the mine never wrote that
  key, so a vault or a workspace with a `.lode.toml` from before the mine is not a mine. The engine
  opens only a mine.
- lode finds a folder's mine the way git finds a repository. It looks at the folder, then at each
  folder above it, for the nearest one that holds a `.lode.toml` or `.obsidian/`. What that folder
  holds decides, the first row that matches answering:

  | Found | lode |
  | --- | --- |
  | A `.lode.toml` that isn't valid TOML, or has a `format` other than `1` | Opens nothing, and names the file and the line to fix. |
  | A `.lode.toml` with `format = 1` | Opens that folder's mine, so a subfolder opens the mine it is in. An `.obsidian/` beside it changes nothing. |
  | A `.lode.toml` without `format`, or `.obsidian/` | Opens nothing. It is a workspace from before the mine or a vault, and lode names that folder to run `lode import` on. So a subfolder with a `.lode.toml` from before the mine, in a mine also opened in Obsidian, is told to import the subfolder. For a `.lode.toml` without `format`, lode adds: if this was a mine, put back `format = 1`. |
  | Neither | Opens nothing, and says to run `lode init`. |

  The app offers the same.
- Two commands make a mine, and both write `format = 1`: `lode init FOLDER` and `lode import
  VAULT MINE`. The app asks before either. Both make the folder, and any missing above it, when
  it isn't there yet. Both refuse a `FOLDER` or `MINE` for which the table finds anything, with
  that row's message (for a mine: the folder of the mine it is in). For a
  `MINE` in a vault or a workspace from before the mine, `lode import` names that folder rather
  than say to import it. `lode import` also refuses a `MINE` inside `VAULT`. So neither writes
  into a vault, and no mine is made inside another. The table looks only upward, so a vault or a
  mine inside `FOLDER` doesn't stop `lode init`, and the new mine leaves that folder out.
- `VAULT` is a folder for which the table finds a `.lode.toml` without `format`, `.obsidian/`, or
  nothing.
- lode leaves out of a mine any subfolder with its own `.lode.toml` or `.obsidian/`, and lists
  the folders it left out. So it reads and writes nothing in a vault inside a mine. Opening that
  subfolder gets its own answer from the table.
- A mine someone moves into a vault by hand is still a mine, and lode writes to it. Nobody does
  this yet, so nothing stops it.
- A mine someone also opens in Obsidian gets an `.obsidian/` folder. It stays a mine, and lode
  skips that folder as it skips every name starting with `.`.
- `.lode/` holds lode's own data, such as the history log. A person never edits it.
- lode skips names starting with `.`, folders named `node_modules`, symlinks, and subfolders with
  their own `.lode.toml` or `.obsidian/`.

## Settings are `.lode.toml`

| Key | Value | Default |
| --- | --- | --- |
| `format` | `1`. Required. Any other value, or none, and the folder is not a mine. | none |
| `inbox` | Where `lode add` writes: one note (`"Inbox.md"`) or a note a day (`"Journal/{date}.md"`). Spaces around it are dropped, `.md` is added when missing, and `.md` in capitals (`Inbox.MD`) is refused. | `"Inbox.md"` |
| `date` | How `{date}` in `inbox` is written: `YYYY`, `YY`, `MMMM`, `MMM`, `MM`, `M`, `DDDD`, `DDD`, `DD`, `D`, `dddd`, `ddd`, `d`, `E`, `WW`, `W`, `GGGG`, text in `[brackets]`, and anything that isn't an ASCII letter as itself. It may hold `/`. Month and weekday names are English. Any other ASCII letter makes `date` unreadable, and so do `Do` and `dd`, which Obsidian writes as `9th` and `Sa`. | `"YYYY-MM-DD"` |

No other file holds settings. When `.lode.toml` isn't valid TOML, lode doesn't open the folder
and says why. When it can't read `inbox` or `date` (a wrong type, a path it refuses, a token
`date` doesn't have), it says why and refuses to add to the inbox until it can, so a task never
lands in a note the person didn't set.

## Notes are Markdown

lode reads CommonMark, with tables, `~~strikethrough~~` and the constructs below. Where this
file and a Markdown library differ, this file is right.

- Code blocks, inline code, math and HTML comments hold no links, tags or tasks.
- Inline math is `$…$` or `$$…$$` within one paragraph, the way inline code is. `$…$` has no space
  right after its first `$` or right before its last, so `$5 and $6` is text.
- `$$` pair up in the order they are written: the first opens, the next closes it, whatever is
  between them (a list item, a quote, blank lines), and one that closes never opens another pair.
  One in code or HTML, or written `\$$`, isn't counted. A `$$` that none closes is text.
- A math block is a pair whose first `$$` starts a line and whose second ends a later one (only
  spaces and tabs can follow it), with something between them. Both are in the same `>` quote and
  indented the same. Every line between them is in that quote too and, unless blank, indented at
  least as far. No code or HTML between them holds a `$$`. All of both lines and of those between
  them is in the block.
- Any pair but a math block, or inline math on one line with something in it, can have a stray `$$`:
  `dinner $$` above a math block, or a `$$` indented under a task that nothing closes before the
  next task, which is indented less. That pair and every `$$` after it in the note make no math
  block. Their lines are read as any others, so a task there is a task, and `$$…$$` within one
  paragraph, on one line or more, is still inline math. A `$$` that isn't closed and a later one
  indented the same, with no line between them indented less, are a math block, so a task between
  them is math.
- A tag is `#` then letters (Unicode letters count), digits, `_`, `-` and `/`. It is not all
  digits (`#42`), and it does not follow a word character (`a#b`) or a `\`, or sit inside a URL.
- Frontmatter is YAML between a first line `---` and the next line `---`. Every key is a property.
  `tags`, a list or one string split at commas and spaces, also adds tags. A `---` that isn't on
  the first line, or that no later `---` closes, is Markdown's. Adding or taking out a tag, lode
  writes `tags` as `tags: [a, b]`; setting a property, it writes `name: value` with the value as
  text, or plain when a number replaces a number, or `true` or `false` replaces either of them
  (`k: 4` becomes `k: 5`, not `k: '5'`). It sets nothing over a list, a mapping, a value with a
  YAML tag or text of several lines. A new entry goes last, and the two `---` go with the last one.
- `%%` is text. Obsidian's `%%comments%%` mean nothing in a mine, so a task between two `%%` is a
  task. A line that holds only `%%` is a paragraph of its own, never the words of the task or
  paragraph above it. In a line with other words, `%%` is one of them.
- A line right after a list item, indented or not, goes on with the item's words, unless it starts
  a block: a list item (nested, one with words, numbered from 1 if at all), a heading, a quote, a
  code block, a rule, an HTML block, a math block or a `%%` line. A line of only `---` or `===`,
  indented to the item's words, ends them too: it underlines them as a heading. A block indented
  to the item's words is inside the item, and is moved and deleted with it. Any other block but a
  list item ends the list. A line's start is after its indentation, less than four spaces past the
  words around it, and any `>`.
- `^block-id` at the end of a line names that line. An edit to the line keeps it. Moving the line
  carries it, and deleting the line deletes it.

## Links resolve by path or by a name only one note has

A link is `[[target]]`, `[[target|shown text]]`, `[[target#Heading]]`, `[[target#^block-id]]`,
an embed `![[target]]`, or a Markdown link `[text](path)`. `[[#Heading]]` links into the same
note. In a table, `|` is written `\|`.

An embedded image can end with its size in pixels after a `|`: `![[scale.png|300]]` is 300 wide,
`![[scale.png|300x200]]` is 300 by 200, and `![[scale.png|The scale|300]]` and
`![The scale|300](scale.png)` have shown text too. The size is no part of the shown text. A file is
an image when its name ends in `.avif`, `.bmp`, `.gif`, `.jpeg`, `.jpg`, `.png`, `.svg` or `.webp`,
case aside. A web image, `![The scale|300](https://example.com/scale)`, is always one, whatever its
address ends in. In a link, or an embed of any other file, `300` is shown text.

A link out of the mine is `[text](https://example.com)`, `<https://example.com>`,
`<me@example.com>`, or a bare address, `https://example.com`. A bare address starts with `http://`
or `https://`, case aside, then a letter or a digit, and doesn't follow a letter or a digit. It
goes on to a space or a `<`, or to where inline code, math, a link, emphasis or a `\` escape starts
or ends. Any of `. , : ; ! ? ' " * _ ~` at its end isn't part of it, nor is a `)` or `]` that closes
nothing opened in it. No other address is a link when bare: `www.example.com` and `me@example.com`
are text.

lode resolves `target` in this order, ignoring case:

1. A path from the mine's root, with or without `.md`: `[[Projects/Assay Log]]`.
2. A path relative to the linking note's folder, when it starts with `./` or `../`.
3. A note whose file name is `target`, or an attachment whose file name is `target`, when
   exactly one has it.

A target that is a path from the root is that note, even when another note has the same file
name: `[[Lode]]` is `Lode.md` when the root has one. Otherwise, a name two or more notes share
resolves to none of them. lode lists the link as ambiguous with the notes it could mean, and
the person writes the path. A Markdown link resolves by step 1 or 2 only, its path
percent-decoded.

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

- A task hasn't started until its `start` day, nor until the `start` day of any task it is
  under that isn't done or cancelled: a subtask waits for its parent. It never waits past its own
  `due` or `scheduled` day, whichever is earlier: from that day it has started.
- `every` takes one of these rules. `lode repeat` takes the same with spaces for `-` and "every"
  in front. `N` is a number from 1, and can be left out, as can what is in `[ ]`:

  | Rule | Comes back |
  | --- | --- |
  | `N-days` | Every N days. |
  | `weekday` | Monday to Friday. It takes no `N`. |
  | `N-weeks[-on-WEEKDAYS]` | Every N weeks, a week starting on Monday, on those weekdays, or on its date's. |
  | `N-WEEKDAYS` | The same: `sunday` is `week-on-sunday`. |
  | `N-months` | Every N months on its date's day, or on the month's last when the month is shorter. |
  | `N-months-on-the-DAYS` | Every N months on those days. A month with none of them is skipped. |
  | `MONTHS[-on-the-DAYS]` | Every year in those months, on those days or on its date's. It takes no `N`. |
  | `N-years` | As `N-months`, 12 to a year. |

  - A unit or a weekday is written with or without an `s` (`mondays`), a weekday or month whole or
    as three letters.
  - `WEEKDAYS`, `MONTHS` and `DAYS` are one or more, with `,`, `-and-` or `-or-` between.
  - A day is `1st` to `31st` or `last`, with or without `-day` after it, or a weekday of the
    month, `1st-tuesday` to `5th-tuesday` or `last-friday`. `2nd-last` counts from the month's
    end. `first`, `second` and `third` are words for `1st`, `2nd` and `3rd`.
  - `the` can be left out, and goes only before the first day. Either every day has a weekday or
    none has: `month-on-the-2nd-tuesday-and-4th-tuesday`, not `month-on-the-2nd-and-4th-tuesday`,
    where the 2nd could be a day of the month.
  - `-when-done` at the end counts from the day the task is done, not from its date.
  - A rule has no end in it. `until:` is the last day, and nothing ends it after a number of times.

  lode writes rules lowercase, with nothing after a comma: `every:week-on-tuesday,friday`.
- Ticking a task with `every` works as it does today: lode writes the next occurrence above it
  and marks this one done.
- lode does not write `created` on new tasks. The history log records when a task first
  appeared. lode reads `created` when a person or the importer wrote it.
- Names are lowercase. `Due:2026-12-12` is text, and so is `next:` with nothing after it. Both
  are common in prose ("Note: call Bob"), so lode says nothing about them.
- Write `due:2026-12-12` as text inside inline code: `` `due:2026-12-12` ``.

A field lode can't trust stops edits to its task:

- A field word whose value lode can't read (`due:friday`, `due:2026-12-12,`) is not read as a
  field.
- When a name appears twice on a line, the first counts.
- In both cases lode lists the task with each field it couldn't read or each repeated name. It
  refuses every change to the task's status or fields until the line is fixed. Without that
  refusal, a tick could drop an `every` rule nobody saw was unreadable.
- Setting or removing a field with a problem is the fix, one field at a time. Setting writes the
  value at the first word with that name and removes the others. Changing the task's text keeps
  its field words. Deleting or moving the task works as usual.
- A task's id leaves out every field word, readable or not, so fixing a field doesn't change the
  id. A word inside a link or inline code is not a field word and stays in the id.

The same task in a vault and in a mine:

| Vault | Mine |
| --- | --- |
| `- [ ] Book the rental truck 🔺 📅 2026-12-09` | `- [ ] Book the rental truck priority:highest due:2026-12-09` |
| `- [ ] Check the weather ⏳ 2026-12-13 📅 2026-12-14` | `- [ ] Check the weather scheduled:2026-12-13 due:2026-12-14` |
| `- [ ] Log every sample in [[Assay Log]] 🔁 every day 📅 2026-12-15` | `- [ ] Log every sample in [[Assay Log]] every:day due:2026-12-15` |
| `- [-] Visit a working mine ❌ 2026-12-03` | `- [-] Visit a working mine cancelled:2026-12-03` |
| `- [ ] Take the pills [time:: 09:00, 21:00] 🔁 every day ⏳ 2026-12-09` | `- [ ] Take the pills time:09:00,21:00 every:day scheduled:2026-12-09` |

## What a mine doesn't have

Each of these is a vault feature, or lode's own data from before the mine. The importer
translates it or reports it, by file and line. It reads and translates every note, and opens every
other file it copies, before it writes, so a file it can't read refuses the import with nothing
written. It copies the other files after the notes, one at a time, and writes the mine's
`.lode.toml` last, once every other file is on disk, so an import cut short leaves a folder that
isn't a mine, and the person deletes it and imports again. On Linux the folders are on disk by
then too. Elsewhere only the files are, so if the system crashes during the import, a folder may
have lost a file. It also copies the vault's `.lode/history`, whose note paths are the same in
the mine, and keeps every file's modified time, so the history doesn't see every note as changed
on the day of the import, and every file's and folder's permissions, the mine's own folder's
taken from the vault's, so a note or a folder only its owner could read still is. A folder takes
its permissions once `.lode.toml` is written; until then its owner may also write to it, so a
read-only folder doesn't stop the person deleting an import cut short. A folder that can't take
its permissions keeps its owner's and is reported, with the rest of the report. A file changed
during the import keeps the time of the text it was copied with. A note the importer doesn't copy,
such as a template, shows in the history as removed that day.

| Vault | In a mine |
| --- | --- |
| A daily notes folder with a leading or trailing `/` | Written without it. |
| A subfolder with its own `.lode.toml` | Its notes are copied with the rest. Its settings and its `.lode/history` are reported, not copied. |
| `.lode.toml` from before the mine | Its `inbox` and `date` carry over, and win over the daily notes settings. An `inbox` or `date` lode refuses (`/Journal/{date}`) is reported, and the importer writes `inbox = "Inbox.md"`. Without a `date`, its `{date}` is `YYYY-MM-DD`, as in a mine, so the importer writes none. Any other key is reported. |
| Daily notes settings, when no `.lode.toml` sets `inbox` | `inbox` and `date`. A format with a token `date` doesn't have (`Do`, `dd`), or settings the importer can't read, are reported, and the importer writes `inbox = "Inbox.md"`, so the person sees where tasks go. |
| The templates folder | Not copied, and reported. A template's empty task would show as an open task. |
| Other `.obsidian/` settings (graph, plugins) | Not copied, and reported. |
| The Tasks plugin's emoji fields | `name:value` fields. A value the mine can't read (`📅 friday`) is copied as `due:friday` and reported, and lode lists the task until it is fixed. |
| `🆔`, `⛔` and `🏁` (task ids, dependencies, on completion) | No field. Left as text and reported. |
| The Tasks plugin's custom statuses | Each becomes the status of its type: todo `[ ]`, in progress `[/]`, done `[x]`, cancelled `[-]`. A line with a non-task status becomes a plain list item without its box, and is reported. A symbol no status maps (`[?]`, `[>]`), with or without the plugin's settings, stays, and is reported once for the vault: lode reads it as todo and won't tick it. |
| The Tasks plugin's global filter | None. Every checkbox item is a task. |
| Dataview fields, `[key:: value]` and `(key:: value)` | One whose name is a mine field becomes that field. The Tasks plugin's Dataview names `completion` and `repeat` become `done` and `every`. Its value is translated as the emoji's are: spaces after a comma go, and a repeat rule loses its leading `every`, is lowercased and takes `-` for spaces. A value still unreadable after that is copied as a field word with `-` for spaces and reported, and lode lists the task until it is fixed. Others stay as text and are reported, and so does one whose value holds a link or code (`[due:: [[2026-12-22]]]`, `📅 [[2026-12-22]]`), as a field's value is one word. |
| Links by a shared name, a partial path (`[[Sub/Note]]`), a `/`-rooted path, a path from the linking note's folder (`[y](Y.md)` in `a/X.md` for `a/Y.md`), or a Markdown link by name | Rewritten to the path of the note Obsidian resolved them to. Obsidian tries a path from the note's folder first, then from the root, then by name. A wikilink with no shown text gets its old target as its shown text, so the note reads as it did: `[[Samples]]` becomes `[[Projects/Samples\|Samples]]`. |
| `aliases` in frontmatter | A property. lode doesn't resolve a link by an alias, in a vault or a mine. |
| `%%comments%%`, and plugin data kept in them (Kanban settings) | Copied as text, and reported. |
| Names starting with `.`, `node_modules`, symlinks | Not copied, as a mine skips them. Each folder and symlink is reported. |
| An empty folder | Copied, as every folder is, so the mine's folders are the vault's. |
