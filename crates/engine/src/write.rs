//! The only way to change a file in a workspace.

use crate::model::RelPath;
use std::path::Path;

#[derive(Debug)]
pub enum WriteError {
    /// The file doesn't hold `expected` any more. Another program's text is never replaced.
    Changed,
    /// The path is a symlink, or leads through one.
    Link,
    Io(std::io::Error),
}

/// Replaces the file's bytes with `new` when it still holds `expected`, atomically.
pub fn replace(_root: &Path, _path: &RelPath, _expected: &[u8], _new: &[u8]) -> Result<(), WriteError> {
    todo!("write::replace")
}
