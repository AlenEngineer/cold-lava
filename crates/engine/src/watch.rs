//! The file watcher: what changed under the root, as workspace paths.

use crate::mine::{LODE_TOML, OBSIDIAN};
use crate::model::RelPath;
use crate::workspace::skipped;
use notify::{Config, EventKind, RecommendedWatcher, RecursiveMode, Watcher as _};
use std::collections::HashSet;
use std::ffi::OsStr;
use std::iter;
use std::path::Path;
use std::sync::mpsc::{self, Receiver, Sender};
use std::thread;
use std::time::Duration;

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum News {
    /// This file may have been added, changed or removed.
    Path(RelPath),
    /// A `.lode.toml` or `.obsidian/` that decides what the mine holds changed, or the watcher
    /// lost track: read everything again.
    Rescan,
}

/// Keeps watching while alive.
pub struct Watcher {
    _notify: RecommendedWatcher,
}

impl Watcher {
    /// Watches `root` and everything under it, following no symlink. A change to a `.lode.toml`,
    /// or to a subfolder's `.obsidian/`, is `Rescan`; any other hidden path is not news.
    pub fn new(root: &Path) -> notify::Result<(Watcher, Receiver<News>)> {
        let root = root.canonicalize()?;
        let (heard, raw) = mpsc::channel();
        let config = Config::default().with_follow_symlinks(false);
        let mut notify = RecommendedWatcher::new(heard, config)?;
        notify.watch(&root, RecursiveMode::Recursive)?;
        let (tell, news) = mpsc::channel();
        let forwarder = thread::Builder::new().name("lode-watch".into());
        forwarder.spawn(move || forward(&root, &raw, &tell))?;
        Ok((Watcher { _notify: notify }, news))
    }
}

/// How long a batch with `Rescan` waits before it is passed on. A save that empties a
/// `.lode.toml` before writing it, or moves the old one aside first (vim does, and so does git),
/// would otherwise be read in between, and the mine would close over a file that is fine a moment
/// later. Measured with `lode watch` on a mine: without the wait, 34 of 40 move-aside saves
/// closed it; with 100 ms, none of 40 did.
const SETTLE: Duration = Duration::from_millis(100);

/// Passes on what notify heard a batch at a time (whatever arrived while the last batch was
/// passed on), each piece of news once per batch. Ends when the watcher or the receiver goes.
fn forward(root: &Path, raw: &Receiver<notify::Result<notify::Event>>, tell: &Sender<News>) {
    while let Ok(first) = raw.recv() {
        let mut batch = Vec::new();
        for heard in iter::once(first).chain(raw.try_iter()) {
            news(root, heard, &mut batch);
        }
        if batch.contains(&News::Rescan) {
            thread::sleep(SETTLE);
            for heard in raw.try_iter() {
                news(root, heard, &mut batch);
            }
        }
        let mut told = HashSet::new();
        for news in batch {
            if told.insert(news.clone()) && tell.send(news).is_err() {
                return;
            }
        }
    }
}

/// Adds to `batch` the news in what notify heard.
fn news(root: &Path, heard: notify::Result<notify::Event>, batch: &mut Vec<News>) {
    match heard {
        Err(_) => batch.push(News::Rescan),
        Ok(event) if event.need_rescan() => batch.push(News::Rescan),
        // Opening and reading files (lode's own reads among them) change nothing.
        Ok(event) if matches!(event.kind, EventKind::Access(_)) => {}
        Ok(event) => {
            for path in &event.paths {
                if path.strip_prefix(root).is_ok_and(decides) {
                    batch.push(News::Rescan);
                } else if let Some(path) = RelPath::from_fs(root, path) {
                    batch.push(News::Path(path));
                }
            }
        }
    }
}

/// Whether `rel`, a path under the root, decides what the mine holds: the root's `.lode.toml`, or
/// a subfolder's `.lode.toml` or `.obsidian/`, which leaves that folder out. One in a skipped
/// folder decides nothing, and the root's `.obsidian/` changes nothing beside its `.lode.toml`.
fn decides(rel: &Path) -> bool {
    let (Some(name), Some(folder)) = (rel.file_name(), rel.parent()) else {
        return false;
    };
    let named = |part: &OsStr| part.to_str().is_some_and(|name| !skipped(name));
    let in_subfolder = folder.components().next().is_some();
    folder.iter().all(named) && (name == LODE_TOML || (name == OBSIDIAN && in_subfolder))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::time::Instant;

    #[test]
    fn hears_changes_by_their_workspace_paths() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join(format!(
            "../../target/tmp-tests/watch-{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join(".git")).unwrap();
        fs::create_dir_all(dir.join("sub")).unwrap();
        fs::create_dir_all(dir.join("Vault")).unwrap();
        fs::write(dir.join("old.md"), "").unwrap();
        let (_watcher, news) = Watcher::new(&dir).unwrap();

        fs::write(dir.join(".git/HEAD"), "").unwrap();
        fs::rename(dir.join("old.md"), dir.join("new.md")).unwrap();
        fs::write(dir.join("note.md"), "# Note\n").unwrap();

        let want = ["old.md", "new.md", "note.md"].map(|p| News::Path(RelPath::new(p).unwrap()));
        let want = HashSet::from(want);
        let mut heard = HashSet::new();
        let deadline = Instant::now() + Duration::from_secs(2);
        while !want.is_subset(&heard) {
            let left = deadline.saturating_duration_since(Instant::now());
            let Ok(news) = news.recv_timeout(left) else {
                panic!("in 2 s heard only {heard:?}");
            };
            heard.insert(news);
        }
        assert!(
            !heard.contains(&News::Rescan),
            "a hidden folder is not news"
        );

        // A folder's own .lode.toml or .obsidian/ changes what the mine holds.
        for path in ["sub/.lode.toml", "Vault/.obsidian/"] {
            while news.recv_timeout(Duration::from_millis(300)).is_ok() {}
            match path.strip_suffix('/') {
                Some(folder) => fs::create_dir(dir.join(folder)).unwrap(),
                None => fs::write(dir.join(path), "format = 1\n").unwrap(),
            }
            let deadline = Instant::now() + Duration::from_secs(2);
            loop {
                let left = deadline.saturating_duration_since(Instant::now());
                match news.recv_timeout(left) {
                    Ok(News::Rescan) => break,
                    Ok(_) => {}
                    Err(_) => panic!("{path} made, and no rescan"),
                }
            }
        }
        let _ = fs::remove_dir_all(&dir);
    }
}
