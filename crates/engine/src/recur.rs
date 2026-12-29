//! Repeating tasks. A task repeats by its `every` rule (`every:week-on-monday`), whose
//! grammar is in docs/mine.md; `time:09:00,21:00` makes it recur at several times a day,
//! and `until:2027-03-01` ends it. Completing a task and previewing a rule both step through
//! `Occurrence::next`.

use crate::fields;
use crate::model::{Day, Slot};
use crate::when::{MonthOn, Rule, Unit};
use chrono::{Datelike, Days, Month, Months, NaiveDate, Weekday};
use serde::Serialize;
use std::collections::BTreeMap;

/// How a task repeats: an `every` rule, read.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Recurrence {
    every: Every,
    /// The next occurrence counts from the day the task is done, not from its dates.
    when_done: bool,
}

/// The days a rule lands on, counted from the day it starts.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Every {
    Days(u32),
    /// Every n weeks, Monday to Sunday, on these weekdays, or on the start's when the rule names
    /// none.
    Weeks(u32, Vec<Weekday>),
    /// Every n months (12 for a year) on the start's day, or on the month's last when it is
    /// shorter.
    Months(u32),
    /// Every n months on these days. A month that has none of them is skipped.
    MonthsOn(u32, Vec<MonthDay>),
    /// In these months of every year, in order, on these days, or on the start's day when the
    /// rule names none.
    Yearly(Vec<Month>, Vec<MonthDay>),
}

/// A day of a month a rule names: the nth, or the nth of a weekday. Negative counts from the
/// month's end, -1 being the last.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum MonthDay {
    Nth(i32),
    Weekday(i32, Weekday),
}

impl Recurrence {
    /// A rule in docs/mine.md's grammar, with spaces: `every 3 days`, `every weekday`, `every
    /// week on Tuesday, Friday`, `every Sunday`, `every 2 weeks`, `every month on the last
    /// Friday`, `every 6 months on the 2nd Wednesday`, `every January on the 15th`, `every year`,
    /// each with or without `when done` at the end. `Err` says what lode can't follow in it.
    pub fn parse(rule: &str) -> Result<Recurrence, String> {
        let rule = rule.to_lowercase().replace(',', " , ");
        let mut words: Vec<&str> = rule.split_whitespace().collect();
        let when_done = words.ends_with(&["when", "done"]);
        if when_done {
            words.truncate(words.len() - 2);
        }
        let mut words = Words { words, at: 0 };
        let every = words.every()?;
        match words.next() {
            None => Ok(Recurrence { every, when_done }),
            Some("until") => {
                Err("a rule doesn't end on a day: write the end as until:YYYY-MM-DD".into())
            }
            Some("for") => Err(
                "a rule doesn't end after a number of times: write its last day as until:YYYY-MM-DD"
                    .into(),
            ),
            Some(word) => Err(unread(word)),
        }
    }

    /// The rule in the parts a client offers as choices (`when::Rule::Built`), each way those
    /// parts can say it: `every weekday` is also every week on Monday to Friday, and `every year`
    /// every 12 months. None when they can't.
    pub(crate) fn shapes(&self) -> Vec<Rule> {
        let day = |d: &Weekday| d.num_days_from_monday() as u8;
        match &self.every {
            Every::Days(n) => vec![Rule::built(Unit::Day, *n, vec![], None)],
            Every::Weeks(n, on) => {
                let mut days: Vec<u8> = on.iter().map(day).collect();
                days.sort_unstable();
                days.dedup();
                let week = Rule::built(Unit::Week, *n, days.clone(), None);
                match (*n, &days[..]) {
                    (1, [0, 1, 2, 3, 4]) => vec![week, Rule::built(Unit::Weekday, 1, vec![], None)],
                    _ => vec![week],
                }
            }
            Every::Months(n) => {
                let month = Rule::built(Unit::Month, *n, vec![], None);
                match n % 12 {
                    0 => vec![month, Rule::built(Unit::Year, n / 12, vec![], None)],
                    _ => vec![month],
                }
            }
            Every::MonthsOn(n, on) => {
                let on = match on[..] {
                    [MonthDay::Nth(day)] if day > 0 => MonthOn::Day { day: day as u32 },
                    [MonthDay::Weekday(nth, weekday)] if nth == -1 || (1..=5).contains(&nth) => {
                        MonthOn::Nth {
                            nth,
                            weekday: day(&weekday),
                        }
                    }
                    _ => return Vec::new(),
                };
                vec![Rule::built(Unit::Month, *n, vec![], Some(on))]
            }
            Every::Yearly(..) => Vec::new(),
        }
    }

    /// The first day after `start` that the rule, started on `start`, lands on. `None` when no
    /// day in the calendar is one.
    fn after(&self, start: NaiveDate) -> Option<NaiveDate> {
        match &self.every {
            Every::Days(n) => start.checked_add_days(Days::new((*n).into())),
            Every::Months(n) => start.checked_add_months(Months::new(*n)),
            Every::Weeks(n, on) => {
                let on = if on.is_empty() {
                    &[start.weekday()][..]
                } else {
                    on
                };
                let back = start.weekday().num_days_from_monday();
                let monday = start.checked_sub_days(Days::new(back.into()))?;
                let later = monday.checked_add_days(Days::new(7 * u64::from(*n)))?;
                let this_week =
                    (start.iter_days().skip(1)).take_while(|d| d.weekday() != Weekday::Mon);
                (this_week.chain(later.iter_days().take(7))).find(|d| on.contains(&d.weekday()))
            }
            Every::MonthsOn(n, on) => {
                let first = start.with_day(1)?;
                // Months and their days repeat every 400 years: 4800 months.
                (0..=4800).find_map(|k| {
                    let month = first.checked_add_months(Months::new(n.checked_mul(k)?))?;
                    first_after(month, on, start)
                })
            }
            Every::Yearly(months, on) => {
                let day = [MonthDay::Nth(start.day() as i32)];
                let on = if on.is_empty() { &day[..] } else { on };
                (start.year()..=start.year() + 400).find_map(|year| {
                    months.iter().find_map(|m| {
                        let month = NaiveDate::from_ymd_opt(year, m.number_from_month(), 1)?;
                        first_after(month, on, start)
                    })
                })
            }
        }
    }
}

/// The first of `days` in the month that starts on `month`, when one is after `after`.
fn first_after(month: NaiveDate, days: &[MonthDay], after: NaiveDate) -> Option<NaiveDate> {
    (days.iter().filter_map(|d| d.of(month)))
        .filter(|d| *d > after)
        .min()
}

impl MonthDay {
    /// This day in the month that starts on `first`, when the month has it.
    fn of(self, first: NaiveDate) -> Option<NaiveDate> {
        let last = first.checked_add_months(Months::new(1))?.pred_opt()?;
        let back = |days: i32| {
            let day = last.checked_sub_days(Days::new(days as u64))?;
            (day.month() == first.month()).then_some(day)
        };
        match self {
            MonthDay::Nth(n) if n > 0 => first.with_day(n as u32),
            MonthDay::Nth(n) => back(-n - 1),
            MonthDay::Weekday(n, day) if n > 0 => {
                NaiveDate::from_weekday_of_month_opt(first.year(), first.month(), day, n as u8)
            }
            MonthDay::Weekday(n, day) => {
                let to = last.weekday().num_days_from_monday() + 7 - day.num_days_from_monday();
                back(to as i32 % 7 + 7 * (-n - 1))
            }
        }
    }
}

/// A rule's words, lowercase, each comma one, read in order.
struct Words<'r> {
    words: Vec<&'r str>,
    at: usize,
}

impl<'r> Words<'r> {
    fn peek(&self) -> Option<&'r str> {
        self.words.get(self.at).copied()
    }

    fn next(&mut self) -> Option<&'r str> {
        let word = self.peek();
        self.at += usize::from(word.is_some());
        word
    }

    fn eat(&mut self, word: &str) -> bool {
        let ate = self.peek() == Some(word);
        self.at += usize::from(ate);
        ate
    }

    /// The `,`, `and` and `or` between a list's items.
    fn and(&mut self) -> bool {
        let at = self.at;
        while matches!(self.peek(), Some("," | "and" | "or")) {
            self.at += 1;
        }
        self.at > at
    }

    fn every(&mut self) -> Result<Every, String> {
        if !self.eat("every") {
            return Err("a rule starts with \"every\"".into());
        }
        let n = self.peek().and_then(|word| word.parse::<u32>().ok());
        self.at += usize::from(n.is_some());
        let times = match n {
            Some(0) => return Err("every 0 is never".into()),
            n => n.unwrap_or(1),
        };
        let unit = self.next().ok_or("it ends after \"every\"")?;
        Ok(match unit.strip_suffix('s').unwrap_or(unit) {
            "day" => Every::Days(times),
            "week" => {
                let on = if self.eat("on") {
                    self.list(weekday)?
                } else {
                    Vec::new()
                };
                Every::Weeks(times, on)
            }
            "month" => match self.eat("on") {
                true => Every::MonthsOn(times, self.days()?),
                false => Every::Months(times),
            },
            "year" => Every::Months(times.checked_mul(12).ok_or("too many years")?),
            "weekday" if n.is_none() => {
                use Weekday::*;
                Every::Weeks(1, vec![Mon, Tue, Wed, Thu, Fri])
            }
            "hour" | "minute" => {
                return Err(
                    "several times a day are times, time:09:00,21:00, beside a daily rule".into(),
                );
            }
            _ if weekday(unit).is_some() => {
                self.at -= 1;
                Every::Weeks(times, self.list(weekday)?)
            }
            _ if month(unit).is_some() && n.is_none() => {
                self.at -= 1;
                let mut months = self.list(month)?;
                months.sort_by_key(Month::number_from_month);
                let days = if self.eat("on") {
                    self.days()?
                } else {
                    Vec::new()
                };
                Every::Yearly(months, days)
            }
            _ => return Err(unread(unit)),
        })
    }

    /// One or more of what `item` reads, between `,`, `and` or `or`.
    fn list<T>(&mut self, item: fn(&str) -> Option<T>) -> Result<Vec<T>, String> {
        let mut items = Vec::new();
        loop {
            let word = self.next().ok_or("it ends in a list")?;
            items.push(item(word).ok_or_else(|| unread(word))?);
            if !self.and() {
                return Ok(items);
            }
        }
    }

    /// Days of a month: `the 1st and 24th`, `the last`, `the 2nd last Friday`, `the 2nd Tuesday
    /// and 4th Tuesday`. docs/mine.md has one `the`, before the first day, and either a weekday
    /// with each day or none: in `the 2nd and 4th Tuesday` the 2nd could be a day of the month.
    fn days(&mut self) -> Result<Vec<MonthDay>, String> {
        let as_in = "as in every:month-on-the-2nd-tuesday-and-4th-tuesday";
        self.eat("the");
        let mut days = Vec::new();
        loop {
            days.push(self.day()?);
            if !self.and() {
                break;
            }
            if self.peek() == Some("the") {
                return Err(format!("\"the\" goes once, before the first day, {as_in}"));
            }
        }
        let weekdays = days.iter().filter(|d| matches!(d, MonthDay::Weekday(..)));
        if (1..days.len()).contains(&weekdays.count()) {
            return Err(format!(
                "a number with no weekday after it is a day of the month, and a rule doesn't mix \
                 those with weekdays: name the weekday each time, {as_in}"
            ));
        }
        Ok(days)
    }

    fn day(&mut self) -> Result<MonthDay, String> {
        let word = self.next().ok_or("it ends before the day")?;
        let n = match word {
            "last" => -1,
            "first" => 1,
            "second" => 2,
            "third" => 3,
            _ => ordinal(word).ok_or_else(|| unread(word))?,
        };
        let n = if !matches!(word, "last" | "first") && self.eat("last") {
            -n
        } else {
            n
        };
        match self.peek().and_then(weekday) {
            Some(day) if n.abs() <= 5 => {
                self.at += 1;
                Ok(MonthDay::Weekday(n, day))
            }
            None if n.abs() <= 31 => {
                self.eat("day");
                Ok(MonthDay::Nth(n))
            }
            _ => Err(format!("no month has a {word}")),
        }
    }
}

fn unread(word: &str) -> String {
    format!("lode doesn't read {word:?} there")
}

/// `1st`, `2nd`, `24th`: any of the endings after any number.
fn ordinal(word: &str) -> Option<i32> {
    let n = ["st", "nd", "rd", "th"]
        .iter()
        .find_map(|end| word.strip_suffix(end))?;
    n.parse().ok().filter(|&n| n > 0)
}

/// `monday`, `mon` or `mondays`.
fn weekday(word: &str) -> Option<Weekday> {
    (word.parse().ok()).or_else(|| word.strip_suffix('s')?.parse().ok())
}

/// `january` or `jan`.
fn month(word: &str) -> Option<Month> {
    word.parse().ok()
}

fn date(s: &str) -> Option<NaiveDate> {
    Day::parse(s).ok().map(Day::date)
}

/// An occurrence of a repeating task: its dates (due, scheduled and start, those it is written
/// with) and, when it has several times a day, the one it is at.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Occurrence {
    pub dates: Vec<(&'static str, NaiveDate)>,
    pub slot: usize,
}

/// The dates an occurrence moves, the first a task has being the one it counts from.
const DATES: [&str; 3] = [fields::DUE, fields::SCHEDULED, fields::START];

impl Occurrence {
    /// The occurrence a task's fields write, at the `slot`th of its times. `Err` names a date
    /// that isn't a day, which a task lode read never holds: `Kind::read` holds only a day there.
    pub fn of(fields: &BTreeMap<String, String>, slot: usize) -> Result<Occurrence, String> {
        let mut dates = Vec::new();
        for name in DATES {
            if let Some(value) = fields.get(name) {
                let day =
                    date(value).ok_or_else(|| format!("its {name} date {value:?} isn't a day"))?;
                dates.push((name, day));
            }
        }
        Ok(Occurrence { dates, slot })
    }

    /// The occurrence after this one, done on `today`, of a task repeating by `rule` at `times`
    /// times a day: its next time the same day, else its first time on the next day the rule
    /// lands on. That day counts from the occurrence's first date (from `today` when the rule
    /// says `when done`, or when the occurrence has no dates), and its other dates move as far.
    /// `None` when its day is after `until`.
    pub fn next(
        &self,
        rule: &Recurrence,
        times: usize,
        until: Option<NaiveDate>,
        today: NaiveDate,
    ) -> Result<Option<Occurrence>, String> {
        let day = self.dates.first().map_or(today, |&(_, day)| day);
        let (day, next) = if self.slot + 1 < times {
            let next = Occurrence {
                dates: self.dates.clone(),
                slot: self.slot + 1,
            };
            (day, next)
        } else {
            let from = if rule.when_done { today } else { day };
            let lands =
                (rule.after(from)).ok_or_else(|| format!("it lands on no day after {from}"))?;
            let past = || "its next occurrence is past the calendar's end".to_string();
            let moved = self.dates.iter().map(|&(name, date)| {
                let date = date.checked_add_signed(lands - day).ok_or_else(past)?;
                Ok((name, date))
            });
            let dates = moved.collect::<Result<_, String>>()?;
            (lands, Occurrence { dates, slot: 0 })
        };
        Ok(until.is_none_or(|until| day <= until).then_some(next))
    }
}

/// What a task repeating by a rule does next: the occurrences shown, and whether `until` ends
/// the repeat right after them.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Preview {
    /// Each `YYYY-MM-DD`, or `YYYY-MM-DD HH:MM` when the task has times.
    pub next: Vec<String>,
    /// `next` again, each as its day and time apart, for a client to write its own way.
    pub parts: Vec<NextPart>,
    /// No occurrence follows the last one in `next` (or, with `next` empty, the task itself).
    pub ends: bool,
}

/// One of `Preview::next`, in parts.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct NextPart {
    pub day: Day,
    /// `HH:MM`, when the task has times.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub time: Option<String>,
}

/// The next `count` occurrences of a task repeating by `rule` with `times`, after `from`
/// (YYYY-MM-DD), up to `until`. `Err` says why lode can't follow the rule. For a client to show
/// before it writes a rule.
///
/// A task written for `from` is at its first time; the occurrences after it are the ones that
/// completing it, each time on its own day, writes one after another.
pub fn preview(
    rule: &str,
    times: &[Slot],
    from: Day,
    until: Option<Day>,
    count: usize,
) -> Result<Preview, String> {
    let rule = Recurrence::parse(rule)?;
    let until = until.map(|day| day.date());
    let from = from.date();
    let mut at = Occurrence {
        dates: vec![(fields::DUE, from)],
        slot: 0,
    };
    let (mut next, mut parts) = (Vec::new(), Vec::new());
    loop {
        let Some(then) = at.next(&rule, times.len(), until, at.dates[0].1)? else {
            return Ok(Preview {
                next,
                parts,
                ends: true,
            });
        };
        if next.len() == count {
            return Ok(Preview {
                next,
                parts,
                ends: false,
            });
        }
        let day = Day::from(then.dates[0].1);
        let time = times.get(then.slot).map(|time| time.start.clone());
        next.push(match &time {
            Some(time) => format!("{day} {time}"),
            None => day.to_string(),
        });
        parts.push(NextPart { day, time });
        at = then;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn day(s: &str) -> NaiveDate {
        date(s).unwrap()
    }

    /// The next occurrence's dates, done on `today`.
    fn next(rule: &str, dates: &[(&str, &str)], today: &str) -> Vec<(&'static str, String)> {
        let fields = (dates.iter())
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect();
        let rule = Recurrence::parse(rule).unwrap();
        let now = Occurrence::of(&fields, 0).unwrap();
        let next = now.next(&rule, 0, None, day(today)).unwrap().unwrap();
        (next.dates.into_iter())
            .map(|(n, d)| (n, d.to_string()))
            .collect()
    }

    #[test]
    fn each_rule_lands_where_docs_mine_says() {
        // 2026-12-09 is a Wednesday; 2027-01-01 a Friday; 2028 is a leap year.
        let cases = [
            ("every 3 days", "2026-12-09", "2026-12-12"),
            ("every 2 weeks", "2026-12-10", "2026-12-24"),
            ("every weekday", "2026-12-11", "2026-12-14"),
            ("every Sunday", "2026-12-09", "2026-12-13"),
            ("every week on Tuesday, Friday", "2026-12-09", "2026-12-11"),
            (
                "every week on Tuesday and Friday",
                "2026-12-11",
                "2026-12-15",
            ),
            ("every 3 weeks on Friday", "2026-12-11", "2027-01-01"),
            ("every month", "2027-01-31", "2027-02-28"),
            ("every month on the 1st", "2026-12-09", "2027-01-01"),
            ("every month on the 31st", "2027-01-31", "2027-03-31"),
            ("every month on the last", "2027-01-31", "2027-02-28"),
            ("every month on the last Friday", "2026-12-09", "2026-12-25"),
            (
                "every month on the 2nd Tuesday and 4th Tuesday",
                "2026-12-08",
                "2026-12-22",
            ),
            (
                "every month on the 2nd last Friday",
                "2026-12-25",
                "2027-01-22",
            ),
            (
                "every 6 months on the 2nd Wednesday",
                "2026-12-09",
                "2027-06-09",
            ),
            ("every January on the 15th", "2026-12-09", "2027-01-15"),
            ("every February on the last", "2027-02-28", "2028-02-29"),
            (
                "every April and December on the 1st and 24th",
                "2026-12-09",
                "2026-12-24",
            ),
            (
                "every April and December on the 1st and 24th",
                "2026-12-24",
                "2027-04-01",
            ),
            ("every year", "2028-02-29", "2029-02-28"),
        ];
        for (rule, due, want) in cases {
            let got = next(rule, &[("due", due)], "2026-12-09");
            assert_eq!(got, [("due", want.to_string())], "{rule} from {due}");
        }
        assert_eq!(
            next(
                "every month",
                &[("start", "2027-01-29"), ("due", "2027-01-31")],
                "2026-12-09"
            ),
            [("due", "2027-02-28".into()), ("start", "2027-02-26".into())],
            "the other dates keep their distance"
        );
        assert_eq!(
            next(
                "Every week when done",
                &[("due", "2026-12-01")],
                "2026-12-09"
            ),
            [("due", "2026-12-16".to_string())]
        );
        assert!(next("every 3 days", &[], "2026-12-09").is_empty());
    }

    #[test]
    fn a_task_at_several_times_recurs_at_each_until_its_last_day() {
        let twice = Slot::list("09:00, 21:00").unwrap();
        let on = |s| Day::parse(s).unwrap();
        let three = ["2026-12-09 21:00", "2026-12-10 09:00", "2026-12-10 21:00"];
        // (rule, times, from, until, count, next, ends)
        let cases: [(_, &[Slot], _, _, _, &[&str], _); 4] = [
            ("every day", &twice, "2026-12-09", None, 3, &three, false),
            // Each occurrence counts from the one before, as ticking them would.
            (
                "every month",
                &[],
                "2027-01-31",
                None,
                3,
                &["2027-02-28", "2027-03-28", "2027-04-28"],
                false,
            ),
            // The evening on the last day comes, and nothing after it.
            (
                "every day",
                &twice,
                "2026-12-09",
                Some("2026-12-10"),
                3,
                &three,
                true,
            ),
            (
                "every day",
                &twice,
                "2026-12-09",
                Some("2026-12-10"),
                2,
                &three[..2],
                false,
            ),
        ];
        for (rule, times, from, until, count, next, ends) in cases {
            let parts = (next.iter())
                .map(|d| match d.split_once(' ') {
                    Some((day, time)) => (on(day), Some(time.to_string())),
                    None => (on(d), None),
                })
                .map(|(day, time)| NextPart { day, time })
                .collect();
            let next = next.iter().map(|d| d.to_string()).collect();
            assert_eq!(
                preview(rule, times, on(from), until.map(on), count),
                Ok(Preview { next, parts, ends }),
                "{rule} from {from} until {until:?}, {count} shown"
            );
        }
    }

    #[test]
    fn a_rule_lode_cant_follow_is_refused() {
        for rule in [
            "every day until 2027-01-01",
            "every 10 days for 3 times",
            "every 6 hours",
            "every 0 days",
            "every fortnight",
            "daily",
            "every 2 weekdays",
            "every year on January 15th",
            "every week on the 1st",
            "every month on the 6th Friday",
            "every February on the 32nd",
            "every month on the 2nd and 4th Tuesday",
            "every month on the 1st and last Friday",
            "every month on the 2nd Tuesday and the 4th Tuesday",
        ] {
            assert!(Recurrence::parse(rule).is_err(), "{rule}");
        }
    }
}
