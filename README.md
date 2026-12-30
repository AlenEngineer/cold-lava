# lode

Your Markdown notes as data. lode reads a mine, the folder you keep your notes in
([docs/mine.md](docs/mine.md)), into tasks, headings and list items with stable ids, so scripts,
the CLI and the desktop app can query them and make small, safe edits like ticking a task. Keep
writing the notes in your editor. `lode init FOLDER` makes a folder a mine, making the
folder first when there's none yet: it writes a `.lode.toml` that says `format = 1`. lode opens the mine a folder is in, found the way git finds
a repository, and `lode find FOLDER` prints which mine that is. It opens no Obsidian vault, a folder that holds `.obsidian/` without being a mine.
A mine leaves out every subfolder that holds its own `.obsidian/` or `.lode.toml`, so lode reads
and writes nothing in a vault inside a mine.

`lode import VAULT MINE` brings an Obsidian vault into a new mine, the folder `MINE` (creating
missing parent folders if needed). It copies the
notes, attachments and folders, keeping when each file last changed and who may read each file
and folder, and rewrites what a mine reads differently: the Tasks plugin's emoji and Dataview
fields become `due:2026-12-12` words, custom statuses become todo, doing, done or cancelled, and
links by a shared name, a partial path or a path from the note's folder go by the note's path. The
daily notes settings become the inbox. It never writes to the vault, and it prints what it
couldn't translate or didn't copy, by file and line: the templates folder, Obsidian's other
settings, a date it can't read (`📅 friday`) or written as a link, a task id, a checkbox symbol
lode won't tick (`[?]`).

```bash
lode import ~/Vault ~/Notes
lode query example-mine '{"kind":"task","done":false}'
```

## Install

`./install.sh` builds a release and installs the `lode` CLI and the `lode-app` desktop app to
`~/.local/bin`, with a launcher entry. It needs [Bun](https://bun.sh) to build the app's UI. Run
it again to update.

In the app, Settings holds the mine's inbox and date format, saved to its `.lode.toml`, and the
app's own: its theme, the view a mine opens on, whether Agenda shows tasks not started yet, and
where a new mine goes. A new mine can be made from the first screen.

A mine opens on Notes, unless Settings says another view. `Ctrl+K` or `Ctrl+P` opens the quick
switcher from any view: type part of a note's title, path or tags and press `Enter` to jump to it,
or, when no note has that name, to make it.

In Notes, `i` edits the open note as text, `Ctrl+S` saves it and `Esc` goes back to reading; `N`
makes a new note from anywhere. Leaving a note with unsaved text asks first, as does closing the
window or adding a task to that note, and a save is refused when another program changed the file
since it was opened. Headings, links, tags, code, checkboxes and the fields a task holds are marked by
colour or weight as you type, and a field lode can't read stays plain.
Outside code, math, HTML and the frontmatter, typing `[[` offers the notes to link to, and `#` and a
tag's first letters offer the mine's tags that start so: the arrows pick one, `Enter` or `Tab` puts
it in and `Esc` closes the list.
A tag already written in full offers nothing until a `/`, which offers the tags under it.
While editing a list, `Enter` starts the next item, `Tab` puts an item inside
the one above it and `Shift+Tab` takes it back out. Typing `(`, `[`, `{` or `"` adds its closing one. An image pasted into the text, or dropped on the
window while a note is edited, is saved in the note's folder, and its `![[image.png]]` goes at the
caret. Clicking a link to a note that doesn't exist yet, in a note being read or in a task's row,
makes it. Rename, over the open note, gives it another name or takes it to another folder, and
Delete removes it. Each says first how many other notes link to it, as neither changes those links,
and `u` undoes it. Under the note's name, Properties holds its tags and frontmatter: `+ Tag` and
`+ Property` add one, clicking a value edits it, `×` takes one out, and `u` undoes each. A list,
text of several lines, or a number lode can't rewrite in place is changed with Edit, as is any
frontmatter with a whole number past 64 bits. A tag with no `×` is written in the note's text, not
in its frontmatter.

## Writing an extension

An extension is any program that runs `lode` and reads its JSON. `lode help` lists the
commands. Errors go to stderr with exit code 1; a refused edit, query or `lode find` prints its
JSON and exits with 2. `lode find` says which refusal it is in `unopened`: `nothing` is a folder
that is there and in no mine, which `lode init` would make one, and `unreadable` is one that isn't
there or that lode can't look in. Every day lode is given is `YYYY-MM-DD` and a day the calendar has: `lode day TEXT`
prints TEXT as one, or says why it isn't. The app reads a day typed in it the same way, and its
Query view says why under a box whose day the query was refused for.
This script, run in your notes folder, lists the open tasks due by Sunday and ticks the first:

```python
import datetime, json, subprocess

def lode(*args):  # a refused edit exits with 2 and still prints its JSON
    return json.loads(subprocess.run(["lode", *args], capture_output=True, text=True).stdout)

today = datetime.date.today()
sunday = today + datetime.timedelta(days=6 - today.weekday())
tasks = lode("query", "--tasks", "--open", "--date", f"due:..{sunday.isoformat()}")
for t in tasks:
    print(t["fields"]["due"], t["text"])
if tasks:
    t = tasks[0]
    edit = {"path": t["path"], "item": t["id"], "rev": t["rev"], "changes": [{"op": "toggle"}]}
    print(lode("edit", json.dumps(edit)))
```

With the `rev`, lode refuses the edit if the task's line changed after the query. An edit's
`changes` are made in order and saved as one write with one undo, or not at all when lode
refuses one of them: `[{"op": "set-field", "name": "due", "value": "2026-12-24"}, {"op":
"set-field", "name": "every", "value": "every week"}]` dates a task and makes it repeat.
`lode toggle ITEM_ID` does the same without that check, and `lode cancel ITEM_ID` and
`lode delete ITEM_ID` cancel or take out an item that way. `lode watch` prints one JSON line
per change, for a program that keeps running. `lode summary` names the mine's root, even when
run from a folder in it, counts the notes, tasks and tags, and lists the folders, and the ones
left out with why, says in `reads` what lode reads of the mine and what it skips, and in `inbox_label` what the inbox is called where a task can go;
`lode search TEXT` finds the lines of notes that hold TEXT, case and accents aside: `dvorak` finds Dvořák, and `tromso` Tromsø. Each line comes with `found`, its words cut
into `{"text": …}` and `{"found": …}` pieces, so a program can mark what matched. `lode notes`
lists every note with its title, folder, tags and open tasks. `lode notes --search WORDS` lists
only the notes whose path or tags hold every word, their titles marked the same way and with
`fit` (`exact`, `prefix`, `title` or `other`) saying how closely each note's name matches. With
`--links`, each has `link` too, the shortest target to write as `[[target]]`, omitted when none can
lead to it.
`lode tags` lists every tag with how many notes have it, and `lode tags --prefix TEXT` only those that
start with TEXT, case and accents aside, with `"exact": true` on the tag TEXT is in full, accents
counting, as a query's `tag` reads it.
`lode places '{"words": "field doing", "limit": 80}'` lists where a task can go, as the app's
place picker does: every note and its sections, the notes folder by folder with the top level
first, only those holding each word, case and accents aside. `lode settings` prints the mine's inbox and date format as its
`.lode.toml` sets them, with lode's defaults, and in `refusing` each `{key, why}` lode can't
follow, when any is invalid: `--preview '{"inbox": "Journal/{date}", "date": "DD.MM.YYYY"}'`
says where today's new tasks would go with those, or in `refused` each `{key, why}` lode can't
follow, and `--save` writes them, as the app's Settings does.

An item matches a query when it meets every condition the query sets. A date condition names a
field and includes both end days, so `{"dates": {"due": {"after": "2026-12-01", "before":
"2026-12-31"}}}` finds the items due in December. lode refuses a query with an end that isn't a
day: it prints each such end, as `[{"end": "after", "field": "due", "text": "2026-02-30", "why":
"\"2026-02-30\" isn't a day, YYYY-MM-DD"}]`, and exits with 2. Add `"missing": true` to let
items with no date in that field match too. Any field that holds a date works. The field `day` is
the day a task is planned for, which is its scheduled date, or its due date when it has none.
`"started": "2026-12-09"` keeps the tasks that have started by that day: their start date, and
that of an open task they are under, but never past their own due or scheduled day
([docs/mine.md](docs/mine.md)). Before adding a task under another, `lode starts-under ITEM_ID
'{"scheduled": "2026-12-10"}'` gives the day the new task, with those days, would wait until for
the tasks above it, or `null` when nothing above holds it back past its own start; the app's
Subtasks dialog shows it.
`"state"` is a task's status (`todo`, `doing`, `done` or `cancelled`). On the command line,
these are `--date due:2026-12-01..2026-12-31` (either end may be left out), `--missing FIELD`,
`--on DAY` for `--date day:DAY`, `--started DAY` and `--state STATUS`.

Every list item that starts with a checkbox is a task, and the symbol in the box is its status:
`[ ]` todo, `[/]` doing, `[x]` done (`[X]` too) and `[-]` cancelled. Ticking a todo or doing task
makes it done, and ticking a done or cancelled one makes it todo. A box with any other symbol,
like `[?]`, is a todo task that lode refuses to tick, because it can't know what the symbol
means; every other edit works on it. A task's `tick` says what a tick does before you send one:
`{"to": "done"}`, or `{"refused": WHY}`. The app shows a box lode won't tick dashed, with its
symbol, and leaves Tick out of its menu.

Besides `toggle`, an edit can `set-status` (`{"op": "set-status", "state": "doing"}`, with the
word an item's `state` holds), `set-field`, `set-text` or `delete` an item, or `move` it with
everything nested under it:

```json
{"op": "move", "to": {"path": "Projects/Trip.md", "at": {"at": "under", "item": "ITEM_ID"}}}
```

`at` is also `before`, `after`, `end`, or `in-section` with a `heading`. Each edit's result
holds an `undo`. `lode undo UNDO` puts every file back, and refuses when one changed since.

To change a note as text, `lode read-note PATH` prints it whole, as `{path, title, text, eol}`, and
`lode save-note PATH --text TEXT --was SHOWN` writes TEXT over it. SHOWN is the text you read:
when the note no longer holds it, lode writes nothing, prints `{"error": "changed", …}` and exits
with 2. A `kept` there means another program wrote the note while lode did: its text is in that
file, and the note may hold TEXT. `lode create-note PATH` makes a new note, with the folders it is
in and `.md` added when missing, and never over a file that is there (`"error": "exists"`).
`lode rename-note PATH TO` renames or moves a note under the same rules, and `lode delete-note PATH`
removes one; neither changes the links to it. All four print an `undo` too.

An editor that holds a note's text while another program changes it reads it again with
`lode read-note PATH --was SHOWN`. When the note no longer holds SHOWN, it prints `follow` too, for
where the caret goes: `moved` has each line of the words of an item both texts have, as `{was, now}`
counted from 0, and `ends` where an item's words end, in UTF-16 units, on each of their lines that
fields it holds or its block id end. Each line ending counts as one character. `moved` matches items
by their words, or their block ids, so it can be wrong: when a task is reworded and a new one gets
the exact words it had, `moved` takes the new one for it. It leaves out, for a line diff to place, an
item whose words another one under the same parent has too, in either text, what is nested in it, an
item whose words are on more or fewer lines than before, and the lines below an item's words.

`lode edit-frontmatter PATH` makes one change to a note's frontmatter: `--add-tag TAG`,
`--remove-tag TAG`, `--add KEY VALUE`, `--set KEY VALUE` or `--remove KEY`. It rewrites that entry's
lines and keeps every other byte, comments and order included, and starts a frontmatter when there is
none. `--add` is refused when the note has KEY already; `--set` changes its value, or adds it. VALUE is
written as text, so `--add rating 5` writes `rating: '5'`. Only over a number is a number written
plain, and over `true` or `false` either of them: over `rating: 4`, `--set rating 5` writes
`rating: 5`. It refuses what it can't change without losing
something, like frontmatter that isn't valid YAML or `--set` over a list, and with `--rev REV` a note
whose `rev` isn't REV any more. Over a number lode can't rewrite in place, `--set` is refused
even when VALUE is the number the note already holds. It prints `{path, undo, name}`, with `name` the
tag or property as the note has it, and no files in the `undo` when the note said so already.
`lode note PATH` lists the tags it can take out in `frontmatter_tags`, and in
`number_texts` each number among its properties that lode can rewrite in place, as the note writes
it, like `2.50` or `+34600123456`. A number it can't rewrite in place is left out, and a note with
none to list has no `number_texts`.

`lode add-image PATH --mime image/png < shot.png` puts an image beside the note
at PATH and prints `{path, embed}`, with `embed` the text that shows it there; the note stays as it is.

`lode marks < note.md` prints where a text holds headings, code, links, tags, a task's fields and its
checkbox, each `{from, to, kind}` in UTF-16 units, for an editor to mark. An `ignored` one is math,
HTML or the frontmatter, where it reads nothing: not to be styled. A wikilink's has `target_end` too,
where its target ends, unless the link has a line break in it, its target a bracket, or what is after
the target brackets that don't pair up before the `]]`. It needs no mine.

`lode add "Call Ana due:2026-12-24"` writes a new task at the end of today's inbox note. The
inbox is `inbox = "Inbox.md"` in the mine's `.lode.toml`, beside `format = 1`, or a note a day
with `inbox = "Journal/{date}.md"`, and `Inbox.md` without one. `date = "DD.MM.YYYY"` names the
day's note `Journal/12.12.2026.md`, and `YYYY-MM-DD` is the date without one;
[docs/mine.md](docs/mine.md) lists the tokens. While lode can't follow `inbox` or `date`, it says
why and adds nothing to the inbox until they're fixed. `--to PATH` and `--under ID` put the task
elsewhere, and `lode create` takes a whole `CreateRequest`.

A task left in the inbox for 3 days or more with no date (no `start`, `scheduled` or `due`) is
unplanned: the agenda (`lode agenda`, and the app's Agenda) shows it under Unplanned, after
Today, until it gets a date or leaves the inbox. Its age is its `created` date, else its daily
inbox note's day (when its name is one day's), else the day lode's history first saw it written
since a task with its words was last done there; a task none of them dates, or whose words
changed since, stays under No date.

## A task's fields

A field is a `name:value` word on a task's first line, plain text in any editor:
`- [ ] Book the rental truck priority:highest due:2026-12-09`. The names are `due`, `scheduled`,
`start`, `created`, `done`, `cancelled`, `priority`, `every`, `until`, `time` and `next`;
[docs/mine.md](docs/mine.md) says what each holds. lode changes a field where it is and writes a
new one at the end of the line, before a `^block-id`. An item's `fields` hold `every` as
`lode repeat` takes it: `every:week-on-tuesday,friday` is `every week on tuesday, friday`. Its
`when` words the rule for showing, `"repeats": "every week on Tuesday, Friday"`: the words the
app's rows and its Repeat pill show.

A word whose value lode can't read, like `due:friday`, and a field name written a second time are
listed in the task's `problems`, each with the reason. `--problems` (`"problems": true`) finds those
tasks, and `lode summary` counts them. Until they are fixed, lode refuses to change the task's
status or fields, so a tick can't drop a repeat rule lode couldn't read. Setting the field fixes it:
lode writes the value at the first word with that name and takes out the others. Taking the field
out removes every word with its name. Each problem's `fixes` are changes to send as they are: one
that keeps the value lode reads from another word with that name, when there is one, and one that
takes the field out. A refused edit lists the same in its `fixes`, and the app offers them in the
task's menu and on the refusal. One fix is enough for each field, and every field named needs one.
Changing the task's words keeps its field words, and deleting
or moving it works as usual. `lode add` and `set-text` refuse to write such a word, and say to write
it inside inline code to keep it as text.

- `time:09:00` is the time of day a task is at; `time:09:00-10:15` is a span.
- `until:2027-03-01` is the last day a repeating task comes back.
- Several times a day are a daily (or coarser) rule with several times:

  ```markdown
  - [ ] Take the pills time:09:00,21:00 every:day scheduled:2026-12-09
  ```

  Ticking it leaves a done line for the time it was done at, `time:09:00`, and above it the
  task again with `next:21:00`, the time it is at now. Ticking that one moves the task to
  09:00 the next day.

lode follows these rules: `every:3-days`, `every:weekday`, `every:week-on-tuesday,friday`,
`every:2-weeks`, `every:month-on-the-last-friday`, `every:january-on-the-15th`, `every:year`,
each with or without `-when-done`. `lode repeat "every month on the 1st" --times 09:00` prints
the next days a rule lands on, or why lode can't follow it; with `--until 2027-03-01` it stops
there and says whether the repeat ends. `next` holds each as
`{"day": "2027-01-01", "time": "09:00"}`, with no `time` when the task has none.

## Links

A link is `[[target]]`, `[[target|shown text]]`, `[[target#Heading]]`, an embed `![[target]]`,
or a Markdown link `[text](path)`. lode reads `target` with case aside: first as a path from the
mine's top folder, with or without `.md` (`[[Projects/Assay Log]]`); then, when it starts with
`./` or `../`, as a path from the linking note's folder; then as a file name only one note or
attachment has (`[[Assay Log]]`). A Markdown link goes by a path only, percent-decoded:
`[the log](../Projects/Assay%20Log.md)`. `[[#Heading]]` is a heading in the same note.

An item's `parts` are its words as lode reads them, in order: words, inline code, tags, and
links, each `{"link": TARGET, "shown": WORDS}` into the mine or `{"url": URL, "shown": WORDS}` out
of it (`https:`, `mailto:`, and a bare `https://example.com`). They are left out when the words
are only words. The app draws a task from them, so a link out of the mine opens in the browser or
the mail app.

A name two or more files share leads to none of them until you write a path. `lode links
--ambiguous` lists those links, each with the note it is in and the files it could mean, and the
app lists them at the top of Notes as links to fix. A link never goes by a note's `aliases`,
which are a property like any other. `%%` is text: a task between two `%%` is a task, and
a line that holds only `%%` is no part of the task above it.
