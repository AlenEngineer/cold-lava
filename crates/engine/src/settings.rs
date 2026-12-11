//! The workspace's settings, from lode's own `.lode.toml`.

use crate::model::{Inbox, RelPath, Settings};
use serde::Deserialize;
use std::fs;
use std::path::Path;

/// `.lode.toml` as written. Only `format` decides whether the folder opens, so it alone is typed
/// here; every setting is held as any TOML value and checked where it's read, so a wrong one
/// refuses what it sets and nothing else (docs/mine.md).
#[derive(Deserialize)]
pub(crate) struct Lode {
    format: Option<i64>,
    inbox: Option<toml::Value>,
}

impl Lode {
    /// `format = 1` makes the folder a mine (docs/mine.md).
    pub(crate) fn is_mine(&self) -> bool {
        self.format == Some(1)
    }
}

/// `root`'s `.lode.toml`: `None` when there is none, or why lode can't read it.
pub(crate) fn read(root: &Path) -> Result<Option<Lode>, String> {
    let bytes = match fs::read(root.join(".lode.toml")) {
        Ok(bytes) => bytes,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(format!(".lode.toml: {e}")),
    };
    std::str::from_utf8(&bytes)
        .map_err(|e| e.to_string())
        .and_then(|text| toml::from_str::<Lode>(text).map_err(|e| e.to_string()))
        .map(Some)
        .map_err(|e| format!(".lode.toml: {e}"))
}

/// Never fails: no `.lode.toml` gives the defaults, and one lode can't read or follow gives them
/// too, with what went wrong in `Settings::unread` so a client can say so.
pub(crate) fn load(lode: &Result<Option<Lode>, String>) -> Settings {
    let mut unread = Vec::new();
    let inbox = inbox(lode, &mut unread).unwrap_or_default();
    Settings { inbox, unread }
}

/// `.lode.toml`'s `inbox`: `inbox = "Inbox.md"` is one note, `inbox = "Journal/{date}.md"` one a
/// day, and `.md` is added to a path without it. `None` when there is no file or it sets none, or
/// when lode can't read it, which then goes in `unread`.
fn inbox(lode: &Result<Option<Lode>, String>, unread: &mut Vec<String>) -> Option<Inbox> {
    let path = match lode {
        Ok(lode) => match &lode.as_ref()?.inbox {
            None => return None,
            Some(toml::Value::String(path)) => path.clone(),
            Some(_) => {
                unread.push(
                    ".lode.toml: inbox is a path in quotes, like inbox = \"Inbox.md\"".into(),
                );
                return None;
            }
        },
        Err(e) => {
            unread.push(e.clone());
            return None;
        }
    };
    let path = if path.ends_with(".md") {
        path
    } else {
        format!("{path}.md")
    };
    if path.contains("{date}") {
        return Some(Inbox::Daily { pattern: path });
    }
    match RelPath::new(&path) {
        Ok(path) => Some(Inbox::Note { path }),
        Err(e) => {
            unread.push(format!(".lode.toml: inbox {path:?}: {e}"));
            None
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn workspace_with(name: &str) -> PathBuf {
        let root = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../target/tmp-tests")
            .join(name);
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        root
    }

    #[test]
    fn an_inbox_lode_cant_read_refuses_new_tasks_there_and_nothing_else() {
        let root = workspace_with("settings-broken");
        std::fs::write(root.join("n.md"), "- [ ] Pack\n").unwrap();
        std::fs::create_dir(root.join(".obsidian")).unwrap();
        std::fs::write(root.join(".lode.toml"), "format = 1\ninbox = 3\n").unwrap();
        let mut ws = crate::workspace::Workspace::open(&root).unwrap();
        let day = crate::model::Day::parse("2026-12-10").unwrap();
        assert!(
            matches!(
                crate::edit::create(
                    &mut ws,
                    &crate::model::CreateRequest {
                        place: None,
                        text: "Call".into(),
                        changes: Vec::new(),
                    },
                    day
                ),
                Err(crate::model::EditError::Refused { .. })
            ),
            "an inbox lode can't read isn't added to as Inbox.md"
        );
        assert!(!root.join("Inbox.md").exists());
        let task = ws.notes().next().unwrap().items[0].clone();
        let tick = crate::model::EditRequest {
            path: task.path.clone(),
            item: task.id.clone(),
            rev: task.rev.clone(),
            changes: vec![crate::model::Change::Toggle],
        };
        assert!(
            crate::edit::apply(&mut ws, &tick, day).is_ok(),
            "an inbox lode can't read doesn't stop a tick"
        );
    }

    #[test]
    fn the_inbox_is_lodes_setting_else_inbox_md() {
        let root = workspace_with("settings-inbox");
        let inbox = || {
            load(&read(&root))
                .inbox
                .path_on(crate::model::Day::parse("2026-12-09").unwrap())
                .to_string()
        };
        assert_eq!(inbox(), "Inbox.md");
        let write = |text: &str| std::fs::write(root.join(".lode.toml"), text).unwrap();
        write("inbox = \"Todo/{date}\"\n");
        assert_eq!(inbox(), "Todo/2026-12-09.md");
        write("# mine\ninbox = 'Tasks.md'\n");
        assert_eq!(inbox(), "Tasks.md");
    }
}
