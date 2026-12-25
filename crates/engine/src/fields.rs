//! A mine's task fields (docs/mine.md): `name:value` words on a task's first line. Reading a task
//! and editing one both go by this table and this word rule, so a field and its value are known
//! in one place.

use crate::model::{Change, Day, FieldProblem, Slot};
use crate::parse::HIDDEN;
use crate::recur::Recurrence;
use std::collections::BTreeMap;
use std::ops::Range;

pub const DUE: &str = "due";
pub const SCHEDULED: &str = "scheduled";
pub const START: &str = "start";
pub const CREATED: &str = "created";
pub const DONE: &str = "done";
pub const CANCELLED: &str = "cancelled";
pub const PRIORITY: &str = "priority";
/// How a task repeats.
pub const EVERY: &str = "every";
/// The last day a repeating task comes back.
pub const UNTIL: &str = "until";
/// The times of day a task is at. A repeating task with several recurs at each of them.
pub const TIME: &str = "time";
/// Which of its times a task with several is at now, when it isn't the first.
pub const NEXT: &str = "next";

/// What a field's value is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// `YYYY-MM-DD`.
    Day,
    /// One of `PRIORITIES`.
    Priority,
    /// A repeat rule lode follows, as its word writes it: no leading `every`, lowercase, `-` for
    /// each space and nothing after a comma, `week-on-tuesday,friday`. `Item::fields` holds it
    /// as `lode repeat` takes it: `every week on tuesday, friday`.
    Rule,
    /// Times of day, `09:00` or a span `09:00-10:15`, several joined by `,`.
    Times,
    /// One of a task's times.
    Time,
}

/// Every field a task can have. A `name:value` word with any other name is text.
pub const FIELDS: [(&str, Kind); 11] = [
    (DUE, Kind::Day),
    (SCHEDULED, Kind::Day),
    (START, Kind::Day),
    (CREATED, Kind::Day),
    (DONE, Kind::Day),
    (CANCELLED, Kind::Day),
    (PRIORITY, Kind::Priority),
    (EVERY, Kind::Rule),
    (UNTIL, Kind::Day),
    (TIME, Kind::Times),
    (NEXT, Kind::Time),
];

/// The values of `priority`, highest first.
pub const PRIORITIES: [&str; 5] = ["highest", "high", "medium", "low", "lowest"];

/// The field called `name`, as the table names it, with what it holds; `None` when no field is.
pub fn field(name: &str) -> Option<(&'static str, Kind)> {
    FIELDS.iter().find(|(n, _)| *n == name).copied()
}

/// Why lode doesn't write a field called `name`.
pub fn unknown(name: &str) -> String {
    let names: Vec<&str> = FIELDS.iter().map(|(name, _)| *name).collect();
    format!(
        "a task's fields are {}: {name:?} isn't one",
        names.join(", ")
    )
}

/// A field as `write` makes it: the word the line holds, `name:value`, and the value
/// `Item::fields` holds.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Value {
    pub word: String,
    pub held: String,
}

impl Kind {
    /// What the value of a word of field `name` holds, as `Item::fields` holds it, or why lode
    /// can't read it.
    pub fn read(self, name: &str, word: &str) -> Result<String, String> {
        let as_written = || word.to_string();
        match self {
            Kind::Day => Day::parse(word)
                .map(|_| as_written())
                .map_err(|_| format!("{name} is a day, YYYY-MM-DD, and {word:?} isn't one")),
            Kind::Priority if PRIORITIES.contains(&word) => Ok(as_written()),
            Kind::Priority => Err(format!("{name} is highest, high, medium, low or lowest")),
            Kind::Rule => {
                let rule = format!("every {}", word.replace('-', " ").replace(',', ", "));
                match Recurrence::parse(&rule) {
                    Ok(_) => Ok(rule),
                    Err(why) => Err(format!("lode can't follow the repeat rule {rule:?}: {why}")),
                }
            }
            Kind::Times => Slot::list(word).map(|_| as_written()).ok_or_else(|| {
                format!(
                    "{name} is a time of day like 09:00, a span like 09:00-10:15, or several \
                     joined by commas"
                )
            }),
            Kind::Time => match Slot::list(word).as_deref() {
                Some([_]) => Ok(as_written()),
                _ => Err(format!("{name} is one of the task's times, like 21:00")),
            },
        }
    }
}

/// `value`, as a client gives it, as field `name` writes and holds it; why not when lode can't
/// write it there. A rule is given as `lode repeat` takes it, times with or without spaces.
pub fn write(name: &str, value: &str) -> Result<Value, String> {
    let (name, kind) = field(name).ok_or_else(|| unknown(name))?;
    let value = match kind {
        Kind::Rule => rule(value)
            .map_err(|why| format!("lode can't follow the repeat rule {value:?}: {why}"))?,
        Kind::Times | Kind::Time => match Slot::list(value) {
            Some(slots) => slots
                .iter()
                .map(Slot::to_string)
                .collect::<Vec<_>>()
                .join(","),
            None => value.to_string(),
        },
        Kind::Day | Kind::Priority => value.to_string(),
    };
    let held = kind.read(name, &value)?;
    Ok(Value {
        word: format!("{name}:{value}"),
        held,
    })
}

/// A rule as `lode repeat` takes it (`every week on Tuesday, Friday`) as its word writes it
/// (`week-on-tuesday,friday`), or why lode can't follow it.
fn rule(rule: &str) -> Result<String, String> {
    let rule = rule.to_lowercase().replace(',', " , ");
    let words: Vec<&str> = rule.split_whitespace().collect();
    let rule = words.join(" ");
    Recurrence::parse(&rule)?;
    // A rule lode follows starts with `every`, has no `-`, and has a word on each side of a comma.
    let rest = rule.strip_prefix("every ").unwrap_or(&rule);
    Ok(rest.replace(" , ", ",").replace(' ', "-"))
}

/// A `name:value` word on a task's first line whose name is a field's.
pub(crate) struct Word {
    pub name: &'static str,
    /// From its name to the end of its value.
    pub at: Range<usize>,
    pub outcome: Outcome,
}

/// What a field word is to lode: the field the task holds, or text and why.
pub(crate) enum Outcome {
    /// The first word with its name whose value lode reads.
    Held,
    /// A value lode can't read, for this reason.
    Unreadable(String),
    /// A value lode reads, after a word that holds the field.
    Repeated,
}

impl Word {
    pub fn held(&self) -> bool {
        matches!(self.outcome, Outcome::Held)
    }

    /// What the task lists for this word when it doesn't hold the field. `line` is the text its
    /// place counts in, and `held` the fields the task holds.
    pub fn problem(&self, line: &str, held: &BTreeMap<String, String>) -> Option<FieldProblem> {
        let why = match &self.outcome {
            Outcome::Held => return None,
            Outcome::Unreadable(why) => why.clone(),
            Outcome::Repeated => format!("{} is written more than once", self.name),
        };
        let set = |value| Change::SetField {
            name: self.name.to_string(),
            value,
        };
        let keep = held.get(self.name).map(|value| set(Some(value.clone())));
        Some(FieldProblem {
            field: self.name.to_string(),
            word: line[self.at.clone()].to_string(),
            why,
            fixes: keep.into_iter().chain([set(None)]).collect(),
        })
    }
}

/// The fields a task's first line holds, and each field word on it, in the order written. `line`
/// is that line from after the checkbox to before a block id, with `HIDDEN` for each byte of a
/// link, code, math or HTML, so a word there is never a field. The words' places count from
/// `from`, where `line` starts.
pub(crate) fn words(line: &str, from: usize) -> (BTreeMap<String, String>, Vec<Word>) {
    let mut held = BTreeMap::new();
    let mut words = Vec::new();
    let mut at = from;
    for word in line.split([' ', '\t']) {
        let range = at..at + word.len();
        at = range.end + 1;
        let Some((name, value)) = word.split_once(':') else {
            continue;
        };
        let Some((name, kind)) = field(name) else {
            continue;
        };
        if value.is_empty() || word.contains(HIDDEN) {
            continue;
        }
        let outcome = match kind.read(name, value) {
            Err(why) => Outcome::Unreadable(why),
            Ok(_) if held.contains_key(name) => Outcome::Repeated,
            Ok(value) => {
                held.insert(name.to_string(), value);
                Outcome::Held
            }
        };
        words.push(Word {
            name,
            at: range,
            outcome,
        });
    }
    (held, words)
}
