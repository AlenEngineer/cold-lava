//! The workspace's settings, read from Obsidian's files under `.obsidian/` when present.

use crate::model::Settings;
use std::path::Path;

/// Never fails: a missing or unreadable file gives the defaults.
pub fn load(_root: &Path) -> Settings {
    todo!("settings::load")
}
