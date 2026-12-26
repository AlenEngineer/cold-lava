//! The open workspace, and the thread that keeps it in step with its files.

use lode_engine::mine::Unopened;
use lode_engine::watch::{News, Watcher};
use lode_engine::{Event, Workspace};
use serde::Serialize;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::Path;
use std::sync::mpsc::Receiver;
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::thread;
use tauri::{AppHandle, Emitter, Manager};

/// Sent to the UI with the `Event`s the watcher's news made.
const CHANGED: &str = "workspace-changed";

/// Sent to the UI with why, an `Unopened`, when the open workspace stops opening (its `.lode.toml`
/// broke, went, or lost `format = 1`). It is closed: nothing more is read from it or written to it.
const CLOSED: &str = "workspace-closed";

/// What the UI is told about the workspace it opened.
#[derive(Serialize)]
pub struct Opened {
    pub root: String,
    pub name: String,
    /// Why changes other programs make won't show until the workspace is opened again.
    pub unwatched: Option<String>,
    /// Why the next start won't open this workspace by itself.
    pub unremembered: Option<String>,
}

/// Why a mine didn't open: the engine's refusal, whose kind the UI goes by to offer a way on, or
/// anything else, in words.
#[derive(Serialize)]
#[serde(untagged)]
pub enum NotOpened {
    Unopened(Unopened),
    Failed(String),
}

impl From<Unopened> for NotOpened {
    fn from(why: Unopened) -> NotOpened {
        NotOpened::Unopened(why)
    }
}

impl From<String> for NotOpened {
    fn from(why: String) -> NotOpened {
        NotOpened::Failed(why)
    }
}

#[derive(Default)]
pub struct Live(Mutex<Option<Open>>);

/// A workspace and the watcher that feeds it, replaced together.
struct Open {
    ws: Workspace,
    /// Watches while held.
    _watcher: Option<Watcher>,
    /// Which opening this is: the thread of an earlier one stops instead of feeding this one.
    id: u64,
}

impl Live {
    /// Opens the workspace at `root` in place of the one open now, names it in the window's
    /// title, and follows its files.
    pub fn open(&self, app: &AppHandle, root: &Path) -> Result<Opened, NotOpened> {
        let (ws, watching) = catch(|| {
            // Watch first, so a file changed while the scan runs is read again after it.
            let watching = Watcher::new(root);
            Workspace::open(root).map(|mut ws| {
                lode_engine::history::start(&mut ws);
                (ws, watching)
            })
        })??;
        let opened = Opened {
            root: root.to_string_lossy().into_owned(),
            name: folder_name(root),
            unwatched: watching.as_ref().err().map(ToString::to_string),
            unremembered: None,
        };
        let (watcher, news) = watching.ok().unzip();
        let id = {
            let mut open = self.lock();
            let id = open.as_ref().map_or(0, |open| open.id + 1);
            *open = Some(Open {
                ws,
                _watcher: watcher,
                id,
            });
            id
        };
        if let Some(news) = news {
            let app = app.clone();
            thread::spawn(move || follow(&app, &news, id));
        }
        title(app, Some(&opened.name));
        Ok(opened)
    }

    /// Runs `f` on the open workspace. The error is said to the person: no workspace is open,
    /// or the engine failed.
    pub fn with<T>(&self, f: impl FnOnce(&mut Workspace) -> T) -> Result<T, String> {
        let mut open = self.lock();
        let open = open.as_mut().ok_or("No workspace is open.")?;
        catch(|| f(&mut open.ws))
    }

    /// Applies news to opening `id`: what changed, or why the workspace no longer opens, which
    /// closes it. `None` once another workspace is open, or this one closed.
    fn heard(&self, id: u64, news: Vec<News>) -> Option<Result<Vec<Event>, Unopened>> {
        let mut open = self.lock();
        let opened = open.as_mut().filter(|open| open.id == id)?;
        match catch(|| opened.ws.heard(news)) {
            Ok(Ok(events)) => Some(Ok(events)),
            Ok(Err(unopened)) => {
                *open = None;
                Some(Err(unopened))
            }
            // A bug in the engine: the window misses this change until the next one, and stderr
            // says why.
            Err(bug) => {
                eprintln!("lode: {bug}");
                Some(Ok(Vec::new()))
            }
        }
    }

    fn lock(&self) -> MutexGuard<'_, Option<Open>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// The folder's own name, which is the mine's: the person names the folder.
pub fn folder_name(root: &Path) -> String {
    root.file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default()
}

/// Names the open mine in the window's title, or only lode once none is open.
fn title(app: &AppHandle, mine: Option<&str>) {
    let title = mine.map_or_else(|| "lode".into(), |name| format!("{name} – lode"));
    if let Some(window) = app.get_webview_window("main") {
        // The title only repeats the folder name the sidebar shows; a window without one is fine.
        let _ = window.set_title(&title);
    }
}

/// Applies the watcher's news a burst at a time, and tells the UI what changed, or that the
/// workspace closed.
fn follow(app: &AppHandle, news: &Receiver<News>, id: u64) {
    let live = app.state::<Live>();
    while let Ok(first) = news.recv() {
        let burst = std::iter::once(first).chain(news.try_iter()).collect();
        // A window that can't be told shows the old view until it is next told; stderr says so.
        match live.heard(id, burst) {
            None => return,
            Some(Err(why)) => {
                title(app, None);
                if let Err(e) = app.emit(CLOSED, &why) {
                    eprintln!("lode: couldn't tell the window the workspace closed: {e}");
                }
                return;
            }
            Some(Ok(events)) => {
                if !events.is_empty()
                    && let Err(e) = app.emit(CHANGED, events)
                {
                    eprintln!("lode: couldn't tell the window what changed: {e}");
                }
            }
        }
    }
}

/// A panic in the engine as an answer. Tauri leaves a command that panics unanswered, and the
/// UI would wait on it forever.
fn catch<T>(f: impl FnOnce() -> T) -> Result<T, String> {
    catch_unwind(AssertUnwindSafe(f)).map_err(|panic| {
        let why = panic
            .downcast_ref::<&str>()
            .map(|s| s.to_string())
            .or_else(|| panic.downcast_ref::<String>().cloned())
            .unwrap_or_default();
        format!("lode hit a bug: {why}")
    })
}
