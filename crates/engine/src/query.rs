//! Finding items.

use crate::model::{Item, Note, Query, search_key};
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
/// without a leading `#`; a path may end in `/`.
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
    let dated = |field: &str, from: &Option<String>, to: &Option<String>| {
        let day = item.fields.get(field).and_then(|d| date(d));
        from.as_deref()
            .is_none_or(|from| day.is_some_and(|day| day >= from))
            && to
                .as_deref()
                .is_none_or(|to| day.is_some_and(|day| day <= to))
    };
    q.kind.is_none_or(|kind| item.kind == kind)
        && q.done.is_none_or(|done| item.done == Some(done))
        && q.tag.as_deref().is_none_or(tagged)
        && q.path.as_deref().is_none_or(inside)
        && q.text.as_deref().is_none_or(says)
        && q.has.iter().all(|name| item.fields.contains_key(name))
        && q.fields.iter().all(holds)
        && dated("due", &q.due_after, &q.due_before)
        && dated("done", &q.done_after, &q.done_before)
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
    use crate::model::{ItemId, ItemKind, RelPath, Rev};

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
        let task = item(
            &path,
            ItemKind::Task,
            "Book the Eyjafjallajökull flight #travel/iceland",
            &[("due", "2026-12-10"), ("priority", "high")],
            &["travel/iceland"],
        );
        let cases = [
            (r#"{}"#, true),
            (r#"{"kind":"task","done":false}"#, true),
            (r#"{"done":true}"#, false),
            (r#"{"kind":"heading"}"#, false),
            (r#"{"tag":"travel"}"#, true),
            (r##"{"tag":"#Travel/Iceland"}"##, true),
            (r#"{"tag":"trav"}"#, false),
            (r#"{"tag":"field-trip"}"#, true),
            (r#"{"path":"Projects"}"#, true),
            (r#"{"path":"Projects/"}"#, true),
            (r#"{"path":"Projects/Lava lab.md"}"#, true),
            (r#"{"path":"Proj"}"#, false),
            (r#"{"text":"EYJAFJALLAJOKULL"}"#, true),
            (r#"{"text":"ferry"}"#, false),
            (r#"{"has":["due","priority"]}"#, true),
            (r#"{"has":["start"]}"#, false),
            (r#"{"fields":{"priority":"high"}}"#, true),
            (r#"{"fields":{"priority":"low"}}"#, false),
            (
                r#"{"due_before":"2026-12-10","due_after":"2026-12-10"}"#,
                true,
            ),
            (r#"{"due_before":"2026-12-09"}"#, false),
            (r#"{"due_after":"2026-12-11"}"#, false),
            (r#"{"done_after":"2026-01-01"}"#, false),
            (
                r#"{"kind":"task","tag":"travel","due_before":"2026-12-31","text":"flight"}"#,
                true,
            ),
        ];
        for (query, expected) in cases {
            let q: Query = serde_json::from_str(query).unwrap();
            assert_eq!(matches(&q, &in_note, &task), expected, "{query}");
        }

        let heading = item(&path, ItemKind::Heading, "Flights", &[], &[]);
        let undated = item(&path, ItemKind::Task, "Pack", &[("due", "someday")], &[]);
        let open: Query = serde_json::from_str(r#"{"done":false}"#).unwrap();
        let after: Query = serde_json::from_str(r#"{"due_after":"2026-01-01"}"#).unwrap();
        assert!(
            !matches(&open, &in_note, &heading),
            "done holds only for tasks"
        );
        assert!(
            !matches(&after, &in_note, &undated),
            "a due that isn't a date matches no date"
        );

        let ticked = item(&path, ItemKind::Task, "Pay", &[("done", "2026-12-08")], &[]);
        let done_in = |range: &str| {
            let q: Query = serde_json::from_str(range).unwrap();
            matches(&q, &in_note, &ticked)
        };
        assert!(done_in(
            r#"{"done_after":"2026-12-08","done_before":"2026-12-08"}"#
        ));
        assert!(!done_in(r#"{"done_after":"2026-12-09"}"#));
        assert!(!done_in(r#"{"done_before":"2026-12-07"}"#));
    }
}
