//! The agenda: open tasks by the day they are planned for, counted and ordered the one way
//! every client shows them. The app's Agenda, its counts and the amane bar all read this.

use crate::fields;
use crate::history;
use crate::model::{Day, Item, ItemId, ItemKind, Query, RelPath};
use crate::query;
use crate::workspace::Workspace;
use serde::{Deserialize, Serialize};
use std::cmp::Ordering;
use std::collections::HashMap;

/// How many days a task can sit in the inbox with no date before the agenda asks for one.
pub const UNPLANNED_AFTER: u64 = 3;

/// Where a task falls by its planned day (`Item::day`), counted from today.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Group {
    /// Planned for a day before today.
    Overdue,
    Today,
    /// No date of any kind (start, scheduled, due), in the inbox `UNPLANNED_AFTER` days or more:
    /// written down to plan later, and not planned yet.
    Unplanned,
    /// Planned for one of the next 7 days.
    Week,
    Later,
    /// No planned day, and not `Unplanned`.
    Undated,
}

/// In the order they are shown.
pub const GROUPS: [Group; 6] = [
    Group::Overdue,
    Group::Today,
    Group::Unplanned,
    Group::Week,
    Group::Later,
    Group::Undated,
];

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Agenda {
    /// The day it was counted from.
    pub today: Day,
    /// How many days an undated inbox task waits before it is `Unplanned` (`UNPLANNED_AFTER`).
    pub unplanned_after: u64,
    /// Every group, in `GROUPS` order, empty ones too, each with its tasks in the order shown.
    pub groups: Vec<Grouped>,
    /// The tasks among `groups` that start after today (`query::starts`): they wait out of sight
    /// until asked for, and count only in `Tally::waiting`.
    #[serde(skip_serializing_if = "Vec::is_empty", default)]
    pub waiting: Vec<Waiting>,
    pub tally: Tally,
    /// Why some inbox tasks couldn't be dated, so stay under `Undated`: the history log can't be
    /// read.
    #[serde(skip_serializing_if = "Vec::is_empty", default)]
    pub problems: Vec<String>,
}

/// A task that starts after today, and the day it starts: its own `start:` or that of a task it is
/// under, whichever is later.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Waiting {
    pub id: ItemId,
    pub starts: Day,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Grouped {
    pub group: Group,
    pub items: Vec<Item>,
}

/// How many open tasks that have started fall in each group, how many those are, and how many
/// haven't started: every task the query finds, whatever its `limit`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Tally {
    pub overdue: usize,
    pub today: usize,
    pub unplanned: usize,
    pub week: usize,
    pub later: usize,
    pub undated: usize,
    pub open: usize,
    pub waiting: usize,
}

/// The open tasks `q` finds, grouped and ordered as of `today`. Whatever `q` says of `done` or
/// `kind`, only open tasks are in an agenda. Its `limit` keeps the first tasks in the agenda's
/// order; the tally still counts them all.
pub fn agenda(ws: &Workspace, q: &Query, today: Day) -> Agenda {
    let limit = q.limit;
    let q = Query {
        kind: Some(ItemKind::Task),
        done: Some(false),
        limit: None,
        ..q.clone()
    };
    let mut groups: Vec<Grouped> = GROUPS
        .iter()
        .map(|&group| Grouped {
            group,
            items: Vec::new(),
        })
        .collect();
    let mut tally = Tally::default();
    let mut waiting = Vec::new();
    let mut inbox = Inbox::new(ws, today);
    for item in query::run(ws, &q) {
        // Every item `query::run` finds is in one of the workspace's notes.
        let starts = ws
            .note(&item.path)
            .and_then(|note| query::starts(note, &item));
        let group = match by_day(&item, today) {
            // No date of any kind: no planned day, and no start of its own or above it.
            Group::Undated if starts.is_none() && inbox.unplanned(&item) => Group::Unplanned,
            group => group,
        };
        let starts = starts.filter(|starts| *starts > today);
        if let Some(starts) = starts {
            tally.waiting += 1;
            waiting.push(Waiting {
                id: item.id.clone(),
                starts,
            });
        } else {
            tally.open += 1;
            *match group {
                Group::Overdue => &mut tally.overdue,
                Group::Today => &mut tally.today,
                Group::Unplanned => &mut tally.unplanned,
                Group::Week => &mut tally.week,
                Group::Later => &mut tally.later,
                Group::Undated => &mut tally.undated,
            } += 1;
        }
        let at = GROUPS.iter().position(|g| *g == group);
        groups[at.unwrap_or(GROUPS.len() - 1)].items.push(item);
    }
    // In a group: tasks that have started before those that haven't, then by day (except
    // today's and the undated, which have one or none), then by priority. Stable, so tasks
    // alike stay in the order of their notes and lines.
    for grouped in &mut groups {
        let by_day = matches!(grouped.group, Group::Overdue | Group::Week | Group::Later);
        let key = |item: &Item| waiting.iter().any(|w| w.id == item.id);
        grouped.items.sort_by(|a, b| {
            let days = if by_day {
                a.day.cmp(&b.day)
            } else {
                Ordering::Equal
            };
            key(a).cmp(&key(b)).then(days).then(rank(a).cmp(&rank(b)))
        });
    }
    let mut left = limit.unwrap_or(usize::MAX);
    for grouped in &mut groups {
        grouped.items.truncate(left);
        left -= grouped.items.len();
    }
    let shown = |w: &Waiting| groups.iter().flat_map(|g| &g.items).any(|i| i.id == w.id);
    waiting.retain(shown);
    Agenda {
        today,
        unplanned_after: UNPLANNED_AFTER,
        groups,
        waiting,
        tally,
        problems: inbox.unread.into_iter().collect(),
    }
}

/// The group `item` falls in on `today` by its planned day alone: `Unplanned` is the loop's.
fn by_day(item: &Item, today: Day) -> Group {
    let Some(planned) = item.day.as_deref().and_then(Day::starting) else {
        return Group::Undated;
    };
    match (planned.date() - today.date()).num_days() {
        ..0 => Group::Overdue,
        0 => Group::Today,
        1..=7 => Group::Week,
        _ => Group::Later,
    }
}

/// What the agenda knows of the inbox, read once and only when a task might be `Unplanned`.
struct Inbox<'a> {
    ws: &'a Workspace,
    today: Day,
    /// The inbox's notes, with each daily note's day (`Settings::inbox_notes`).
    notes: Option<HashMap<RelPath, Option<Day>>>,
    /// The day each task was added, by the history (`history::added`).
    added: Option<HashMap<(RelPath, String), Day>>,
    /// Why the history couldn't be read, when it couldn't.
    unread: Option<String>,
}

impl<'a> Inbox<'a> {
    fn new(ws: &'a Workspace, today: Day) -> Self {
        Inbox {
            ws,
            today,
            notes: None,
            added: None,
            unread: None,
        }
    }

    /// Whether `item`, an open task with no date of any kind, has been in the inbox since
    /// `UNPLANNED_AFTER` days ago or before: since its `created` date, else its daily inbox
    /// note's day, else the day the history saw it added (`history::added`). A task none of
    /// them dates stays where it was.
    fn unplanned(&mut self, item: &Item) -> bool {
        let (ws, today) = (self.ws, self.today);
        let notes = self
            .notes
            .get_or_insert_with(|| ws.settings().inbox_notes(today));
        let Some(&note_day) = notes.get(&item.path) else {
            return false;
        };
        let created = item.fields.get(fields::CREATED);
        let since = created
            .and_then(|c| Day::starting(c))
            .or(note_day)
            .or_else(|| {
                let unread = &mut self.unread;
                let added = self.added.get_or_insert_with(|| {
                    history::added(ws).unwrap_or_else(|why| {
                        *unread = Some(format!("inbox tasks can't be dated by the history: {why}"));
                        HashMap::new()
                    })
                });
                added.get(&(item.path.clone(), item.text.clone())).copied()
            });
        let due = today.back(UNPLANNED_AFTER);
        matches!((since, due), (Some(since), Some(due)) if since <= due)
    }
}

/// Where a task sorts by its priority: highest first, and one without a priority between medium
/// and low.
pub fn rank(item: &Item) -> usize {
    let at = |p: &str| fields::PRIORITIES.iter().position(|name| *name == p);
    let medium = at("medium").unwrap_or(2);
    match item.fields.get(fields::PRIORITY).and_then(|p| at(p)) {
        Some(n) if n <= medium => n,
        Some(n) => n + 1,
        None => medium + 1,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn open_tasks_fall_in_their_groups_in_order_and_later_starts_wait() {
        let dir = crate::write::tests::mine("agenda");
        let tasks = [
            "- [ ] Old low due:2026-12-01 priority:low",
            "- [ ] Older due:2026-11-30",
            "- [ ] Today plain scheduled:2026-12-10",
            "- [ ] Today high scheduled:2026-12-10 priority:high",
            "- [ ] In a week due:2026-12-17",
            "- [ ] In eight days due:2026-12-18",
            "- [ ] Someday",
            "- [ ] Not yet start:2026-12-12 due:2026-12-13",
            "  - [ ] Its subtask",
            "  - [ ] Due before it due:2026-12-11",
            "- [x] Finished start:2026-12-20",
            "  - [ ] Left open",
            "- [x] Done done:2026-12-09 due:2026-12-01",
        ];
        fs::write(dir.join("n.md"), tasks.join("\n") + "\n").unwrap();
        let ws = Workspace::open(&dir).unwrap();
        let today = Day::parse("2026-12-10").unwrap();
        let agenda = agenda(&ws, &Query::default(), today);
        let shown = |agenda: &Agenda| -> Vec<(Group, Vec<String>)> {
            (agenda.groups.iter())
                .map(|g| (g.group, g.items.iter().map(|i| i.text.clone()).collect()))
                .collect()
        };
        assert_eq!(
            shown(&agenda),
            [
                (Group::Overdue, vec!["Older".into(), "Old low".into()]),
                (
                    Group::Today,
                    vec!["Today high".into(), "Today plain".into()]
                ),
                (Group::Unplanned, vec![]),
                (
                    Group::Week,
                    vec!["In a week".into(), "Due before it".into(), "Not yet".into()]
                ),
                (Group::Later, vec!["In eight days".into()]),
                (
                    Group::Undated,
                    vec!["Someday".into(), "Left open".into(), "Its subtask".into()]
                ),
            ]
        );
        // A subtask waits for its open parent's start, but not past a day of its own.
        let waits = |item: &Item, starts| Waiting {
            id: item.id.clone(),
            starts: Day::parse(starts).unwrap(),
        };
        let week = &agenda.groups[3].items;
        let subtask = &agenda.groups[5].items[2];
        assert_eq!(
            agenda.waiting,
            [
                waits(&week[2], "2026-12-12"),
                waits(subtask, "2026-12-12"),
                waits(&week[1], "2026-12-11"),
            ]
        );
        let started = Query {
            started: Some(today),
            ..Query::default()
        };
        let started = crate::query::run(&ws, &started);
        assert!(
            started.iter().all(|i| i.id != subtask.id),
            "nor has it started"
        );
        // So does a new one added under it, past its own start: what the app says before adding.
        let note = ws.note(&week[2].path).unwrap();
        let open = &week[2];
        let done = note.items.iter().find(|i| i.text == "Finished").unwrap();
        let cases = [
            (open, r#"{}"#, Some("2026-12-12")),
            (open, r#"{"scheduled":"2026-12-11"}"#, Some("2026-12-11")),
            (open, r#"{"due":"2026-12-11"}"#, Some("2026-12-11")),
            (open, r#"{"start":"2026-12-11"}"#, Some("2026-12-12")),
            (open, r#"{"start":"2026-12-14"}"#, None),
            (done, r#"{}"#, None),
        ];
        for (parent, when, waits) in cases {
            let new = serde_json::from_str(when).unwrap();
            assert_eq!(
                query::starts_under(note, parent, &new),
                waits.map(|day| Day::parse(day).unwrap()),
                "under {}: {when}",
                parent.text
            );
        }
        assert_eq!(
            agenda.tally,
            Tally {
                overdue: 2,
                today: 2,
                unplanned: 0,
                week: 1,
                later: 1,
                undated: 2,
                open: 8,
                waiting: 3,
            }
        );

        let first = Query {
            limit: Some(3),
            ..Query::default()
        };
        let first = super::agenda(&ws, &first, today);
        assert_eq!(
            shown(&first),
            [
                (Group::Overdue, vec!["Older".into(), "Old low".into()]),
                (Group::Today, vec!["Today high".into()]),
                (Group::Unplanned, vec![]),
                (Group::Week, vec![]),
                (Group::Later, vec![]),
                (Group::Undated, vec![]),
            ],
            "the first 3 in the agenda's order"
        );
        assert!(first.waiting.is_empty(), "only those shown wait");
        assert_eq!(first.tally, agenda.tally, "the tally counts them all");
    }

    #[test]
    fn inbox_tasks_with_no_date_for_three_days_are_unplanned() {
        // Each mine's settings and files, and the tasks the agenda calls unplanned on 2026-12-10.
        // A line of a history log: the note made, then `what` happened to the task `text`.
        let log = |at: &str, what: &str, text: &str| {
            let head = format!(r#"{{"at":"{at}","note":"k","source":"live","path":"Inbox.md""#);
            format!(
                "{head},\"what\":\"created\"}}\n{head},\"what\":\"{what}\",\"text\":\"{text}\"}}\n"
            )
        };
        let inbox = [
            "- [ ] Three days created:2026-12-07",
            "- [ ] Two days created:2026-12-08",
            "- [ ] Dated created:2026-12-01 due:2026-12-20",
            "- [ ] Started created:2026-12-01 start:2026-12-05",
            "  - [ ] Under a start created:2026-12-01",
            "- [ ] Logged",
            "- [ ] Logged late",
            "- [ ] Again",
            "- [ ] Taken back",
            "- [ ] Same second",
            "- [ ] Never seen",
        ];
        let added = |at, text| log(at, "task-added", text);
        let history = added("2026-12-01T12:00:00+00:00", "Logged")
            + &added("2026-12-09T12:00:00+00:00", "Logged late")
            + &added("2026-11-01T12:00:00+00:00", "Again")
            + &log("2026-11-02T12:00:00+00:00", "task-done", "Again")
            + &added("2026-12-09T12:00:00+00:00", "Again")
            // Ticked, then unticked: an untick logs nothing.
            + &added("2026-12-01T12:00:00+00:00", "Taken back")
            + &log("2026-12-02T12:00:00+00:00", "task-done", "Taken back")
            // Ticked and written again in one change.
            + &added("2026-11-01T12:00:00+00:00", "Same second")
            + &log("2026-12-01T12:00:00+00:00", "task-done", "Same second")
            + &added("2026-12-01T12:00:00+00:00", "Same second");
        // Another machine met "Logged" when the note synced to it, later.
        let synced = added("2026-12-09T12:00:00+00:00", "Logged");
        type Case<'a> = (&'a [(&'a str, &'a str)], &'a [&'a str]);
        let cases: [Case; 3] = [
            (
                &[
                    ("Inbox.md", &(inbox.join("\n") + "\n")),
                    ("Other.md", "- [ ] Elsewhere created:2026-12-01\n"),
                    (".lode/history/m.jsonl", &history),
                    (".lode/history/other.jsonl", &synced),
                ],
                &["Three days", "Logged", "Taken back", "Same second"],
            ),
            (
                &[
                    (".lode.toml", "format = 1\ninbox = \"Journal/{date}\"\n"),
                    ("Journal/2026-12-01.md", "- [ ] Old day\n"),
                    ("Journal/2026-12-09.md", "- [ ] Yesterday\n"),
                ],
                &["Old day"],
            ),
            (
                // Every day of a month names this note, so its name dates nothing.
                &[
                    (
                        ".lode.toml",
                        "format = 1\ninbox = \"Month/{date}\"\ndate = \"YYYY-MM\"\n",
                    ),
                    ("Month/2026-12.md", "- [ ] This month\n"),
                ],
                &[],
            ),
        ];
        let today = Day::parse("2026-12-10").unwrap();
        for (n, (files, unplanned)) in cases.into_iter().enumerate() {
            let mut ws = crate::write::tests::workspace(&format!("unplanned{n}"), files);
            // As the CLI reads the history from the logs, then as the app holds it, recording.
            for recording in [false, true] {
                if recording {
                    history::start(&mut ws);
                }
                let agenda = agenda(&ws, &Query::default(), today);
                let group = &agenda.groups[2];
                assert_eq!(group.group, Group::Unplanned);
                let texts: Vec<&str> = group.items.iter().map(|i| i.text.as_str()).collect();
                assert_eq!(texts, *unplanned, "{files:?}, recording: {recording}");
                assert_eq!(agenda.tally.unplanned, unplanned.len());
            }
        }
    }
}
