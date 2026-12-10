# tally

Your Markdown notes as data. Keep writing in Obsidian or your editor; tally reads the workspace
into tasks, headings and list items with stable ids, so scripts, the CLI and the desktop app can
query them and make small, safe edits like ticking a task.

```bash
tally query example-workspace '{"kind":"task","done":false}'
```

## Writing an extension

An extension is any program that runs `tally` and reads its JSON. `tally help` lists the
commands. Errors go to stderr with exit code 1; a refused edit prints its JSON and exits with 2.
This script, run in your notes folder, lists the open tasks due by Sunday and ticks the first:

```python
import datetime, json, subprocess

def tally(*args):  # a refused edit exits with 2 and still prints its JSON
    return json.loads(subprocess.run(["tally", *args], capture_output=True, text=True).stdout)

today = datetime.date.today()
sunday = today + datetime.timedelta(days=6 - today.weekday())
tasks = tally("query", "--tasks", "--open", "--due-before", sunday.isoformat())
for t in tasks:
    print(t["fields"]["due"], t["text"])
if tasks:
    t = tasks[0]
    change = {"path": t["path"], "item": t["id"], "rev": t["rev"], "change": {"op": "toggle"}}
    print(tally("edit", json.dumps(change)))
```

With the `rev`, tally refuses the edit if the task's line changed after the query.
`tally toggle ITEM_ID` does the same without that check. `tally watch` prints one JSON line per
change, for a program that keeps running. `tally summary` counts the notes, tasks and tags and
lists the folders and task statuses; `tally search TEXT` finds the lines of notes that hold
TEXT, case and accents aside.
