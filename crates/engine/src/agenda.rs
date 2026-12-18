//! The agenda: open tasks by the day they are planned for, counted and ordered the one way
//! every client shows them. The app's Agenda, its counts and the amane bar all read this.

use crate::fields;
use crate::model::{Day, Item, ItemId, ItemKind, Query};
use crate::query;
use crate::workspace::Workspace;
use serde::{Deserialize, Serialize};
use std::cmp::Ordering;

/// Where a task falls by its planned day (`Item::day`), counted from today.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Group {
    /// Planned for a day before today.
    Overdue,
    Today,
    /// Planned for one of the next 7 days.
    Week,
    Later,
    /// No planned day.
    Undated,
}

/// In the order they are shown.
pub const GROUPS: [Group; 5] = [
    Group::Overdue,
    Group::Today,
    Group::Week,
    Group::Later,
    Group::Undated,
];

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Agenda {
    /// The day it was counted from.
    pub today: Day,
    /// Every group, in `GROUPS` order, empty ones too, each with its tasks in the order shown.
    pub groups: Vec<Grouped>,
    /// The tasks among `groups` that start after today (`query::starts`): they wait out of sight
    /// until asked for, and count only in `Tally::waiting`.
    #[serde(skip_serializing_if = "Vec::is_empty", default)]
    pub waiting: Vec<Waiting>,
    pub tally: Tally,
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
    for item in query::run(ws, &q) {
        let group = group(&item, today);
        // Every item `query::run` finds is in one of the workspace's notes.
        let starts = ws
            .note(&item.path)
            .and_then(|note| query::starts(note, &item))
            .filter(|starts| *starts > today);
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
        groups,
        waiting,
        tally,
    }
}

/// The group `item` falls in on `today`.
pub fn group(item: &Item, today: Day) -> Group {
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
                (Group::Week, vec!["In a week".into(), "Not yet".into()]),
                (Group::Later, vec!["In eight days".into()]),
                (Group::Undated, vec!["Someday".into()]),
            ]
        );
        let not_yet = &agenda.groups[2].items[1];
        assert_eq!(
            agenda.waiting,
            [Waiting {
                id: not_yet.id.clone(),
                starts: Day::parse("2026-12-12").unwrap()
            }]
        );
        assert_eq!(
            agenda.tally,
            Tally {
                overdue: 2,
                today: 2,
                week: 1,
                later: 1,
                undated: 1,
                open: 7,
                waiting: 1,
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
    fn subtasks_inherit_an_ancestors_future_start_date() {
        let dir = crate::write::tests::mine("agenda-inherit-start");
        std::fs::write(
            dir.join("n.md"),
            "- [ ] Parent start:2026-12-21\n  - [ ] Child\n    - [ ] Grandchild\n- [ ] Active\n",
        )
        .unwrap();
        let ws = Workspace::open(&dir).unwrap();
        let before = Day::parse("2026-12-16").unwrap();
        let ag = super::agenda(&ws, &Query::default(), before);
        assert_eq!(ag.tally.open, 1);
        assert_eq!(ag.tally.waiting, 3);
        let on = Day::parse("2026-12-21").unwrap();
        assert!(
            ag.waiting.iter().all(|w| w.starts == on),
            "they wait for the parent"
        );
        let started = crate::query::run(
            &ws,
            &Query {
                started: Some(before),
                ..Query::default()
            },
        );
        assert_eq!(started.len(), 1);
        assert_eq!(started[0].text, "Active");

        let ag_on = super::agenda(&ws, &Query::default(), on);
        assert_eq!(ag_on.tally.open, 4);
        assert_eq!(ag_on.tally.waiting, 0);
    }
}
