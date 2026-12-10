//! Recurring tasks, as the Tasks plugin repeats them: the rule a task is written with, and the
//! dates of its next occurrence.

use chrono::{Datelike, Days, Months, NaiveDate, Weekday};
use std::collections::BTreeMap;

/// How a task recurs: the Tasks plugin's rules that lode follows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Recurrence {
    step: Step,
    /// The next occurrence counts from the day the task is done, not from its dates.
    when_done: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Step {
    Days(u64),
    /// A day the month it lands in doesn't have (the 31st, February 29th) is that month's last.
    Months(u32),
    Weekday,
}

/// The dates an occurrence moves, in the order the Tasks plugin picks the one it counts from.
const DATES: [&str; 3] = ["due", "scheduled", "start"];

impl Recurrence {
    /// `every day`, `every 3 weeks`, `every weekday`, `every month when done`: every N days,
    /// weeks, months or years, or every weekday. `None` for any other rule.
    pub fn parse(rule: &str) -> Option<Recurrence> {
        let rule = rule.to_lowercase();
        let mut words: Vec<&str> = rule.split_whitespace().collect();
        let when_done = words.ends_with(&["when", "done"]);
        if when_done {
            words.truncate(words.len() - 2);
        }
        let step = match words[..] {
            ["every", "weekday"] => Step::Weekday,
            ["every", unit] => step(1, unit)?,
            ["every", n, unit] => step(n.parse().ok().filter(|&n| n > 0)?, unit)?,
            _ => return None,
        };
        Some(Recurrence { step, when_done })
    }

    /// The next occurrence's `due`, `scheduled` and `start`, for those of them `fields` holds.
    /// The first of them it holds lands where the rule says, counted from that date (from
    /// `today` when done), and the others keep their distance to it.
    pub fn next(
        self,
        fields: &BTreeMap<String, String>,
        today: NaiveDate,
    ) -> Result<Vec<(&'static str, NaiveDate)>, String> {
        let mut dates = Vec::new();
        for name in DATES {
            if let Some(value) = fields.get(name) {
                let day = NaiveDate::parse_from_str(value, "%Y-%m-%d")
                    .map_err(|_| format!("its {name} date {value:?} isn't a day"))?;
                dates.push((name, day));
            }
        }
        let Some(&(_, reference)) = dates.first() else {
            return Ok(dates);
        };
        let from = if self.when_done { today } else { reference };
        let past = || "its next occurrence is past the calendar's end".to_string();
        let shift = self.after(from).ok_or_else(past)? - reference;
        let moved = dates.iter().map(|&(name, day)| {
            let day = day.checked_add_signed(shift).ok_or_else(past)?;
            Ok((name, day))
        });
        moved.collect()
    }

    /// The first day after `from` the rule lands on.
    fn after(self, from: NaiveDate) -> Option<NaiveDate> {
        match self.step {
            Step::Days(n) => from.checked_add_days(Days::new(n)),
            Step::Months(n) => from.checked_add_months(Months::new(n)),
            Step::Weekday => from
                .iter_days()
                .skip(1)
                .find(|d| !matches!(d.weekday(), Weekday::Sat | Weekday::Sun)),
        }
    }
}

fn step(n: u32, unit: &str) -> Option<Step> {
    Some(match unit.strip_suffix('s').unwrap_or(unit) {
        "day" => Step::Days(n.into()),
        "week" => Step::Days(u64::from(n) * 7),
        "month" => Step::Months(n),
        "year" => Step::Months(n.checked_mul(12)?),
        _ => return None,
    })
}

/// The next `count` occurrences of a task repeating by `rule` with `times`, after `from`
/// (YYYY-MM-DD): each `YYYY-MM-DD`, or `YYYY-MM-DD HH:MM` when the task has times. `Err` says
/// why lode can't follow the rule. For a client to show before it writes a rule.
pub fn preview(
    rule: &str,
    times: &[crate::model::Slot],
    from: &str,
    count: usize,
) -> Result<Vec<String>, String> {
    let _ = (rule, times, from, count);
    Err("not built yet".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn day(s: &str) -> NaiveDate {
        NaiveDate::parse_from_str(s, "%Y-%m-%d").unwrap()
    }

    /// The next occurrence's dates, done on `today`, or `None` when lode can't follow the rule.
    fn next(
        rule: &str,
        dates: &[(&str, &str)],
        today: &str,
    ) -> Option<Vec<(&'static str, String)>> {
        let fields = dates
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect();
        let next = Recurrence::parse(rule)?.next(&fields, day(today)).unwrap();
        Some(next.into_iter().map(|(n, d)| (n, d.to_string())).collect())
    }

    #[test]
    fn the_next_occurrence_lands_where_the_rule_says() {
        let today = "2026-12-09";
        let cases = [
            (
                "every day",
                vec![("due", "2026-12-10")],
                vec![("due", "2026-12-11")],
            ),
            (
                "every 2 weeks",
                vec![("scheduled", "2026-12-10")],
                vec![("scheduled", "2026-12-24")],
            ),
            (
                "every month",
                vec![("start", "2027-01-29"), ("due", "2027-01-31")],
                vec![("due", "2027-02-28"), ("start", "2027-02-26")],
            ),
            (
                "every year",
                vec![("due", "2028-02-29")],
                vec![("due", "2029-02-28")],
            ),
            (
                "every weekday",
                vec![("due", "2026-12-11")],
                vec![("due", "2026-12-14")],
            ),
            (
                "Every week when done",
                vec![("due", "2026-12-01")],
                vec![("due", "2026-12-16")],
            ),
            ("every 3 days", vec![], vec![]),
        ];
        for (rule, dates, want) in cases {
            let want: Vec<(&str, String)> = want.into_iter().map(|(n, d)| (n, d.into())).collect();
            assert_eq!(next(rule, &dates, today), Some(want), "{rule}");
        }
        for rule in [
            "every week on Monday",
            "every 0 days",
            "every fortnight",
            "daily",
        ] {
            assert_eq!(Recurrence::parse(rule), None, "{rule}");
        }
    }
}
