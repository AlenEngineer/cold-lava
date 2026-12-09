# tally

Your Markdown notes as data. Keep writing in Obsidian or your editor; tally reads the workspace
into tasks, headings and list items with stable ids, so scripts, the CLI and the desktop app can
query them and make small, safe edits like ticking a task.

```bash
tally query example-workspace '{"kind":"task","done":false}'
```
