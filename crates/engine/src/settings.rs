//! The workspace's settings, from lode's own `.lode.toml`.

use crate::model::{Inbox, RelPath, Settings};
use serde::Deserialize;
use std::fs;
use std::path::Path;

/// Never fails: a missing file gives the defaults, and one lode can't read or follow gives them
/// too, with what went wrong in `Settings::unread` so a client can say so.
pub fn load(root: &Path) -> Settings {
    let mut unread = Vec::new();
    let inbox = inbox(root, &mut unread).unwrap_or_default();
    Settings { inbox, unread }
}

/// Whether `.lode.toml` says `format = 1`, which makes the folder a mine (docs/mine.md). A file
/// lode can't read doesn't make it one; `load` reports why.
pub(crate) fn is_mine(root: &Path) -> bool {
    fs::read_to_string(root.join(".lode.toml"))
        .ok()
        .and_then(|text| text.parse::<toml::Table>().ok())
        .is_some_and(|table| table.get("format") == Some(&toml::Value::Integer(1)))
}

/// `.lode.toml`.
#[derive(Deserialize)]
struct Lode {
    inbox: Option<String>,
}

/// `.lode.toml`'s `inbox`: `inbox = "Inbox.md"` is one note, `inbox = "Journal/{date}.md"` one a
/// day, and `.md` is added to a path without it. `None` when there is no file or it sets none, or
/// when lode can't read it, which then goes in `unread`.
fn inbox(root: &Path, unread: &mut Vec<String>) -> Option<Inbox> {
    let bytes = match fs::read(root.join(".lode.toml")) {
        Ok(bytes) => bytes,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return None,
        Err(e) => {
            unread.push(format!(".lode.toml: {e}"));
            return None;
        }
    };
    let lode = std::str::from_utf8(&bytes)
        .map_err(|e| e.to_string())
        .and_then(|text| toml::from_str::<Lode>(text).map_err(|e| e.to_string()));
    let path = match lode {
        Ok(lode) => lode.inbox?,
        Err(e) => {
            unread.push(format!(".lode.toml: {e}"));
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
        std::fs::write(root.join(".lode.toml"), "inbox = 3\n").unwrap();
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
            load(&root)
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
