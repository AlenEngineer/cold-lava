//! The file watcher: what changed under the root, as workspace paths.

use crate::model::RelPath;
use std::path::Path;
use std::sync::mpsc::Receiver;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum News {
    /// This file may have been added, changed or removed.
    Path(RelPath),
    /// Settings changed or the watcher lost track: read everything again.
    Rescan,
}

/// Keeps watching while alive.
pub struct Watcher {}

impl Watcher {
    pub fn new(_root: &Path) -> notify::Result<(Watcher, Receiver<News>)> {
        todo!("Watcher::new")
    }
}
