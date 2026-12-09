//! Obsidian's link resolution: a link's target to the file it leads to.

use crate::model::RelPath;

pub struct Resolver {}

impl Resolver {
    /// Over every file in the workspace (notes and attachments).
    pub fn new<'a>(_files: impl IntoIterator<Item = &'a RelPath>) -> Self {
        todo!("Resolver::new")
    }

    /// The file a link written in `from` with this target (no subpath) leads to.
    pub fn resolve(&self, _from: &RelPath, _target: &str) -> Option<RelPath> {
        todo!("Resolver::resolve")
    }
}
