//! The agenda: open tasks by the day they are planned for, counted and ordered the one way
//! every client shows them. The app's Agenda, its counts and the amane bar all read this.

use crate::fields;
use crate::model::{Item, ItemId, ItemKind, Query};
use crate::query;
use crate::workspace::Workspace;
use chrono::NaiveDate;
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
    /// The day it was counted from, YYYY-MM-DD.
    pub today: String,
    /// Every group, in `GROUPS` order, empty ones too, each with its tasks in the order shown.
    pub groups: Vec<Grouped>,
    /// The tasks among `groups` that start after today (`🛫`): they wait out of sight until
    /// asked for, and count only in `Tally::waiting`.
    #[serde(skip_serializing_if = "Vec::is_empty", default)]
    pub waiting: Vec<ItemId>,
    pub tally: Tally,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Grouped {
    pub group: Group,
    pub items: Vec<Item>,
}

/// How many open tasks that have started fall in each group, how many those are, and how many
/// haven't started.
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

/// The open tasks `q` finds, grouped and ordered as of `today` (YYYY-MM-DD). Whatever `q` says
/// of `done` or `kind`, only open tasks are in an agenda.
pub fn agenda(ws: &Workspace, q: &Query, today: &str) -> Result<Agenda, String> {
    let day = NaiveDate::parse_from_str(today, "%Y-%m-%d")
        .map_err(|_| format!("{today:?} isn't a day, YYYY-MM-DD"))?;
    let q = Query {
        kind: Some(ItemKind::Task),
        done: Some(false),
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
        let group = group(&item, day);
        if query::started(&item, today) {
            tally.open += 1;
            *match group {
                Group::Overdue => &mut tally.overdue,
                Group::Today => &mut tally.today,
                Group::Week => &mut tally.week,
                Group::Later => &mut tally.later,
                Group::Undated => &mut tally.undated,
            } += 1;
        } else {
            tally.waiting += 1;
            waiting.push(item.id.clone());
        }
        let at = GROUPS.iter().position(|g| *g == group);
        groups[at.unwrap_or(GROUPS.len() - 1)].items.push(item);
    }
    // In a group: tasks that have started before those that haven't, those free to do before
    // the blocked, then by day (except today's and the undated, which have one or none), then
    // by priority. Stable, so tasks alike stay in the order of their notes and lines.
    for grouped in &mut groups {
        let by_day = matches!(grouped.group, Group::Overdue | Group::Week | Group::Later);
        let key = |item: &Item| (waiting.contains(&item.id), item.blocked);
        grouped.items.sort_by(|a, b| {
            let days = if by_day {
                a.day.cmp(&b.day)
            } else {
                Ordering::Equal
            };
            key(a).cmp(&key(b)).then(days).then(rank(a).cmp(&rank(b)))
        });
    }
    Ok(Agenda {
        today: today.to_string(),
        groups,
        waiting,
        tally,
    })
}

/// The group `item` falls in on `today`.
pub fn group(item: &Item, today: NaiveDate) -> Group {
    let planned = (item.day.as_deref())
        .and_then(query::date)
        .and_then(|day| NaiveDate::parse_from_str(day, "%Y-%m-%d").ok());
    let Some(planned) = planned else {
        return Group::Undated;
    };
    match (planned - today).num_days() {
        ..0 => Group::Overdue,
        0 => Group::Today,
        1..=7 => Group::Week,
        _ => Group::Later,
    }
}

/// Where a task sorts by its priority, as the Tasks plugin sorts them: highest first, and one
/// without a priority between medium and low.
pub fn rank(item: &Item) -> usize {
    let at = |p: &str| fields::PRIORITIES.iter().position(|(name, _)| *name == p);
    let medium = at("medium").unwrap_or(2);
    match item.fields.get("priority").and_then(|p| at(p)) {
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
        let dir = crate::write::tests::folder("agenda");
        let tasks = [
            "- [ ] Old low 📅 2026-12-01 🔽",
            "- [ ] Older 📅 2026-11-30",
            "- [ ] Today plain ⏳ 2026-12-10",
            "- [ ] Today high ⏳ 2026-12-10 ⏫",
            "- [ ] In a week 📅 2026-12-17",
            "- [ ] In eight days 📅 2026-12-18",
            "- [ ] Someday",
            "- [ ] Not yet 🛫 2026-12-12 📅 2026-12-13",
            "- [x] Done ✅ 2026-12-09 📅 2026-12-01",
        ];
        fs::write(dir.join("n.md"), tasks.join("\n") + "\n").unwrap();
        let ws = Workspace::open(&dir).unwrap();
        let agenda = agenda(&ws, &Query::default(), "2026-12-10").unwrap();
        let shown: Vec<(Group, Vec<&str>)> = (agenda.groups.iter())
            .map(|g| (g.group, g.items.iter().map(|i| i.text.as_str()).collect()))
            .collect();
        assert_eq!(
            shown,
            [
                (Group::Overdue, vec!["Older", "Old low"]),
                (Group::Today, vec!["Today high", "Today plain"]),
                (Group::Week, vec!["In a week", "Not yet"]),
                (Group::Later, vec!["In eight days"]),
                (Group::Undated, vec!["Someday"]),
            ]
        );
        let not_yet = &agenda.groups[2].items[1];
        assert_eq!(agenda.waiting, std::slice::from_ref(&not_yet.id));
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
    }
}
