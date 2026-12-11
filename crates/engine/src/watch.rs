//! The file watcher: what changed under the root, as workspace paths.

use crate::model::RelPath;
use notify::{Config, EventKind, RecommendedWatcher, RecursiveMode, Watcher as _};
use std::collections::HashSet;
use std::iter;
use std::path::Path;
use std::sync::mpsc::{self, Receiver, Sender};
use std::thread;

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum News {
    /// This file may have been added, changed or removed.
    Path(RelPath),
    /// `.lode.toml` changed or the watcher lost track: read everything again.
    Rescan,
}

/// Keeps watching while alive.
pub struct Watcher {
    _notify: RecommendedWatcher,
}

impl Watcher {
    /// Watches `root` and everything under it, following no symlink. A change to `.lode.toml`
    /// is `Rescan`; any other hidden path is not news.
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

/// Passes on what notify heard a batch at a time (whatever arrived while the last batch was
/// passed on), each piece of news once per batch. Ends when the watcher or the receiver goes.
fn forward(root: &Path, raw: &Receiver<notify::Result<notify::Event>>, tell: &Sender<News>) {
    let settings_file = |rel: &Path| rel == Path::new(".lode.toml");
    while let Ok(first) = raw.recv() {
        let mut batch = Vec::new();
        for heard in iter::once(first).chain(raw.try_iter()) {
            match heard {
                Err(_) => batch.push(News::Rescan),
                Ok(event) if event.need_rescan() => batch.push(News::Rescan),
                // Opening and reading files (lode's own reads among them) change nothing.
                Ok(event) if matches!(event.kind, EventKind::Access(_)) => {}
                Ok(event) => {
                    for path in &event.paths {
                        if path.strip_prefix(root).is_ok_and(settings_file) {
                            batch.push(News::Rescan);
                        } else if let Some(path) = RelPath::from_fs(root, path) {
                            batch.push(News::Path(path));
                        }
                    }
                }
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

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::time::{Duration, Instant};

    #[test]
    fn hears_changes_by_their_workspace_paths() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join(format!(
            "../../target/tmp-tests/watch-{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join(".git")).unwrap();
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
        let _ = fs::remove_dir_all(&dir);
    }
}
