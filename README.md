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
tasks = lode("query", "--tasks", "--open", "--due-before", sunday.isoformat())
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

Besides `toggle`, an edit can `set-status`, `set-field`, `set-text`, `cancel` or `delete` an
item, or `move` it with everything nested under it:

```json
{"op": "move", "to": {"path": "Projects/Trip.md", "at": {"at": "under", "item": "ITEM_ID"}}}
```

`at` is also `before`, `after`, `end`, or `in-section` with a `heading`. Each edit's result
holds an `undo`. `lode undo UNDO` puts every file back, and refuses when one changed since.

`lode add "Call Ana 📅 2026-12-24"` writes a new task at the end of today's inbox note. The
inbox is `inbox = "Inbox.md"` in a `.lode.toml` at the workspace root, or a note a day with
`inbox = "Journal/{date}.md"`. Without one, it is Obsidian's daily note when that core plugin is
set up, else `Inbox.md`. `--to PATH` and `--under ID` put the task elsewhere, and
`lode create` takes a whole `CreateRequest`.
