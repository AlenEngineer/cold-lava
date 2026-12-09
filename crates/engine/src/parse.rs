//! A note's text read into a `Note`: frontmatter, tags, links, items with their ids and revs.

use crate::model::{Note, RelPath, Settings};

/// Pure: the same path, text and settings always give the same note. Links come back
/// unresolved.
pub fn note(_path: &RelPath, _text: &str, _settings: &Settings) -> Note {
    todo!("parse::note")
}
