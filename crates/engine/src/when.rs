//! When a task happens, as one value: its days, its times and how it repeats. A client edits
//! it (the app's picker does); this module reads it from a task's fields, words its rule for a
//! person, and says what saving it writes.

use crate::model::{EditError, Item, ItemKind, Slot};
use crate::recur::Recurrence;
use crate::{edit, fields};
use serde::{Deserialize, Serialize};

/// When a task happens. Days are YYYY-MM-DD; `when_done` and `until` count only with a `rule`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct When {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub due: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub scheduled: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub start: Option<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub times: Vec<Slot>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rule: Option<Rule>,
    /// The next occurrence counts from the day the task is done, not from its dates.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub when_done: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub until: Option<String>,
    /// How it repeats, worded for showing: `every week on Monday when done`. Filled in by lode;
    /// what a client sends here is not read.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub repeats: Option<String>,
}

/// How a task repeats: in parts a client can offer as choices, or, for a rule those parts can't
/// say, as written.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Rule {
    Built {
        unit: Unit,
        every: u32,
        /// A weekly rule's weekdays, 0 for Monday; none means its date's own.
        #[serde(default)]
        days: Vec<u8>,
        /// A monthly rule's day; none means its date's own.
        #[serde(default)]
        on: Option<MonthOn>,
        /// The rule worded for showing: `every 2 weeks on Monday, Thursday`. Filled in by lode;
        /// what a client sends here is not read.
        #[serde(default)]
        text: String,
    },
    Written {
        text: String,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Unit {
    Day,
    Weekday,
    Week,
    Month,
    Year,
}

/// The day of the month a monthly rule falls on.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum MonthOn {
    /// The nth, 1 to 31.
    Day { day: u32 },
    /// The nth of a weekday (0 for Monday), 1 to 5, or -1 for the last.
    Nth { nth: i32, weekday: u8 },
}

const WEEKDAYS: [&str; 7] = [
    "Monday",
    "Tuesday",
    "Wednesday",
    "Thursday",
    "Friday",
    "Saturday",
    "Sunday",
];

impl Rule {
    /// A rule as written in a task's field, and whether it counts from the day it's done.
    /// `None` for no rule.
    pub fn read(value: &str) -> (Option<Rule>, bool) {
        let words = value.split_whitespace().collect::<Vec<_>>().join(" ");
        let when_done = words.to_lowercase().ends_with(" when done");
        let text = match when_done {
            true => &words[..words.len() - " when done".len()],
            false => &words,
        };
        if text.is_empty() {
            return (None, false);
        }
        let built = Recurrence::parse(text).ok().and_then(|rule| {
            let shapes = rule.shapes();
            let worded = |shape: &&Rule| shape.text().eq_ignore_ascii_case(text);
            let pick = shapes.iter().find(worded).or(shapes.first());
            pick.cloned()
        });
        let rule = built.unwrap_or_else(|| Rule::Written { text: text.into() });
        (Some(rule.worded()), when_done)
    }

    /// A built rule from its parts, its text filled in.
    pub(crate) fn built(unit: Unit, every: u32, days: Vec<u8>, on: Option<MonthOn>) -> Rule {
        Rule::Built {
            unit,
            every,
            days,
            on,
            text: String::new(),
        }
        .worded()
    }

    /// As a person reads it, and as `lode repeat` takes it: `every 2 weeks on Monday, Thursday`.
    pub fn text(&self) -> String {
        let Rule::Built {
            unit,
            every,
            days,
            on,
            ..
        } = self
        else {
            let Rule::Written { text } = self else {
                return String::new();
            };
            return text.clone();
        };
        let name = match unit {
            Unit::Weekday => return "every weekday".into(),
            Unit::Day => "day",
            Unit::Week => "week",
            Unit::Month => "month",
            Unit::Year => "year",
        };
        let every = match every {
            1 => format!("every {name}"),
            n => format!("every {n} {name}s"),
        };
        let weekday = |d: &u8| WEEKDAYS.get(usize::from(*d)).copied().unwrap_or("?");
        match (unit, on) {
            (Unit::Week, _) if !days.is_empty() => {
                let days: Vec<&str> = days.iter().map(weekday).collect();
                format!("{every} on {}", days.join(", "))
            }
            (Unit::Month, Some(MonthOn::Day { day })) => {
                format!("{every} on the {}", ordinal(*day))
            }
            (Unit::Month, Some(MonthOn::Nth { nth, weekday: d })) => {
                let nth = match nth {
                    -1 => "last".to_string(),
                    n => ordinal(n.unsigned_abs()),
                };
                format!("{every} on the {nth} {}", weekday(d))
            }
            _ => every,
        }
    }

    /// With its text filled in from its parts.
    fn worded(self) -> Rule {
        let text = self.text();
        match self {
            Rule::Built {
                unit,
                every,
                days,
                on,
                ..
            } => Rule::Built {
                unit,
                every,
                days,
                on,
                text,
            },
            written => written,
        }
    }
}

fn ordinal(n: u32) -> String {
    let teen = (11..=13).contains(&(n % 100));
    let end = match n % 10 {
        1 if !teen => "st",
        2 if !teen => "nd",
        3 if !teen => "rd",
        _ => "th",
    };
    format!("{n}{end}")
}

impl When {
    /// When `item` happens, as its fields say; `None` for an item that isn't a task or a task
    /// with no day, time or repeat.
    pub fn of(item: &Item) -> Option<When> {
        if item.kind != ItemKind::Task {
            return None;
        }
        let day = |name: &str| item.fields.get(name).cloned();
        let (rule, when_done) =
            (item.fields.get(fields::EVERY)).map_or((None, false), |value| Rule::read(value));
        let when = When {
            due: day(fields::DUE),
            scheduled: day(fields::SCHEDULED),
            start: day(fields::START),
            times: item.times.clone(),
            rule,
            when_done,
            until: day(fields::UNTIL),
            repeats: None,
        };
        (when != When::default()).then(|| when.worded())
    }

    /// With its rule's text and `repeats` filled in.
    fn worded(mut self) -> When {
        self.rule = self.rule.map(Rule::worded);
        self.repeats = self.rule.as_ref().map(|r| match self.when_done {
            true => format!("{} when done", r.text()),
            false => r.text(),
        });
        self
    }

    /// Every field it writes, with its value or `None` for none, in the order they are written:
    /// a new field goes at the end of the line, so a task's times and how it repeats come before
    /// its days. Of a worded When, whose `repeats` is its `every` field.
    fn fields(&self) -> [(&'static str, Option<String>); 6] {
        let times: Vec<String> = self.times.iter().map(Slot::to_string).collect();
        [
            (fields::TIME, (!times.is_empty()).then(|| times.join(","))),
            (fields::EVERY, self.repeats.clone()),
            (fields::UNTIL, self.rule.as_ref().and(self.until.clone())),
            (fields::START, self.start.clone()),
            (fields::SCHEDULED, self.scheduled.clone()),
            (fields::DUE, self.due.clone()),
        ]
    }
}

/// One field saving a When changes.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FieldChange {
    pub name: String,
    /// `None` takes the field out.
    pub value: Option<String>,
    pub was: Option<String>,
}

/// What saving a When over a task's, or onto a new task, writes.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Writes {
    /// The When saved, its rule's text and `repeats` filled in.
    pub when: When,
    /// Each field whose text changes, in the order to send them as `set-field` changes: one that
    /// fixes a field lode can't trust goes first, since until then lode refuses the others.
    pub changes: Vec<FieldChange>,
    /// The fields as the line will hold them, and those it takes out as it held them.
    pub set: Vec<String>,
    pub out: Vec<String>,
}

/// What saving `now` writes to `item`, or to a new task when `None`; refused, as the edit that
/// saves it would be, when a field it changes holds what lode doesn't write there (a day that
/// isn't one, a rule lode can't follow).
pub fn writes(item: Option<&Item>, now: When) -> Result<Writes, EditError> {
    let now = now.worded();
    let was = item.and_then(When::of).unwrap_or_default().fields();
    let mut changes: Vec<FieldChange> = (now.fields().into_iter().zip(was))
        .filter(|((_, value), (_, was))| value != was)
        .map(|((name, value), (_, was))| FieldChange {
            name: name.into(),
            value,
            was,
        })
        .collect();
    changes.sort_by_key(|change| !item.is_some_and(|item| edit::fixes(item, &change.name)));
    let word = |name: &str, value: &str| match fields::write(name, value) {
        Ok(value) => Ok(value.word),
        Err(why) => Err(EditError::Refused { why }),
    };
    let (mut set, mut out) = (Vec::new(), Vec::new());
    for change in &changes {
        match (&change.value, &change.was) {
            (Some(value), _) => set.push(word(&change.name, value)?),
            (None, Some(was)) => out.push(word(&change.name, was)?),
            (None, None) => {}
        }
    }
    Ok(Writes {
        set,
        out,
        when: now,
        changes,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::workspace::Workspace;
    use std::fs;

    #[test]
    fn rules_read_into_parts_when_they_can_and_as_written_when_not() {
        let built = |text: &str| match Rule::read(text) {
            (Some(Rule::Built { text, .. }), done) => Some((text, done)),
            _ => None,
        };
        let cases = [
            (
                "every week on monday and thursday",
                Some("every week on Monday, Thursday"),
            ),
            ("every weekday", Some("every weekday")),
            ("every 12 months", Some("every 12 months")),
            ("every year", Some("every year")),
            ("every Sunday", Some("every week on Sunday")),
            (
                "every month on the last friday",
                Some("every month on the last Friday"),
            ),
            (
                "every 2 months on the 13th",
                Some("every 2 months on the 13th"),
            ),
            ("every January on the 15th", None),
            ("every month on the 1st and 15th", None),
            ("every fortnight", None),
        ];
        for (text, worded) in cases {
            let got = built(text).map(|(text, _)| text);
            assert_eq!(got.as_deref(), worded, "{text}");
        }
        assert_eq!(
            Rule::read("every day  when done"),
            (Some(Rule::built(Unit::Day, 1, vec![], None)), true)
        );
        assert_eq!(
            Rule::read("every fortnight when done"),
            (
                Some(Rule::Written {
                    text: "every fortnight".into()
                }),
                true
            )
        );
    }

    #[test]
    fn saving_writes_only_what_changed_in_the_tasks_field_and_order() {
        let dir = crate::write::tests::mine("when-writes");
        let lines = "- [ ] Water the plants every:week due:2026-12-10\n- [ ] Pack due:friday\n";
        fs::write(dir.join("n.md"), lines).unwrap();
        let ws = Workspace::open(&dir).unwrap();
        let (item, pack) = match &ws.notes().next().unwrap().items[..] {
            [item, pack] => (item, pack),
            items => panic!("{items:?}"),
        };
        let was = item.when.clone().unwrap();
        assert_eq!(was.rule, Some(Rule::built(Unit::Week, 1, vec![], None)));
        assert_eq!(was.repeats.as_deref(), Some("every week"));

        let now = When {
            due: None,
            scheduled: Some("2026-12-11".into()),
            rule: Some(Rule::built(Unit::Week, 2, vec![0, 3], None)),
            times: vec![Slot {
                start: "09:00".into(),
                end: None,
            }],
            ..was.clone()
        };
        let w = writes(Some(item), now).unwrap();
        let worded = w.when.repeats.as_deref();
        assert_eq!(worded, Some("every 2 weeks on Monday, Thursday"));
        let names: Vec<&str> = w.changes.iter().map(|c| c.name.as_str()).collect();
        assert_eq!(names, ["time", "every", "scheduled", "due"]);
        assert_eq!(
            w.set,
            [
                "time:09:00",
                "every:2-weeks-on-monday,thursday",
                "scheduled:2026-12-11"
            ]
        );
        assert_eq!(w.out, ["due:2026-12-10"]);

        let fixing = When {
            due: Some("2026-12-12".into()),
            scheduled: Some("2026-12-11".into()),
            ..When::default()
        };
        let names: Vec<String> = (writes(Some(pack), fixing).unwrap().changes.into_iter())
            .map(|c| c.name)
            .collect();
        assert_eq!(
            names,
            ["due", "scheduled"],
            "the field lode can't trust is fixed first, or lode refuses the rest"
        );

        let new = writes(None, was.clone()).unwrap();
        assert_eq!(new.set, ["every:week", "due:2026-12-10"]);
        assert!(writes(Some(item), was.clone()).unwrap().changes.is_empty());

        let rule = |unit, every, days: Vec<u8>, on| Some(Rule::built(unit, every, days, on));
        let refused = [
            When {
                due: Some("tomorrow".into()),
                ..was.clone()
            },
            When {
                due: Some("2026-12-10\n- [ ] a task of its own".into()),
                ..was.clone()
            },
            When {
                until: Some("soon".into()),
                ..was.clone()
            },
            When {
                rule: rule(Unit::Week, 0, vec![], None),
                ..was.clone()
            },
            When {
                rule: rule(Unit::Week, 1, vec![9], None),
                ..was.clone()
            },
            When {
                rule: rule(Unit::Month, 1, vec![], Some(MonthOn::Day { day: 40 })),
                ..was.clone()
            },
            When {
                rule: rule(
                    Unit::Month,
                    1,
                    vec![],
                    Some(MonthOn::Nth { nth: 7, weekday: 0 }),
                ),
                ..was.clone()
            },
        ];
        for now in refused {
            let w = writes(Some(item), now.clone());
            assert!(
                matches!(w, Err(EditError::Refused { .. })),
                "{now:?}: {w:?}"
            );
        }
    }
}
