//! Where an editor's caret goes when the note it holds changes on disk (`Follow`): the lines of an
//! item's words are found in the new text by the item's id, where that is sure to be the same item.

use crate::model::{Follow, ItemId, Moved, Note, RelPath};
use crate::parse::{Layout, Lines, read, utf16_units};
use std::collections::{HashMap, HashSet};

/// Where a caret in the note's text `was` goes in `now`.
pub(crate) fn follow(path: &RelPath, was: &str, now: &str) -> Follow {
    let held = |text: &str| text.replace("\r\n", "\n").replace('\r', "\n");
    let (was, now) = (held(was), held(now));
    let ((old, old_layout), (new, layout)) = (read(path, &was), read(path, &now));
    let old: HashMap<_, _> = sure(&old, &old_layout, &was).into_iter().collect();
    let mut moved = Vec::new();
    for (id, to) in sure(&new, &layout, &now) {
        for (n, &was) in old.get(id).into_iter().flatten().enumerate() {
            // Words now on fewer lines: those past the last go to it.
            moved.extend(to.get(n).or(to.last()).map(|&now| Moved { was, now }));
        }
    }
    let units = utf16_units(&now);
    let ends = layout.iter().flat_map(|item| item.words_ends(&now));
    Follow {
        moved,
        ends: ends.map(|at| units[at]).collect(),
    }
}

/// The lines that hold each item's words in `text`, the note's, for the items whose id is sure to be
/// theirs in another text too. A twin's isn't, nor is that of an item nested in one, whose key
/// starts with its parent's; and an item with no words has nothing to tell it from another such one.
fn sure<'n>(note: &'n Note, layout: &[Layout], text: &str) -> Vec<(&'n ItemId, Vec<u32>)> {
    let lines = Lines::new(text);
    let mut unsure = HashSet::new();
    let mut found = Vec::new();
    // An item comes after the one it is nested in.
    for (item, at) in note.items.iter().zip(layout) {
        if at.twin || item.parent.as_ref().is_some_and(|id| unsure.contains(id)) {
            unsure.insert(&item.id);
        } else if !item.text.is_empty() || item.block_id.is_some() {
            let words = at.lines.iter().map(|line| lines.of(line.start));
            found.push((&item.id, words.collect()));
        }
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Each line that moved, and what is before each place an item's words end on its line.
    #[test]
    fn a_caret_follows_its_item_and_stays_out_of_the_fields_that_end_its_line() {
        type Case<'a> = (&'a str, &'a str, &'a [(u32, u32)], &'a [&'a str]);
        let cases: &[Case] = &[
            // A task ticked, moved up and one written after it, whichever ending each text has.
            (
                "- [x] Read 3 done:2026-12-28\r\n- [ ] Read 4\r\n",
                "- [x] Read 4 done:2026-12-28\n- [ ] Read 5\n",
                &[(1, 0)],
                &["- [x] Read 4"],
            ),
            // The second line goes with its task, and onto its last when there is no second any more.
            (
                "# Trip\n- [ ] Pack\n  the car\n",
                "# Trip\n\n- [ ] Boots\n- [x] Pack\n  the car\n",
                &[(0, 0), (1, 3), (2, 4)],
                &[],
            ),
            (
                "- [ ] Pack\n  the car",
                "- [ ] Pack the car",
                &[(0, 0), (1, 0)],
                &[],
            ),
            // A task with no words yet is not the next one with none.
            ("- [ ] \n", "- [ ] Milk\n- [ ] \n", &[], &[]),
            // Every field that ends the line, and a block id, counted as an editor counts them.
            (
                "",
                "🌋\r\n\r\n- [ ] 🌋 due:2026-12-30\tevery:week ^a\r\n- Plain ^b\r\n",
                &[],
                &["- [ ] 🌋", "- Plain"],
            ),
            // No words before the field, words or a space after it, and one the task doesn't hold.
            (
                "",
                "- [ ] due:2026-12-30\n- [ ] due:2026-12-30 Go\n- [ ] Go due:2026-12-30 \n- [ ] Go due:soon\n",
                &[],
                &[],
            ),
            // Tasks with the same words: one ticked as the first goes, one of them reworded, and one
            // more written. Any of them can have another's id now, so none is said to have moved.
            (
                "## Mon\n- [x] Gym\n## Tue\n- [ ] Gym\n## Wed\n- [ ] Gym\n",
                "## Tue\n- [x] Gym\n## Wed\n- [ ] Gym\n",
                &[(2, 0), (4, 2)],
                &[],
            ),
            (
                "## Mon\n- [ ] Gym\n## Tue\n- [ ] Gym\n",
                "## Mon\n- [ ] Gym legs\n## Tue\n- [ ] Gym\n",
                &[(0, 0), (2, 2)],
                &[],
            ),
            ("- [ ] Gym\n", "- [ ] Gym\n- [x] Gym\n", &[], &[]),
            // Nor is what is nested in one.
            (
                "- Day\n  - [x] Gym\n- Day\n  - [ ] Gym\n- Day\n  - [ ] Gym\n",
                "- Day\n  - [x] Gym\n- Day\n  - [ ] Gym\n",
                &[],
                &[],
            ),
            // The lines below a task's words can change apart from them.
            (
                "- [ ] Trip\n\n  Alpha\n  Beta\n",
                "- [x] Trip\n\n  New\n  Alpha\n  Beta more\n",
                &[(0, 0)],
                &[],
            ),
            // The last line can end in a block id, after words or alone, and the first in fields.
            (
                "",
                "- [ ] Pack due:2026-12-30\n  the car ^trip\n- [ ] Boots\n  ^boots\n",
                &[],
                &["- [ ] Pack", "  the car"],
            ),
        ];
        for (was, now, moved, ends) in cases {
            let found = follow(&RelPath::new("n.md").unwrap(), was, now);
            let lines: Vec<_> = found.moved.iter().map(|m| (m.was, m.now)).collect();
            assert_eq!(lines, *moved, "{now:?}");
            let units: Vec<u16> = now.replace("\r\n", "\n").encode_utf16().collect();
            let before = |&end: &usize| String::from_utf16(&units[..end]).unwrap();
            let read: Vec<_> = found.ends.iter().map(before).collect();
            let read: Vec<_> = read.iter().filter_map(|text| text.lines().last()).collect();
            assert_eq!(read, *ends, "{now:?}");
        }
    }
}
