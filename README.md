# lode

Your Markdown notes as data. Keep writing in Obsidian or your editor; lode reads the workspace
into tasks, headings and list items with stable ids, so scripts, the CLI and the desktop app can
query them and make small, safe edits like ticking a task.

```bash
lode query example-workspace '{"kind":"task","done":false}'
```

## Install

`./install.sh` builds a release and installs the `lode` CLI and the `lode-app` desktop app to
`~/.local/bin`, with a launcher entry. Run it again to update.

## Writing an extension

An extension is any program that runs `lode` and reads its JSON. `lode help` lists the
commands. Errors go to stderr with exit code 1; a refused edit prints its JSON and exits with 2.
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
    change = {"path": t["path"], "item": t["id"], "rev": t["rev"], "change": {"op": "toggle"}}
    print(lode("edit", json.dumps(change)))
```

With the `rev`, lode refuses the edit if the task's line changed after the query.
`lode toggle ITEM_ID` does the same without that check, and `lode cancel ITEM_ID` and
`lode delete ITEM_ID` cancel or take out an item that way. `lode watch` prints one JSON line
per change, for a program that keeps running. `lode summary` counts the notes, tasks and tags
and lists the folders and task statuses; `lode search TEXT` finds the lines of notes that hold
TEXT, case and accents aside.

An item matches a query when it meets every condition the query sets. A date condition names a
field and includes both end days, so `{"dates": {"due": {"after": "2026-12-01", "before":
"2026-12-31"}}}` finds the items due in December. Add `"missing": true` to let items with no
date in that field match too. Any field that holds a date works. The field `day` is the day a
task is planned for, which is its scheduled date, or its due date when it has none.
`"started": "2026-12-09"` keeps the tasks that have no start date or start by that day.
`"state"` is the kind of a task's status (`todo`, `in-progress`, `done`, `cancelled` or
`non-task`), and `"blocked": true` finds the tasks that wait, with `⛔ ID`, for an open task
marked `🆔 ID` in any note. On the command line, these are `--date due:2026-12-01..2026-12-31`
(either end may be left out), `--missing FIELD`, `--on DAY` for `--date day:DAY`,
`--started DAY`, `--state KIND`, and `--blocked` or `--unblocked`.

Besides `toggle`, an edit can `set-status`, `set-field`, `set-text`, `cancel` or `delete` an
item, or `move` it with everything nested under it:

```json
{"op": "move", "to": {"path": "Projects/Trip.md", "at": {"at": "under", "item": "ITEM_ID"}}}
```

`at` is also `before`, `after`, `end`, or `in-section` with a `heading`. Each edit's result
holds an `undo`. `lode undo UNDO` puts every file back, and refuses when one changed since.

`lode add "Call Ana 📅 2026-12-24"` writes a new task at the end of today's inbox note, with
`➕` and today's date when the Tasks plugin is set to date the tasks it adds. The
inbox is `inbox = "Inbox.md"` in a `.lode.toml` at the workspace root, or a note a day with
`inbox = "Journal/{date}.md"`. Without one, it is Obsidian's daily note when that core plugin is
set up, else `Inbox.md`. `--to PATH` and `--under ID` put the task elsewhere, and
`lode create` takes a whole `CreateRequest`.
