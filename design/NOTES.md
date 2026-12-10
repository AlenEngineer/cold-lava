# lode desktop UI: design notes

Open `index.html` over HTTP (`python3 -m http.server` in this folder) and click through. The
dashed **Mockup states** pill (bottom right) is not part of the app: it switches to first run,
an empty folder, a refused tick, and the theme. Deep links for screenshots: `#view=notes`,
`#note=Inbox/Field%20Season.md`, `#mode=empty|firstrun`, `#theme=dark`, `#demo=tick|refuse|recurring|keys`.

Files: `index.html` (shell, icon sprite, first-run screen, key overlay), `styles.css` (tokens on
`:root`, dark under `prefers-color-scheme` and `[data-theme]`), `mockup.js` (views; the functions
named like the Tauri commands stand in for `invoke`), `sample-data.js` (31 `Note`s exactly as
`model.rs` serializes them, from `example-workspace/` with tasks added so 2026-12-09 has
overdue, today and upcoming work). `shots/` holds every view and state, light and dark, at
1280×800 and 900×700.

## Decisions

- **Three views, one shell.** A 216px sidebar (workspace, Agenda / Notes / Query with counts,
  "watching" status, shortcuts) collapses to a 56px icon rail under 980px; the agenda icon then
  carries a red dot while something is overdue.
- **Agenda rows are one line.** Checkbox · text (links clickable, `#tags` as chips, in place) ·
  note and section in a fixed 176px column · priority chevron · date in a fixed 124px mono
  column, so the columns line up across rows. A second line appears only when there is
  something to say: repeats, in progress, a custom field. Dates say only what the group
  doesn't: nothing in Today, "Fri 11" in Next 7 days, "Thu 12 Nov" when overdue (red, days late
  in the tooltip), a clock and "scheduled" when the date is ⏳ not 📅.
- **Ticking is honest about the file.** The box fills, the text strikes through, the row slides
  out after 0.4s, and the toast says what was written where: "wrote ✅ 2026-12-09 in
  Inbox/Field Season.md", with Undo (`u`). In a note's own view a ticked task stays, struck.
- **Refusals stay until dismissed and say that nothing was written.** "Changed since lode read
  it": the row re-renders as the note is now (the mock rewords the task, as Obsidian would) and
  flashes; the toast says "lode wrote nothing… tick it again if you still mean to". Recurring
  tasks have a dashed box and explain why lode won't tick them, with Open in Obsidian.
- **Notes is list + page.** The list is grouped by folder, shows tags as quiet text and open-task
  counts; j/k moves and the page follows. The page: title, path, Open in Obsidian / editor,
  properties table (tags first, as chips), tasks grouped under their headings, list items, and
  a side column with outline, links (unresolved ones italic, "no note yet") and backlinks. The
  side column drops under the tasks when the page is narrower than 700px (container query).
- **Query is builder → counts → table.** Presets ("Overdue", "Due this week", "#trip"…) for a
  first-time user; the builder maps one-to-one onto `Query`, and the live JSON line (with Copy)
  is the same query for the CLI. Counts: total with an open / in progress / done / cancelled
  bar and a due-date breakdown; by tag and by note as bars that filter when clicked. No results
  shows each condition as a chip to take off.
- **Calm palette.** Warm off-white / near-black neutrals, one copper accent (`--accent`) for
  today, selection and links; red only for overdue and danger; amber only for refusals.
- **Safe DOM.** Note text only through `textContent` / text nodes. No inline `<style>`,
  `<script>` or `style=""` (the app's CSP is `default-src 'self'`); widths of bars are set
  through `el.style.setProperty`, which CSP allows.

## Keyboard

| Keys | Does |
| --- | --- |
| `g a` / `g n` / `g q` | Agenda / Notes / Query (a hint card shows after `g`) |
| `/` | Search notes (from anywhere), or the query's text |
| `j` `k` (or arrows) | Next / previous row; in Notes, the page follows |
| `x` (or Space) | Tick / untick the selected task |
| `u` | Undo the last tick |
| `Enter` | Open the row's note; in Notes, step into its tasks (`Esc` steps out) |
| `o` / `e` | Open in Obsidian / in your editor |
| `?` | All keys |
| `Esc` | Close, leave a field (clears the search first), back to where a note was opened from |

## UX issues found and fixed

1. Rows were two lines each (note name under the text), half the agenda fit on screen: moved
   the note to its own column. Its width then varied per row (each row is its own grid) and the
   columns didn't line up: fixed widths.
2. "Today" repeated on every row of the Today group, and "· 27d" made overdue dates ragged:
   dates now say only what the group doesn't.
3. Tag counts in Query counted a note's tags once per item (Field Season's 6 tasks all counted
   as `#reading`): counts use the item's own tags, with "(no tag)".
4. Bar labels sat on top of their bars and became unreadable on short bars: label | bar | value.
5. A Kind column hidden with CSS left an empty strip in the table: it's left out unless kinds mix.
6. Native date inputs showed mm/dd/yyyy: plain mono fields that take `YYYY-MM-DD`, as the
   contract does.
7. A `null` rendered as text; legend swatches were invisible; "and 4 mores"; the back button
   was misaligned with the title; outline line numbers had no label; the dark overlay's scrim
   was too light; the mockup pill covered the header hints.
8. A prose-only note left a blank left column: it now says "No tasks in this note." The right
   pane was blank with no note selected: it says how to pick one.
9. At 900px the note header wrapped the path and squeezed the buttons: the header stacks when
   the page is narrow. The query builder took a full screen: 6-column grid, 3 rows.
10. The row's leave animation re-rendered on `onfinish`, which never fires in a window that
    isn't drawing: a timer now.

## What the contract lacks (for this UI)

- **Full-text search.** `notes(search)` matches paths, aliases and tags only. "olympus" finds
  nothing though *Loose thought* mentions Olympus Mons. People will expect the words inside notes.
- **Agenda in one call.** `Query` can't say "tasks with no date" (no "field absent") or
  "due *or* scheduled", so the client fetches all open tasks and buckets them. An `agenda`
  query (or `missing_fields`, and a date that means due ?? scheduled ?? start) would fix both.
- **Done-date ranges.** Metrics want "done this week": `Query` has `due_before/after` only;
  nothing filters `done` (or `created`) dates.
- **Counts.** Every count is computed client-side over the full result; there's no group-by.
  Fine at 31 notes, not at 5,000.
- **An item's links.** `Item.text` keeps `[[Mauna Loa]]` but resolution lives on
  `Note.links`, matched by line. The client must fetch the note to make a link in an agenda
  row clickable. `Item.links` (or `resolved` per link in the text) would save that.
- **Note title on an item.** Agenda and query rows show the note's title; the item has only
  `path` (the stem works, but a frontmatter title/alias wouldn't).
- **Section text.** `section` is an id; showing "Field Season · To do" needs the heading item.
- **Settings over the wire.** The UI needs `Settings.statuses` (names, `/` in progress,
  `-` cancelled) and `done_date` to draw boxes and say what a tick writes. No command returns
  them yet.
- **Backlink context.** `backlinks` gives the line number but not the line's text.
- **Recurring tasks** are `Refused`; the UI can only send people to Obsidian. Worth a story.
- **Folders and tags lists** for the query's dropdowns are derived from every note client-side;
  a `workspace/summary` (folders, tags with counts, totals) would be cheaper.
- **Refusal detail.** `EditError::Changed { what }` is a string; the UI wants the path and the
  item's new rev/text to re-render the row without a full refetch.
