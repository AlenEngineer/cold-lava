//! Finding items.

use crate::model::{DateRange, Item, ItemKind, Note, Query, search_key};
use crate::workspace::Workspace;

/// Matching items, by note path then line.
pub fn run(ws: &Workspace, q: &Query) -> Vec<Item> {
    let mut found: Vec<Item> = ws
        .notes()
        .flat_map(|note| note.items.iter().filter(move |item| matches(q, note, item)))
        .cloned()
        .collect();
    found.sort_by(|a, b| a.path.cmp(&b.path).then(a.line.cmp(&b.line)));
    found.truncate(q.limit.unwrap_or(usize::MAX));
    found
}

/// Whether `item`, in `note`, holds every condition `q` sets. Tags compare without case and
/// without a leading `#`; a path may end in `/`; a date is the `YYYY-MM-DD` a value starts with.
pub fn matches(q: &Query, note: &Note, item: &Item) -> bool {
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
    let dated = |(field, range): (&String, &DateRange)| {
        let value = match field.as_str() {
            "day" => item.day.as_deref(),
            field => item.fields.get(field).map(String::as_str),
        };
        match value.and_then(date) {
            None => range.missing,
            Some(day) => {
                range.after.as_deref().is_none_or(|after| day >= after)
                    && range.before.as_deref().is_none_or(|before| day <= before)
            }
        }
    };
    let task = item.kind == ItemKind::Task;
    q.kind.is_none_or(|kind| item.kind == kind)
        && q.done.is_none_or(|done| item.done == Some(done))
        && q.tag.as_deref().is_none_or(tagged)
        && q.path.as_deref().is_none_or(inside)
        && q.text.as_deref().is_none_or(says)
        && q.has.iter().all(|name| item.fields.contains_key(name))
        && q.fields.iter().all(holds)
        && q.dates.iter().all(dated)
        && q.state.is_none_or(|state| item.state == Some(state))
        && q.blocked
            .is_none_or(|blocked| task && item.blocked == blocked)
        && q.started.as_deref().is_none_or(|by| started(item, by))
}

/// Whether `item` is a task that has started by `by` (YYYY-MM-DD): it has no start date (`🛫`),
/// or one on or before `by`.
pub fn started(item: &Item, by: &str) -> bool {
    let start = item.fields.get("start").and_then(|start| date(start));
    item.kind == ItemKind::Task && start.is_none_or(|start| start <= by)
}

/// The `YYYY-MM-DD` that `s` starts with: what date conditions compare, as strings.
pub fn date(s: &str) -> Option<&str> {
    let day = s.get(..10)?;
    let shaped = day.bytes().enumerate().all(|(i, b)| match i {
        4 | 7 => b == b'-',
        _ => b.is_ascii_digit(),
    });
    shaped.then_some(day)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{ItemId, RelPath, Rev, StatusKind};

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
            level: (kind == ItemKind::Heading).then_some(2),
            status: task.then_some(' '),
            done: task.then_some(false),
            state: None,
            day: None,
            times: vec![],
            slot: None,
            when: None,
            blocked: false,
            fields: fields
                .iter()
                .map(|(k, v)| (k.to_string(), v.to_string()))
                .collect(),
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
            aliases: Vec::new(),
            links: Vec::new(),
            items: Vec::new(),
        }
    }

    #[test]
    fn a_query_matches_what_its_conditions_say() {
        let path = RelPath::new("Projects/Lava lab.md").unwrap();
        let in_note = note(&path, &["field-trip"]);
        let flight = Item {
            state: Some(StatusKind::Todo),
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
            state: Some(StatusKind::InProgress),
            day: Some("2026-12-12".into()),
            blocked: true,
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
        let pack = item(&path, ItemKind::Task, "Pack", &[("due", "someday")], &[]);
        let paid = Item {
            done: Some(true),
            state: Some(StatusKind::Done),
            ..item(&path, ItemKind::Task, "Pay", &[("done", "2026-12-08")], &[])
        };
        let heading = item(&path, ItemKind::Heading, "Flights", &[], &[]);
        let cases = [
            (&flight, r#"{}"#, true),
            (&flight, r#"{"kind":"task","done":false}"#, true),
            (&flight, r#"{"done":true}"#, false),
            (&flight, r#"{"kind":"heading"}"#, false),
            (&flight, r#"{"tag":"travel"}"#, true),
            (&flight, r##"{"tag":"#Travel/Iceland"}"##, true),
            (&flight, r#"{"tag":"trav"}"#, false),
            (&flight, r#"{"tag":"field-trip"}"#, true),
            (&flight, r#"{"path":"Projects"}"#, true),
            (&flight, r#"{"path":"Projects/"}"#, true),
            (&flight, r#"{"path":"Projects/Lava lab.md"}"#, true),
            (&flight, r#"{"path":"Proj"}"#, false),
            (&flight, r#"{"text":"EYJAFJALLAJOKULL"}"#, true),
            (&flight, r#"{"text":"ferry"}"#, false),
            (&flight, r#"{"has":["due","priority"]}"#, true),
            (&flight, r#"{"has":["start"]}"#, false),
            (&flight, r#"{"fields":{"priority":"high"}}"#, true),
            (&flight, r#"{"fields":{"priority":"low"}}"#, false),
            (&heading, r#"{"done":false}"#, false),
            (
                &flight,
                r#"{"dates":{"due":{"after":"2026-12-10","before":"2026-12-10"}}}"#,
                true,
            ),
            (
                &flight,
                r#"{"dates":{"due":{"before":"2026-12-09"}}}"#,
                false,
            ),
            (
                &flight,
                r#"{"dates":{"due":{"after":"2026-12-11"}}}"#,
                false,
            ),
            (&flight, r#"{"dates":{"due":{}}}"#, true),
            (&flight, r#"{"dates":{"scheduled":{}}}"#, false),
            (
                &flight,
                r#"{"dates":{"done":{"after":"2026-01-01"}}}"#,
                false,
            ),
            (
                &flight,
                r#"{"dates":{"done":{"after":"2026-01-01","missing":true}}}"#,
                true,
            ),
            (&pack, r#"{"dates":{"due":{"after":"2026-01-01"}}}"#, false),
            (
                &pack,
                r#"{"dates":{"due":{"before":"2026-12-31","missing":true}}}"#,
                true,
            ),
            (
                &paid,
                r#"{"dates":{"done":{"after":"2026-12-08","before":"2026-12-08"}}}"#,
                true,
            ),
            (&paid, r#"{"dates":{"done":{"after":"2026-12-09"}}}"#, false),
            (
                &paid,
                r#"{"dates":{"done":{"before":"2026-12-07","missing":true}}}"#,
                false,
            ),
            (
                &hike,
                r#"{"dates":{"day":{"after":"2026-12-12","before":"2026-12-12"}}}"#,
                true,
            ),
            (&hike, r#"{"dates":{"day":{"after":"2026-12-20"}}}"#, false),
            (&hike, r#"{"dates":{"due":{"after":"2026-12-20"}}}"#, true),
            (&heading, r#"{"dates":{"day":{"missing":true}}}"#, true),
            (&flight, r#"{"state":"todo"}"#, true),
            (&hike, r#"{"state":"todo"}"#, false),
            (&hike, r#"{"state":"in-progress","done":false}"#, true),
            (&paid, r#"{"state":"done"}"#, true),
            (&heading, r#"{"state":"todo"}"#, false),
            (&hike, r#"{"blocked":true}"#, true),
            (&flight, r#"{"blocked":true}"#, false),
            (&flight, r#"{"blocked":false}"#, true),
            (&heading, r#"{"blocked":false}"#, false),
            (&hike, r#"{"started":"2026-12-10"}"#, false),
            (&hike, r#"{"started":"2026-12-11"}"#, true),
            (&flight, r#"{"started":"2026-12-01"}"#, true),
            (&heading, r#"{"started":"2026-12-01"}"#, false),
            (
                &flight,
                r#"{"kind":"task","tag":"travel","dates":{"due":{"before":"2026-12-31"}},"text":"flight"}"#,
                true,
            ),
        ];
        for (item, query, expected) in cases {
            let q: Query = serde_json::from_str(query).unwrap();
            assert_eq!(
                matches(&q, &in_note, item),
                expected,
                "{} {query}",
                item.text
            );
        }
    }
}
