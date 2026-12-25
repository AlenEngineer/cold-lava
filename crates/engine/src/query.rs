//! Finding items.

use crate::fields;
use crate::fold::search_key;
use crate::model::{Day, End, Item, ItemKind, Note, Query, RefusedDay};
use crate::when::When;
use crate::workspace::Workspace;

/// Matching items, by note path then line; refused with every end of `q`'s date ranges that
/// isn't a day.
pub fn run(ws: &Workspace, q: &Query) -> Result<Vec<Item>, Vec<RefusedDay>> {
    let ranges = &ranges(q)?;
    // Sorted and cut as references, so only the items kept are copied.
    let mut found: Vec<&Item> = ws
        .notes()
        .flat_map(|note| (note.items.iter()).filter(move |item| matches(q, ranges, note, item)))
        .collect();
    found.sort_by(|a, b| a.path.cmp(&b.path).then(a.line.cmp(&b.line)));
    found.truncate(q.limit.unwrap_or(usize::MAX));
    Ok(found.into_iter().cloned().collect())
}

/// A date range of a query, its ends read as days.
struct Range<'q> {
    field: &'q str,
    after: Option<Day>,
    before: Option<Day>,
    missing: bool,
}

/// `q`'s date ranges with their ends read as days, or every end that isn't one, by field, then
/// `after` before `before`.
fn ranges(q: &Query) -> Result<Vec<Range<'_>>, Vec<RefusedDay>> {
    let mut refused = Vec::new();
    let mut read = |field: &str, end, text: &Option<String>| {
        let text = text.as_deref()?;
        match Day::parse(text) {
            Ok(day) => Some(day),
            Err(why) => {
                let (field, text) = (field.into(), text.into());
                refused.push(RefusedDay {
                    field,
                    end,
                    text,
                    why,
                });
                None
            }
        }
    };
    let ranges: Vec<Range> = (q.dates.iter())
        .map(|(field, range)| Range {
            field,
            after: read(field, End::After, &range.after),
            before: read(field, End::Before, &range.before),
            missing: range.missing,
        })
        .collect();
    if refused.is_empty() {
        Ok(ranges)
    } else {
        Err(refused)
    }
}

/// Whether `item`, in `note`, holds every condition `q` sets, its date ranges as `ranges` read
/// them. Tags compare without case and without a leading `#`; a path may end in `/`; a value
/// that isn't a day, `YYYY-MM-DD` and nothing more, is no date.
fn matches(q: &Query, ranges: &[Range], note: &Note, item: &Item) -> bool {
    let tagged = |tag: &str| {
        let tag = tag.trim_start_matches('#').to_lowercase();
        let under = |t: &String| {
            let t = t.to_lowercase();
            t.strip_prefix(&tag)
                .is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
        };
        item.tags.iter().chain(&note.tags).any(under)
    };
    let inside = |folder: &str| {
        let folder = folder.trim_end_matches('/');
        let rest = note.path.as_str().strip_prefix(folder);
        folder.is_empty() || rest.is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
    };
    let says = |t: &str| search_key(&item.text).contains(&search_key(t));
    let holds = |(name, value): (&String, &String)| item.fields.get(name) == Some(value);
    let dated = |range: &Range| {
        let value = match range.field {
            "day" => item.day.as_deref(),
            field => item.fields.get(field).map(String::as_str),
        };
        match value.and_then(|v| Day::parse(v).ok()) {
            None => range.missing,
            Some(day) => {
                range.after.is_none_or(|after| day >= after)
                    && range.before.is_none_or(|before| day <= before)
            }
        }
    };
    q.kind.is_none_or(|kind| item.kind == kind)
        && q.done.is_none_or(|done| item.done == Some(done))
        && q.tag.as_deref().is_none_or(tagged)
        && q.path.as_deref().is_none_or(inside)
        && q.text.as_deref().is_none_or(says)
        && q.has.iter().all(|name| item.fields.contains_key(name))
        && q.fields.iter().all(holds)
        && ranges.iter().all(dated)
        && q.state.is_none_or(|state| item.state == Some(state))
        && q.started.is_none_or(|by| started_in(note, item, by))
        && (!q.problems || !item.problems.is_empty())
}

/// The day `item`, in `note`, starts (docs/mine.md): its own start date (`start:`), or later
/// while it waits for a task it is under (`waits`); `None` when nothing holds it back.
pub fn starts(note: &Note, item: &Item) -> Option<Day> {
    let day = |name| item.fields.get(name).and_then(|s| Day::parse(s).ok());
    let above = parent(note, item).and_then(|parent| holds(note, parent));
    day(fields::START).max(waits(above, [day(fields::DUE), day(fields::SCHEDULED)]))
}

/// The day a new task with `when`'s days, added under `item` in `note`, waits until for the
/// tasks above it (`starts`), when that is later than its own start; `None` when it isn't.
pub fn starts_under(note: &Note, item: &Item, when: &When) -> Option<Day> {
    let day = |day: &Option<String>| day.as_deref().and_then(|d| Day::parse(d).ok());
    let waits = waits(holds(note, item), [day(&when.due), day(&when.scheduled)]);
    waits.filter(|waits| day(&when.start).is_none_or(|start| *waits > start))
}

/// How long a task waits for the tasks above it, which hold it back until `above`: never past
/// its own due or scheduled day, `own`.
fn waits(above: Option<Day>, own: [Option<Day>; 2]) -> Option<Day> {
    above.map(|above| own.into_iter().flatten().fold(above, Day::min))
}

/// The latest start date of `item` and the items above it, each counted while it isn't done or
/// cancelled: how long they hold back a task under `item`.
fn holds(note: &Note, item: &Item) -> Option<Day> {
    // A parse makes each item's parent an item before it, so the walk ends.
    std::iter::successors(Some(item), |it| parent(note, it))
        .filter(|it| it.done != Some(true))
        .filter_map(|it| {
            it.fields
                .get(fields::START)
                .and_then(|s| Day::parse(s).ok())
        })
        .max()
}

fn parent<'a>(note: &'a Note, item: &Item) -> Option<&'a Item> {
    let parent = item.parent.as_ref()?;
    note.items.iter().find(|i| &i.id == parent)
}

/// Whether `item`, in `note`, is a task that has started by `by`: it doesn't `starts` after `by`.
pub fn started_in(note: &Note, item: &Item, by: Day) -> bool {
    item.kind == ItemKind::Task && starts(note, item).is_none_or(|start| start <= by)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{ItemId, RelPath, Rev, Status};

    fn item(
        path: &RelPath,
        kind: ItemKind,
        text: &str,
        fields: &[(&str, &str)],
        tags: &[&str],
    ) -> Item {
        let task = kind == ItemKind::Task;
        Item {
            id: ItemId::of(path, kind, text),
            rev: Rev::of(text.as_bytes()),
            kind,
            path: path.clone(),
            line: 3,
            end_line: 4,
            text: text.into(),
            parts: Default::default(),
            level: (kind == ItemKind::Heading).then_some(2),
            status: task.then_some(' '),
            done: task.then_some(false),
            state: None,
            day: None,
            times: vec![],
            slot: None,
            when: None,
            fields: fields
                .iter()
                .map(|(k, v)| (k.to_string(), v.to_string()))
                .collect(),
            problems: Vec::new(),
            tags: tags.iter().map(|t| t.to_string()).collect(),
            block_id: None,
            parent: None,
            section: None,
        }
    }

    fn note(path: &RelPath, tags: &[&str]) -> Note {
        Note {
            path: path.clone(),
            rev: Rev::of(b""),
            title: path.stem().into(),
            properties: Default::default(),
            tags: tags.iter().map(|t| t.to_string()).collect(),
            links: Vec::new(),
            items: Vec::new(),
        }
    }

    #[test]
    fn a_query_matches_what_its_conditions_say() {
        let path = RelPath::new("Projects/Lava lab.md").unwrap();
        let in_note = note(&path, &["field-trip"]);
        let flight = Item {
            state: Some(Status::Todo),
            day: Some("2026-12-10".into()),
            ..item(
                &path,
                ItemKind::Task,
                "Book the Eyjafjallajökull flight #travel/iceland",
                &[("due", "2026-12-10"), ("priority", "high")],
                &["travel/iceland"],
            )
        };
        let hike = Item {
            state: Some(Status::Doing),
            day: Some("2026-12-12".into()),
            ..item(
                &path,
                ItemKind::Task,
                "Hike to the crater",
                &[
                    ("start", "2026-12-11"),
                    ("scheduled", "2026-12-12"),
                    ("due", "2026-12-20"),
                ],
                &[],
            )
        };
        let pack = item(
            &path,
            ItemKind::Task,
            "Pack",
            &[("due", "2026-12-10T09:00")],
            &[],
        );
        let water = Item {
            problems: vec![crate::model::FieldProblem {
                field: "due".into(),
                word: "due:friday".into(),
                why: "due is a day, YYYY-MM-DD, and \"friday\" isn't one".into(),
            }],
            ..item(&path, ItemKind::Task, "Water", &[], &[])
        };
        let paid = Item {
            done: Some(true),
            state: Some(Status::Done),
            ..item(&path, ItemKind::Task, "Pay", &[("done", "2026-12-08")], &[])
        };
        let heading = item(&path, ItemKind::Heading, "Flights", &[], &[]);
        // Whether the query matches, or the ends it refuses.
        const YES: Result<bool, Vec<RefusedDay>> = Ok(true);
        const NO: Result<bool, Vec<RefusedDay>> = Ok(false);
        let refused = |field: &str, end, text: &str| RefusedDay {
            field: field.into(),
            end,
            text: text.into(),
            why: Day::parse(text).unwrap_err(),
        };
        let cases = [
            (&flight, r#"{}"#, YES),
            (&flight, r#"{"kind":"task","done":false}"#, YES),
            (&flight, r#"{"done":true}"#, NO),
            (&flight, r#"{"kind":"heading"}"#, NO),
            (&flight, r#"{"tag":"travel"}"#, YES),
            (&flight, r##"{"tag":"#Travel/Iceland"}"##, YES),
            (&flight, r#"{"tag":"trav"}"#, NO),
            (&flight, r#"{"tag":"field-trip"}"#, YES),
            (&flight, r#"{"path":"Projects"}"#, YES),
            (&flight, r#"{"path":"Projects/"}"#, YES),
            (&flight, r#"{"path":"Projects/Lava lab.md"}"#, YES),
            (&flight, r#"{"path":"Proj"}"#, NO),
            (&flight, r#"{"text":"EYJAFJALLAJOKULL"}"#, YES),
            (&flight, r#"{"text":"ferry"}"#, NO),
            (&flight, r#"{"has":["due","priority"]}"#, YES),
            (&flight, r#"{"has":["start"]}"#, NO),
            (&flight, r#"{"fields":{"priority":"high"}}"#, YES),
            (&flight, r#"{"fields":{"priority":"low"}}"#, NO),
            (&heading, r#"{"done":false}"#, NO),
            (
                &flight,
                r#"{"dates":{"due":{"after":"2026-12-10","before":"2026-12-10"}}}"#,
                YES,
            ),
            (&flight, r#"{"dates":{"due":{"before":"2026-12-09"}}}"#, NO),
            (&flight, r#"{"dates":{"due":{"after":"2026-12-11"}}}"#, NO),
            (&flight, r#"{"dates":{"due":{}}}"#, YES),
            (&flight, r#"{"dates":{"scheduled":{}}}"#, NO),
            (&flight, r#"{"dates":{"done":{"after":"2026-01-01"}}}"#, NO),
            (
                &flight,
                r#"{"dates":{"done":{"after":"2026-01-01","missing":true}}}"#,
                YES,
            ),
            (&pack, r#"{"dates":{"due":{"after":"2026-01-01"}}}"#, NO),
            (
                &pack,
                r#"{"dates":{"due":{"before":"2026-12-31","missing":true}}}"#,
                YES,
            ),
            (
                &paid,
                r#"{"dates":{"done":{"after":"2026-12-08","before":"2026-12-08"}}}"#,
                YES,
            ),
            (&paid, r#"{"dates":{"done":{"after":"2026-12-09"}}}"#, NO),
            (
                &paid,
                r#"{"dates":{"done":{"before":"2026-12-07","missing":true}}}"#,
                NO,
            ),
            (
                &hike,
                r#"{"dates":{"day":{"after":"2026-12-12","before":"2026-12-12"}}}"#,
                YES,
            ),
            (&hike, r#"{"dates":{"day":{"after":"2026-12-20"}}}"#, NO),
            (&hike, r#"{"dates":{"due":{"after":"2026-12-20"}}}"#, YES),
            (&heading, r#"{"dates":{"day":{"missing":true}}}"#, YES),
            (&flight, r#"{"state":"todo"}"#, YES),
            (&hike, r#"{"state":"todo"}"#, NO),
            (&hike, r#"{"state":"doing","done":false}"#, YES),
            (&paid, r#"{"state":"done"}"#, YES),
            (&heading, r#"{"state":"todo"}"#, NO),
            (&hike, r#"{"started":"2026-12-10"}"#, NO),
            (&hike, r#"{"started":"2026-12-11"}"#, YES),
            (&flight, r#"{"started":"2026-12-01"}"#, YES),
            (&heading, r#"{"started":"2026-12-01"}"#, NO),
            (&water, r#"{"problems":true}"#, YES),
            (&flight, r#"{"problems":true}"#, NO),
            (&flight, r#"{"problems":false}"#, YES),
            (
                &flight,
                r#"{"kind":"task","tag":"travel","dates":{"due":{"before":"2026-12-31"}},"text":"flight"}"#,
                YES,
            ),
            (
                &flight,
                r#"{"dates":{"due":{"after":"2026-02-30","before":"2026-12-31"},"done":{"before":"12/10/2026"}}}"#,
                Err(vec![
                    refused("done", End::Before, "12/10/2026"),
                    refused("due", End::After, "2026-02-30"),
                ]),
            ),
        ];
        for (item, query, expected) in cases {
            let q: Query = serde_json::from_str(query).unwrap();
            let found = ranges(&q).map(|ranges| matches(&q, &ranges, &in_note, item));
            assert_eq!(found, expected, "{} {query}", item.text);
        }
    }
}
