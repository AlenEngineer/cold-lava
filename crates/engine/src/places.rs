//! Where a task can go, as the place picker lists it: today's inbox when the task can go there,
//! then every note, the one it is near first and the rest `by_path`, each followed by its
//! sections; only the places that hold each word typed.

use crate::fold::search_key;
use crate::model::{
    At, Item, ItemKind, Note, Place, PlaceHeading, PlaceRow, Places, PlacesRequest,
};
use crate::workspace::{Workspace, by_path};

/// What today's inbox is called, as a place a task can go.
pub(crate) const INBOX_LABEL: &str = "Inbox";

/// The places `req` asks for, at most `req.limit`, in the picker's order: the note `req.near`
/// names, then the others `by_path`. A place holds a word when its note's path does, or a
/// section's heading, both folded by `search_key`; a section listed has its note listed above it.
/// A heading 1 that only says the note's title is left out, since last under it is the note's end.
pub fn places(ws: &Workspace, req: &PlacesRequest) -> Places {
    let words = search_key(&req.words);
    let words: Vec<&str> = words.split_whitespace().collect();
    let inbox = (req.inbox.iter())
        .filter(|inbox| {
            let key = search_key(&format!("{INBOX_LABEL} {inbox}"));
            words.iter().all(|word| key.contains(word))
        })
        .map(|inbox| PlaceRow {
            to: None,
            label: INBOX_LABEL.into(),
            path: inbox.clone(),
            heading: None,
        });
    let mut notes = by_path(ws.notes());
    // Stable: the others stay in that order.
    notes.sort_by_key(|(_, note)| req.near.as_ref() != Some(&note.path));
    let listed = notes
        .iter()
        .flat_map(|(path, note)| rows(note, path, &words));
    // One past the limit, to know whether there are more.
    let limit = req.limit.unwrap_or(usize::MAX);
    let mut places: Vec<PlaceRow> = inbox.chain(listed).take(limit.saturating_add(1)).collect();
    let more = places.len() > limit;
    places.truncate(limit);
    Places { places, more }
}

/// `note`'s end and then its sections, when it or a section holds `words`; none else. `path`
/// is its path, folded. Most notes hold none of a word typed: those are passed over making
/// nothing, folding only their headings.
fn rows(note: &Note, path: &str, words: &[&str]) -> Vec<PlaceRow> {
    // A section holds in its heading the words its note's path lacks.
    let lacks = |word: &str| !path.contains(word);
    let in_path = !words.iter().any(|word| lacks(word));
    let holds = |item: &Item| {
        in_path || {
            let text = search_key(&item.text);
            (words.iter())
                .filter(|word| lacks(word))
                .all(|word| text.contains(word))
        }
    };
    let says_title = |item: &Item| search_key(&item.text) == search_key(&note.title);
    let listed = |&(item, level): &(&Item, u8)| level != 1 || !says_title(item);
    let headings = || {
        (note.items.iter())
            .filter(|item| item.kind == ItemKind::Heading)
            .filter_map(|item| Some((item, item.level?)))
    };
    let sections: Vec<(&Item, u8)> = headings()
        .filter(|(item, _)| holds(item))
        .filter(listed)
        .collect();
    if !in_path && sections.is_empty() {
        return Vec::new();
    }
    let top = headings().filter(listed).map(|(_, level)| level).min();
    let section = |(item, level): (&Item, u8)| PlaceRow {
        to: Some(Place {
            path: note.path.clone(),
            at: At::InSection {
                heading: item.id.clone(),
            },
        }),
        label: format!("{} › {}", note.title, item.text),
        path: note.path.clone(),
        heading: Some(PlaceHeading {
            level,
            text: item.text.clone(),
            depth: (level - top.unwrap_or(level)).min(3),
        }),
    };
    let end = PlaceRow {
        to: Some(Place {
            path: note.path.clone(),
            at: At::End,
        }),
        label: note.title.clone(),
        path: note.path.clone(),
        heading: None,
    };
    std::iter::once(end)
        .chain(sections.into_iter().map(section))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::RelPath;
    use crate::write::tests::workspace;

    fn rel(path: &str) -> RelPath {
        RelPath::new(path).unwrap()
    }

    #[test]
    fn the_inbox_then_the_near_note_then_every_note_by_path_each_with_its_sections() {
        let ws = workspace(
            "places",
            &[
                (
                    "Field Season.md",
                    "# Field Season\n\n## Doing\n\n### Gear\n\n## To do\n",
                ),
                ("Trips/Tromsø.md", "# Packing\n"),
                ("apple.md", "Nothing yet.\n"),
            ],
        );
        // A section as `H<level> <heading>`, drawn in by its depth.
        let shown = |row: &PlaceRow| match (&row.to, &row.heading) {
            (None, _) => format!("{}: {}", row.label, row.path),
            (_, Some(h)) => format!("{}H{} {}", "  ".repeat(h.depth.into()), h.level, h.text),
            (_, None) => row.label.clone(),
        };
        let check = |near: Option<&str>, words: &str, limit, rows: &[&str], more| {
            let req = PlacesRequest {
                near: near.map(rel),
                inbox: Some(rel("Inbox.md")),
                words: words.into(),
                limit,
            };
            let got = places(&ws, &req);
            assert_eq!(
                got.places.iter().map(shown).collect::<Vec<_>>(),
                rows,
                "{words}"
            );
            assert_eq!(got.more, more, "{words}");
        };
        let all = [
            "Inbox: Inbox.md",
            "Tromsø",
            "H1 Packing",
            "apple",
            "Field Season",
            "H2 Doing",
            "  H3 Gear",
            "H2 To do",
        ];
        check(Some("Trips/Tromsø.md"), "", None, &all, false);
        check(
            None,
            "",
            Some(3),
            &["Inbox: Inbox.md", "apple", "Field Season"],
            true,
        );
        // The section holds `pack`, its note's path `tromso`.
        check(None, "TROMSO pack", None, &["Tromsø", "H1 Packing"], false);
    }

    #[test]
    fn the_picker_the_notes_list_and_search_keep_each_folder_together_in_one_order() {
        let order = [
            "budget.md",
            "groceries.md",
            "archive/c.md",
            "Field/a.md",
            "Journal/b.md",
        ];
        let ws = workspace("places-order", &order.map(|path| (path, "A line\n")));
        let req = PlacesRequest {
            near: None,
            inbox: None,
            words: String::new(),
            limit: None,
        };
        let picker = places(&ws, &req).places.into_iter().map(|row| row.path);
        let list = ws.note_rows("").into_iter().map(|row| row.path);
        let search = ws.search("n").into_iter().map(|hit| hit.path);
        assert_eq!(picker.collect::<Vec<_>>(), order.map(rel), "the picker");
        assert_eq!(list.collect::<Vec<_>>(), order.map(rel), "the notes list");
        assert_eq!(search.collect::<Vec<_>>(), order.map(rel), "search");
    }
}
