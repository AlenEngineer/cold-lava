//! What happened to the notes, and when: moments appended to `.lode/history/<machine>.jsonl`,
//! read back as activity.
//!
//! A workspace records once `start` is called on it: the scan catches up on what changed while
//! lode wasn't running, and every change lode reads afterwards (an edit, the watcher's news) is
//! logged as it happens. A workspace opened only to read writes nothing.

// A new kind of moment or source is decided at each match here, never taken for another (#646).
#![deny(clippy::wildcard_enum_match_arm)]

use crate::model::{
    Activity, DayActivity, FileSeen, Happened, ItemKind, Moment, Note, NoteActivity, NoteKey,
    RelPath, Source, Status, fnv,
};
use crate::workspace::{Workspace, par_map};
use crate::write;
use chrono::{DateTime, Local, SecondsFormat, TimeZone};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::fs;
use std::path::Path;

pub(crate) const FOLDER: &str = ".lode/history";

/// The log in `FOLDER` that backfill makes from the git history; every other log is a machine's.
pub(crate) const GIT: &str = "git.jsonl";

/// Shapes are this many slots; two files whose shapes share `NEAR` of them are near-identical.
const SLOTS: usize = 8;
const NEAR: usize = 6;

/// Whether a workspace's history is being kept, and what this process knows of it.
pub(crate) enum History {
    Recording(Box<Log>),
    /// A log couldn't be read: catching up without it would log every note as new again.
    Stopped {
        why: String,
    },
}

/// The history as this process knows it, and where it appends.
pub(crate) struct Log {
    path: String,
    state: State,
    /// Why the last moment couldn't be written to the log, until one is.
    unkept: Option<String>,
}

/// Replays the log, catches up on what changed while lode wasn't running, and logs every change
/// the workspace reads from now on. Running it again adds nothing for what is already logged.
///
/// A log it can't read at all leaves the workspace not recording, and `unkept` says why; the
/// workspace starts again at the next change it hears.
pub fn start(ws: &mut Workspace) {
    let machine = machine();
    let (state, _, problems) = replay(ws.root(), &machine);
    if let Some(unread) = problems.unread {
        let why = format!("{unread}, so lode keeps no history until it can");
        ws.history = Some(History::Stopped { why });
        return;
    }
    let mut log = Log {
        path: format!("{FOLDER}/{machine}.jsonl"),
        state,
        unkept: None,
    };
    log.catch_up(ws.root(), ws.notes().map(|note| &note.path));
    ws.history = Some(History::Recording(Box::new(log)));
}

/// Why what happens to the notes isn't being kept, when it isn't: a log lode couldn't read, or
/// the last moment it couldn't write. Without a subject, for a client to say after a change.
pub fn unkept(ws: &Workspace) -> Option<&str> {
    match ws.history.as_ref()? {
        History::Recording(log) => log.unkept.as_deref(),
        History::Stopped { why } => Some(why),
    }
}

/// The day each task was added, by the note it is in now and its text: the first add any log
/// saw since a task with those words was last done there (a done no later add follows doesn't
/// count: a tick taken back logs nothing), so a task written again after one was done is new, and
/// a machine that met the task later, by a sync, doesn't make it younger. A task whose words
/// changed since it was added has no day. Read from the recording's own state, else from the
/// logs. `Err` says why when a log can't be read, since every day it gave would be a guess.
pub fn added(ws: &Workspace) -> Result<HashMap<(RelPath, String), crate::Day>, String> {
    let read;
    let state = match &ws.history {
        Some(History::Recording(log)) => &log.state,
        Some(History::Stopped { why }) => return Err(why.clone()),
        None => {
            let (state, _, problems) = replay(ws.root(), &machine());
            if let Some(unread) = problems.unread {
                return Err(unread);
            }
            read = state;
            &read
        }
    };
    let mut by_task: HashMap<(RelPath, &String), Vec<(i64, Seen)>> = HashMap::new();
    for (text, moments) in &state.tasks {
        for (key, secs, what) in moments {
            let note = state.find(key);
            if let Some(path) = state.chains.get(&note).and_then(|chain| chain.path.clone()) {
                let task = by_task.entry((path, text)).or_default();
                task.push((*secs, *what));
            }
        }
    }
    // The latest add, the last done at or before it (a done no add follows was taken back), and
    // the first add from that done on.
    let days = by_task.into_iter().filter_map(|((path, text), moments)| {
        let when = |what: Seen| moments.iter().filter(move |m| m.1 == what).map(|m| m.0);
        let latest = when(Seen::Added).max()?;
        let last_done = when(Seen::Done).filter(|secs| *secs <= latest).max();
        let first = when(Seen::Added)
            .filter(|secs| last_done.is_none_or(|done| *secs >= done))
            .min()?;
        let day = crate::Day::from(local(first).date_naive());
        Some(((path, text.clone()), day))
    });
    Ok(days.collect())
}

/// Logs that the note at `path` was opened in lode; when the workspace isn't recording, nothing
/// is, and `unkept` says why. `Err` when there is no note at `path`.
pub fn opened(ws: &mut Workspace, path: &RelPath) -> Result<(), String> {
    if ws.note(path).is_none() {
        return Err(format!("no note {path} in the workspace"));
    }
    let root = ws.root().to_path_buf();
    if let Some(History::Recording(log)) = &mut ws.history
        && let Some(key) = log.state.at(path)
    {
        let what = Happened::Opened { path: path.clone() };
        log.append(&root, now(), key, Source::Live, None, what);
    }
    Ok(())
}

/// The workspace's history read back from every log in it, this machine's and others'. Without
/// a whole log every count and date would be made up, so a log lode can't read gives no days
/// and no notes, only why.
pub fn activity(ws: &Workspace) -> Activity {
    let (state, moments, read) = replay(ws.root(), &machine());
    let mut problems = Vec::new();
    let git = crate::backfill::in_repo(ws.root()).unwrap_or_else(|why| {
        problems.push(format!("{why}, so lode can't read this folder's commits"));
        false
    });
    if let Some(unread) = read.unread {
        problems.push(format!("{unread}, so lode shows no history until it can"));
        return Activity {
            days: Vec::new(),
            notes: Vec::new(),
            git,
            problems,
        };
    }
    problems.extend(read.passed);
    problems.extend(unkept(ws).map(str::to_owned));
    let mut days: BTreeMap<String, Day> = BTreeMap::new();
    let mut lives: HashMap<NoteKey, Life> = HashMap::new();
    // A note met by two chains (a scan, then the commits) was made once: on the earliest day.
    let mut born: HashMap<NoteKey, i64> = HashMap::new();
    for (secs, moment) in &moments {
        if let Happened::Created { .. } = moment.what {
            let born = born.entry(state.find(&moment.note)).or_insert(*secs);
            *born = (*born).min(*secs);
        }
    }
    // Offsets, and the moments they change, fall on whole quarter hours: a quarter hour's
    // moments are all on one local day.
    let mut quarter: Option<(i64, String)> = None;
    for (secs, moment) in &moments {
        let key = state.find(&moment.note);
        let date = match &quarter {
            Some((q, date)) if *q == secs.div_euclid(900) => date.clone(),
            _ => {
                let date = local(*secs).format("%Y-%m-%d").to_string();
                quarter = Some((secs.div_euclid(900), date.clone()));
                date
            }
        };
        let day = days.entry(date.clone()).or_default();
        let life = lives.entry(key.clone()).or_default();
        life.first = Some(life.first.map_or(*secs, |first| first.min(*secs)));
        match &moment.what {
            Happened::Created { .. } => {
                if born.get(&key) == Some(secs) {
                    day.created.insert(key);
                }
                life.changed = life.changed.max(Some(*secs));
                life.days.insert(date);
            }
            Happened::Changed { .. } => {
                day.changed.insert(key);
                life.changed = life.changed.max(Some(*secs));
                life.days.insert(date);
            }
            Happened::Opened { .. } => {
                day.opened.insert(key);
                life.opened = life.opened.max(Some(*secs));
            }
            Happened::TaskDone { text, .. } => {
                day.done.insert((key, text.clone()));
            }
            Happened::TaskAdded { text, .. } => {
                day.added.insert((key, text.clone()));
            }
            Happened::Renamed { .. } | Happened::Removed { .. } | Happened::Restored { .. } => {}
        }
    }
    let count = |n: usize| u32::try_from(n).unwrap_or(u32::MAX);
    let days = days.into_iter().map(|(date, day)| DayActivity {
        date,
        created: count(day.created.len()),
        changed: count(day.changed.len()),
        opened: count(day.opened.len()),
        tasks_done: count(day.done.len()),
        tasks_added: count(day.added.len()),
    });
    let notes = ws.notes().map(|note| {
        let modified = meta(ws.root(), &note.path).map_or(0, |meta| meta.modified);
        let key = state.at(&note.path);
        let life = key.as_ref().and_then(|key| lives.get(key));
        let first = life.and_then(|life| life.first).unwrap_or(modified);
        NoteActivity {
            key: key
                .unwrap_or_else(|| NoteKey(format!("{:016x}", fnv(note.path.as_str().as_bytes())))),
            path: note.path.clone(),
            first: stamp(first),
            changed: stamp(life.and_then(|life| life.changed).unwrap_or(modified)),
            opened: life.and_then(|life| life.opened).map(stamp),
            days_changed: life.map_or(0, |life| count(life.days.len())),
        }
    });
    Activity {
        days: days.collect(),
        notes: notes.collect(),
        git,
        problems,
    }
}

/// What one day holds, each counted once however many sources saw it.
#[derive(Default)]
struct Day {
    created: BTreeSet<NoteKey>,
    changed: BTreeSet<NoteKey>,
    opened: BTreeSet<NoteKey>,
    done: BTreeSet<(NoteKey, String)>,
    added: BTreeSet<(NoteKey, String)>,
}

#[derive(Default)]
struct Life {
    first: Option<i64>,
    changed: Option<i64>,
    opened: Option<i64>,
    days: BTreeSet<String>,
}

/// What lode's own edit did to a note's identity, so `settle` doesn't have to guess from inode
/// or shape: a rename pairs `from` with `to`, and undoing a delete restores the note `key` at
/// `path`.
pub(crate) enum Known {
    /// Nothing known beyond what the files show (watcher, scan, ordinary edits).
    None,
    /// `rename_note` or `edit::undo` moved `from` to `to` without editing its text.
    Renamed { from: RelPath, to: RelPath },
    /// `edit::undo` recreated these deleted paths with the history key each had before removal.
    Restored(Vec<(RelPath, NoteKey)>),
}

impl Log {
    /// The history key of the note currently at `path`, if known.
    pub(crate) fn at(&self, path: &RelPath) -> Option<NoteKey> {
        self.state.at(path)
    }

    /// What the workspace's reads did to the notes at these paths, given each note as it was
    /// before: a removed note and a new one in the same batch are one note that moved, when
    /// `known` says so or it is the same file or near-identical text.
    pub(crate) fn noted(
        &mut self,
        root: &Path,
        notes: &BTreeMap<RelPath, Note>,
        before: Vec<(RelPath, Option<Note>)>,
        known: &Known,
    ) {
        let at = now();
        let (mut gone, mut came, mut was) = (Vec::new(), Vec::new(), HashMap::new());
        for (path, old) in before {
            let key = self.state.at(&path);
            match (old, notes.get(&path), key) {
                (Some(old), None, Some(key)) => {
                    gone.push((path.clone(), key));
                    was.insert(path, old);
                }
                (old, Some(new), Some(key)) => {
                    let seen = seen(root, &path, meta(root, &path).as_ref());
                    let what = Happened::Changed { path: path.clone() };
                    self.append(root, at, key.clone(), Source::Live, seen, what);
                    for what in tasks(&path, old.as_ref(), new) {
                        self.append(root, at, key.clone(), Source::Live, None, what);
                    }
                }
                (_, Some(_), None) => came.extend(meta(root, &path).map(|meta| (path, meta))),
                (_, None, _) => {}
            }
        }
        for (path, key, from) in self.settle(root, gone, came, Source::Live, at, known) {
            let Some(new) = notes.get(&path) else {
                continue;
            };
            let happened = match from {
                None => tasks(&path, None, new),
                // An item's id goes by its note's path, so the old note is set beside the new
                // text read as if it were still at the old path. A note that went again since
                // it was read is the next news.
                Some(from) => match (
                    was.get(&from),
                    crate::workspace::note_as(root, &path, &from),
                ) {
                    (Some(old), Some(new)) => tasks(&path, Some(old), &new),
                    _ => Vec::new(),
                },
            };
            for what in happened {
                self.append(root, at, key.clone(), Source::Live, None, what);
            }
        }
    }

    /// Logs what the files say happened while lode wasn't watching: a note at a path the log
    /// doesn't know moved there or is new, a note this machine saw that is gone was removed,
    /// and a note whose file is newer than anything logged for it changed, at its modified
    /// time.
    fn catch_up<'a>(&mut self, root: &Path, paths: impl Iterator<Item = &'a RelPath>) {
        let at = now();
        let paths: BTreeSet<&RelPath> = paths.collect();
        let came = paths.iter().filter(|path| self.state.at(path).is_none());
        let came: Vec<(RelPath, Meta)> = came
            .filter_map(|path| meta(root, path).map(|meta| ((*path).clone(), meta)))
            .collect();
        let gone = self.state.chains.iter().filter_map(|(key, chain)| {
            let path = chain.path.as_ref()?;
            let here = chain.here.as_ref() == Some(path);
            (here && !paths.contains(path)).then(|| (path.clone(), key.clone()))
        });
        let mut gone: Vec<(RelPath, NoteKey)> = gone.collect();
        gone.sort();
        self.settle(root, gone, came, Source::Scan, at, &Known::None);
        for path in paths {
            let (Some(key), Some(meta)) = (self.state.at(path), meta(root, path)) else {
                continue;
            };
            let latest = self.state.chains.get(&key).and_then(|chain| chain.latest);
            if latest.is_none_or(|latest| meta.modified > latest) {
                let seen = seen(root, path, Some(&meta));
                let what = Happened::Changed { path: path.clone() };
                self.append(root, meta.modified, key, Source::Scan, seen, what);
            }
        }
    }

    /// Logs the notes that went and came: a pair that is one note moved is `Renamed`, one `known`
    /// to be put back where it was removed from is `Restored`, and whatever is left was removed or
    /// is new. Each note that is new or moved, with its key and, when it moved, where from: one
    /// restored has the text it had, so nothing happened to its tasks.
    fn settle(
        &mut self,
        root: &Path,
        gone: Vec<(RelPath, NoteKey)>,
        came: Vec<(RelPath, Meta)>,
        source: Source,
        at: i64,
        known: &Known,
    ) -> Vec<(RelPath, NoteKey, Option<RelPath>)> {
        let came: Vec<(RelPath, Meta, Option<FileSeen>)> = came
            .into_iter()
            .map(|(path, meta)| {
                let seen = seen(root, &path, Some(&meta));
                (path, meta, seen)
            })
            .collect();
        let pairs = self.pair(&gone, &came, known);
        let mut came_as = Vec::new();
        for (c, (path, meta, seen)) in came.into_iter().enumerate() {
            if let Some(&(g, _)) = pairs.iter().find(|(_, paired)| *paired == c) {
                let (from, key) = &gone[g];
                let before = self
                    .state
                    .chains
                    .get(key)
                    .and_then(|chain| chain.file.as_ref()?.shape.clone());
                let edited = !matches!(known, Known::Renamed { .. })
                    && seen.as_ref().and_then(|seen| seen.shape.clone()) != before;
                let what = Happened::Renamed {
                    from: from.clone(),
                    to: path.clone(),
                };
                self.append(root, at, key.clone(), source, seen.clone(), what);
                // A scan finds an edit by the file's time instead, after this.
                if edited && source == Source::Live {
                    let what = Happened::Changed { path: path.clone() };
                    self.append(root, at, key.clone(), source, seen, what);
                }
                came_as.push((path, key.clone(), Some(from.clone())));
                continue;
            }
            if let Known::Restored(restored) = known
                && let Some((_, wanted)) = restored.iter().find(|(p, _)| p == &path)
                && let Some(key) = self.state.removed_key(wanted)
            {
                let what = Happened::Restored { path };
                self.append(root, at, key, source, seen, what);
                continue;
            }
            let key = mint(&path, at);
            let born = match source {
                Source::Scan => meta
                    .born
                    .map_or(meta.modified, |born| born.min(meta.modified)),
                Source::Live | Source::Git => at,
            };
            let what = Happened::Created { path: path.clone() };
            self.append(root, born, key.clone(), source, seen, what);
            came_as.push((path, key, None));
        }
        for (g, (path, key)) in gone.into_iter().enumerate() {
            if !pairs.iter().any(|(paired, _)| *paired == g) {
                let what = Happened::Removed { path };
                self.append(root, at, key, source, None, what);
            }
        }
        came_as
    }

    /// Which note that went is which that came: what `known` already pairs first, then the same
    /// file on this machine, then near-identical text when only one note on each side matches.
    fn pair(
        &self,
        gone: &[(RelPath, NoteKey)],
        came: &[(RelPath, Meta, Option<FileSeen>)],
        known: &Known,
    ) -> Vec<(usize, usize)> {
        let mut pairs: Vec<(usize, usize)> = Vec::new();
        if let Known::Renamed { from, to } = known
            && let (Some(g), Some(c)) = (
                gone.iter().position(|(path, _)| path == from),
                came.iter().position(|(path, _, _)| path == to),
            )
        {
            pairs.push((g, c));
        }
        let shape = |g: usize| {
            let chain = self.state.chains.get(&gone[g].1);
            chain.and_then(|chain| chain.file.as_ref()?.shape.as_deref())
        };
        let near = |g: usize, c: usize| {
            let seen = came[c].2.as_ref().and_then(|seen| seen.shape.as_deref());
            matches!((shape(g), seen), (Some(a), Some(b)) if alike(a, b))
        };
        for (c, (_, meta, _)) in came.iter().enumerate() {
            let key = meta.id.as_ref().and_then(|id| self.state.files.get(id));
            let Some(key) = key.map(|key| self.state.find(key)) else {
                continue;
            };
            let g = gone.iter().position(|(_, gone)| *gone == key);
            // An id that isn't unique says the same note only when the text is alike too.
            let g = g.filter(|&g| meta.unique || near(g, c));
            if let Some(g) = g.filter(|g| !pairs.iter().any(|(paired, _)| paired == g)) {
                pairs.push((g, c));
            }
        }
        let open_g: Vec<usize> = (0..gone.len())
            .filter(|g| !pairs.iter().any(|(paired, _)| paired == g))
            .collect();
        let open_c: Vec<usize> = (0..came.len())
            .filter(|c| !pairs.iter().any(|(_, paired)| paired == c))
            .collect();
        for &c in &open_c {
            let matches: Vec<usize> = open_g.iter().copied().filter(|&g| near(g, c)).collect();
            if let [g] = matches[..]
                && open_c.iter().filter(|&&other| near(g, other)).count() == 1
            {
                pairs.push((g, c));
            }
        }
        pairs
    }

    fn append(
        &mut self,
        root: &Path,
        at: i64,
        note: NoteKey,
        source: Source,
        file: Option<FileSeen>,
        what: Happened,
    ) {
        let moment = Moment {
            at: stamp(at),
            note,
            source,
            file,
            what,
        };
        self.state.apply(&moment, at, true);
        // A vault lode can't write to still reads: the moment is only not kept, and `activity`
        // says so.
        let line = serde_json::to_string(&moment).map_err(|e| e.to_string());
        let kept = line.and_then(|line| {
            write::append(root, &self.path, format!("{line}\n").as_bytes())
                .map_err(|e| e.to_string())
        });
        self.unkept = kept.err().map(|e| {
            format!(
                "couldn't write to {}, so what happens isn't kept: {e}",
                self.path
            )
        });
    }
}

/// The tasks a change to a note finished or wrote, by id: the one rule for the live log and
/// the git history, so `activity` counts a task the same whichever source saw it. A task whose
/// words changed reads as a new id, so only as many tasks count as added as the note gained,
/// and a task new to the note isn't counted done.
pub(crate) fn tasks(path: &RelPath, old: Option<&Note>, new: &Note) -> Vec<Happened> {
    let was: HashMap<_, _> = old
        .iter()
        .flat_map(|note| &note.items)
        .filter(|item| item.kind == ItemKind::Task)
        .map(|item| (&item.id, item.state))
        .collect();
    let now: Vec<_> = (new.items.iter())
        .filter(|item| item.kind == ItemKind::Task)
        .collect();
    let mut gained = now.len().saturating_sub(was.len());
    let mut moments = Vec::new();
    for item in now {
        let (path, text) = (path.clone(), item.text.clone());
        match was.get(&item.id) {
            Some(state) if *state != Some(Status::Done) => {
                if item.state == Some(Status::Done) {
                    moments.push(Happened::TaskDone { path, text });
                }
            }
            Some(_) => {}
            None if gained > 0 => {
                gained -= 1;
                moments.push(Happened::TaskAdded { path, text });
            }
            None => {}
        }
    }
    moments
}

/// Every key the log has used, which note each is, and where each note is now.
#[derive(Default)]
struct State {
    /// Each key's link toward the key that stands for its note; a note's own key is absent.
    parent: HashMap<NoteKey, NoteKey>,
    /// By the key that stands for the note.
    chains: HashMap<NoteKey, Chain>,
    /// The note at each path where one is now.
    alive: HashMap<RelPath, NoteKey>,
    /// This machine's file ids, with the key last logged with each.
    files: HashMap<String, NoteKey>,
    /// Each task text the logs saw added or done: the key it was logged under, when, and which.
    tasks: HashMap<String, Vec<(NoteKey, i64, Seen)>>,
}

/// What the logs saw happen to a task, for `added`.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Seen {
    Added,
    Done,
}

#[derive(Default)]
struct Chain {
    path: Option<RelPath>,
    /// Where this machine's log last put the note: a scan here removes only what it saw.
    here: Option<RelPath>,
    /// What lode last saw of the file; `None` for a note only the git history has met.
    file: Option<FileSeen>,
    /// The last time it was made, changed or restored, or had a task done or added.
    latest: Option<i64>,
}

impl State {
    fn find(&self, key: &NoteKey) -> NoteKey {
        let mut key = key;
        while let Some(up) = self.parent.get(key) {
            key = up;
        }
        key.clone()
    }

    fn at(&self, path: &RelPath) -> Option<NoteKey> {
        self.alive.get(path).cloned()
    }

    /// The chain `key` belongs to, when it is currently removed (not alive at any path).
    fn removed_key(&self, key: &NoteKey) -> Option<NoteKey> {
        let key = self.find(key);
        let chain = self.chains.get(&key)?;
        chain.path.is_none().then_some(key)
    }

    /// Plays one moment, `own` when this machine logged it.
    ///
    /// A key is one note's chain of moments. A chain that arrives at a path where another
    /// note is now (its first moment there, or a rename to there) is that note: so the chain
    /// `git.jsonl` builds from commits, which ends at a path with no `Removed`, continues as
    /// the live chain whose first path that is, and two machines that each met a note before
    /// their logs synced keep one note. The chain the replay met first stands for the note.
    fn apply(&mut self, moment: &Moment, secs: i64, own: bool) {
        let key = &moment.note;
        if !self.chains.contains_key(key) && !self.parent.contains_key(key) {
            self.chains.insert(key.clone(), Chain::default());
        }
        let task = match &moment.what {
            Happened::TaskAdded { text, .. } => Some((text, Seen::Added)),
            Happened::TaskDone { text, .. } => Some((text, Seen::Done)),
            Happened::Created { .. }
            | Happened::Changed { .. }
            | Happened::Renamed { .. }
            | Happened::Removed { .. }
            | Happened::Restored { .. }
            | Happened::Opened { .. } => None,
        };
        if let Some((text, what)) = task {
            let logged = self.tasks.entry(text.clone()).or_default();
            logged.push((key.clone(), secs, what));
        }
        let note = self.find(key);
        match &moment.what {
            Happened::Renamed { to, .. } => self.place(&note, to),
            Happened::Removed { .. } => {
                if let Some(path) = self.chains.get_mut(&note).and_then(|c| c.path.take())
                    && self.alive.get(&path) == Some(&note)
                {
                    self.alive.remove(&path);
                }
            }
            Happened::Created { path }
            | Happened::Changed { path }
            | Happened::Restored { path }
            | Happened::Opened { path }
            | Happened::TaskDone { path, .. }
            | Happened::TaskAdded { path, .. } => {
                if self.chains.get(&note).is_some_and(|c| c.path.is_none()) {
                    self.place(&note, path);
                }
            }
        }
        let note = self.find(key);
        let Some(chain) = self.chains.get_mut(&note) else {
            return;
        };
        let change = match &moment.what {
            Happened::Created { .. }
            | Happened::Changed { .. }
            | Happened::Restored { .. }
            | Happened::TaskDone { .. }
            | Happened::TaskAdded { .. } => true,
            Happened::Opened { .. } | Happened::Renamed { .. } | Happened::Removed { .. } => false,
        };
        if change {
            chain.latest = chain.latest.max(Some(secs));
        }
        if let Some(seen) = &moment.file {
            chain.file = Some(seen.clone());
            if let Some(id) = seen.id.clone().filter(|_| own) {
                self.files.insert(id, key.clone());
            }
        }
        if own {
            chain.here = chain.path.clone();
        }
    }

    /// Puts the note at `path`, joining it to the note already there.
    fn place(&mut self, note: &NoteKey, path: &RelPath) {
        let Some(mut chain) = self.chains.remove(note) else {
            return;
        };
        if let Some(old) = chain.path.take()
            && self.alive.get(&old) == Some(note)
        {
            self.alive.remove(&old);
        }
        match self.alive.get(path).cloned() {
            Some(there) if there != *note => {
                self.parent.insert(note.clone(), there.clone());
                if let Some(joined) = self.chains.get_mut(&there) {
                    joined.latest = joined.latest.max(chain.latest);
                    joined.here = joined.here.take().or(chain.here);
                    joined.file = joined.file.take().or(chain.file);
                }
            }
            _ => {
                chain.path = Some(path.clone());
                self.alive.insert(path.clone(), note.clone());
                self.chains.insert(note.clone(), chain);
            }
        }
    }
}

/// Every log in the workspace played in order, with its moments as played. A machine's log is
/// played in the order it was written, since a scan logs a change at the file's time, which
/// may be before moments already in it; `git.jsonl` by time. The logs go together by time.
/// What replaying the logs couldn't read: a whole log (or the folder), which keeps the history
/// from starting, and lines passed over, which only make the counts short.
#[derive(Default)]
struct Unread {
    unread: Option<String>,
    passed: Vec<String>,
}

fn replay(root: &Path, machine: &str) -> (State, Vec<(i64, Moment)>, Unread) {
    let own = format!("{machine}.jsonl");
    let mut logs: Vec<(bool, Vec<(i64, Moment)>)> = Vec::new();
    let mut problems = Unread::default();
    let folder = root.join(FOLDER);
    let entries = match fs::read_dir(&folder) {
        Ok(entries) => Some(entries),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
        Err(e) => {
            problems.unread = Some(format!("couldn't read {FOLDER}: {e}"));
            None
        }
    };
    let mut names: Vec<String> = entries
        .into_iter()
        .flatten()
        .filter_map(Result::ok)
        .filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_file()))
        .filter_map(|entry| entry.file_name().into_string().ok())
        .filter(|name| name.ends_with(".jsonl"))
        .collect();
    names.sort();
    for name in names {
        let bytes = match fs::read(folder.join(&name)) {
            Ok(bytes) => bytes,
            Err(e) => {
                problems.unread = Some(format!("couldn't read {FOLDER}/{name}: {e}"));
                continue;
            }
        };
        // A line that isn't UTF-8 is passed over like any other line that isn't a moment.
        let lines: Vec<&str> = (bytes.split(|b| *b == b'\n'))
            .filter(|line| !line.is_empty())
            .map(|line| std::str::from_utf8(line).unwrap_or(""))
            .collect();
        let some: Vec<&[&str]> = lines.chunks(256).collect();
        let read = par_map(&some, |lines| {
            // A line cut short by a crash or a sync in progress is passed over.
            let moment = |line: &&str| serde_json::from_str::<Moment>(line).ok();
            let at = |moment: Moment| Some((secs(&moment.at)?, moment));
            lines
                .iter()
                .filter_map(moment)
                .filter_map(at)
                .collect::<Vec<_>>()
        });
        let mut moments: Vec<(i64, Moment)> = read.concat();
        let passed = lines.len() - moments.len();
        if passed > 0 {
            problems.passed.push(format!(
                "{FOLDER}/{name}: {passed} of its {} lines couldn't be read and were passed over",
                lines.len()
            ));
        }
        if name == GIT {
            moments.sort_by_key(|(secs, _)| *secs);
        }
        logs.push((name == own, moments));
    }
    let mut state = State::default();
    let mut played = Vec::with_capacity(logs.iter().map(|(_, log)| log.len()).sum());
    let mut logs: Vec<_> = (logs.into_iter())
        .map(|(own, log)| (own, log.into_iter().peekable()))
        .collect();
    loop {
        let heads = (logs.iter_mut().enumerate())
            .filter_map(|(i, (_, log))| log.peek().map(|(secs, _)| (*secs, i)));
        let Some((_, i)) = heads.min() else {
            break;
        };
        let (own, log) = &mut logs[i];
        let Some((secs, moment)) = log.next() else {
            break;
        };
        state.apply(&moment, secs, *own);
        played.push((secs, moment));
    }
    (state, played, problems)
}

struct Meta {
    id: Option<String>,
    /// The id holds the file's birth time to the nanosecond, so no later file has it. Without
    /// one the id is the inode alone, which a new file can take over once this one is deleted.
    unique: bool,
    modified: i64,
    born: Option<i64>,
}

fn meta(root: &Path, path: &RelPath) -> Option<Meta> {
    let meta = fs::symlink_metadata(path.to_fs(root)).ok()?;
    let local =
        |time: std::io::Result<std::time::SystemTime>| time.ok().map(DateTime::<Local>::from);
    let born = local(meta.created());
    // A file system like ext4 gives a deleted file's inode to the next file made, often within
    // the same second.
    let nanos = born.and_then(|born| born.timestamp_nanos_opt());
    #[cfg(unix)]
    let id = {
        use std::os::unix::fs::MetadataExt;
        Some(match nanos {
            Some(nanos) => format!("{}:{nanos}", meta.ino()),
            None => meta.ino().to_string(),
        })
    };
    #[cfg(not(unix))]
    let id = None;
    Some(Meta {
        unique: id.is_some() && nanos.is_some(),
        id,
        modified: local(meta.modified())?.timestamp(),
        born: born.map(|born| born.timestamp()),
    })
}

fn seen(root: &Path, path: &RelPath, meta: Option<&Meta>) -> Option<FileSeen> {
    let text = fs::read_to_string(path.to_fs(root)).ok()?;
    Some(FileSeen {
        id: meta.and_then(|meta| meta.id.clone()),
        shape: shape(&text),
    })
}

/// A MinHash of the file's lines, trimmed, blank ones left out: each slot is the least of the
/// lines' hashes mixed its own way, cut to 16 bits.
fn shape(text: &str) -> Option<String> {
    use std::fmt::Write;
    let lines: Vec<u64> = (text.lines().map(str::trim))
        .filter(|line| !line.is_empty())
        .map(|line| fnv(line.as_bytes()))
        .collect();
    let mut shape = String::new();
    for slot in 0..SLOTS as u64 {
        let salt = slot.wrapping_mul(0x9e37_79b9_7f4a_7c15);
        let least = lines.iter().map(|line| mix(line ^ salt)).min()?;
        // Writing to a String can't fail.
        let _ = write!(shape, "{:04x}", least >> 48);
    }
    Some(shape)
}

/// SplitMix64's finalizer.
fn mix(mut x: u64) -> u64 {
    x = (x ^ (x >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    x = (x ^ (x >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    x ^ (x >> 31)
}

fn alike(a: &str, b: &str) -> bool {
    let (a, b) = (a.as_bytes().chunks(4), b.as_bytes().chunks(4));
    a.zip(b).filter(|(a, b)| a == b).count() >= NEAR
}

/// A key no other note has had: the machine, the moment and the path, hashed.
fn mint(path: &RelPath, at: i64) -> NoteKey {
    let nanos = Local::now().timestamp_nanos_opt().unwrap_or(at);
    let seed = format!("{}\0{nanos}\0{}\0{}", machine(), path, std::process::id());
    NoteKey(format!("{:016x}", fnv(seed.as_bytes())))
}

/// This machine's name for its log: the hostname, lowercase, with runs of anything but letters
/// and digits as one `-`. `git` is the git log's.
fn machine() -> String {
    #[cfg(unix)]
    let name = rustix::system::uname()
        .nodename()
        .to_string_lossy()
        .into_owned();
    #[cfg(not(unix))]
    let name = std::env::var("COMPUTERNAME").unwrap_or_default();
    let lower = name.to_lowercase();
    let words = lower.split(|c: char| !c.is_ascii_alphanumeric());
    let slug = words
        .filter(|w| !w.is_empty())
        .collect::<Vec<_>>()
        .join("-");
    match slug.as_str() {
        "" => "machine".into(),
        "git" => "git-machine".into(),
        _ => slug,
    }
}

fn now() -> i64 {
    Local::now().timestamp()
}

fn local(secs: i64) -> DateTime<Local> {
    Local.timestamp_opt(secs, 0).single().unwrap_or_default()
}

fn stamp(secs: i64) -> String {
    local(secs).to_rfc3339_opts(SecondsFormat::Secs, false)
}

fn secs(at: &str) -> Option<i64> {
    DateTime::parse_from_rfc3339(at)
        .ok()
        .map(|at| at.timestamp())
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::model::{Change, EditRequest};
    use crate::watch::News;
    use crate::write::tests::{folder, mine, put, rel};
    use std::time::{Duration, SystemTime};

    /// A line of a history log as it is on disk: `what` happened at `at` to the note `key`, or to
    /// its task `text`.
    pub(crate) fn line(
        source: &str,
        key: &str,
        at: &str,
        what: &str,
        path: &str,
        text: Option<&str>,
    ) -> String {
        let text = text.map(|text| format!(r#","text":"{text}""#));
        format!(
            r#"{{"at":"{at}","note":"{key}","source":"{source}","what":"{what}","path":"{path}"{}}}"#,
            text.unwrap_or_default()
        ) + "\n"
    }

    fn recording(dir: &Path) -> Workspace {
        let mut ws = Workspace::open(dir).unwrap();
        start(&mut ws);
        ws
    }

    fn note(activity: &Activity, path: &str) -> NoteActivity {
        let found = activity
            .notes
            .iter()
            .find(|note| note.path.as_str() == path);
        found
            .unwrap_or_else(|| panic!("{path} in {activity:?}"))
            .clone()
    }

    fn day(activity: &Activity, date: &str) -> DayActivity {
        let found = activity.days.iter().find(|day| day.date == date);
        found
            .unwrap_or_else(|| panic!("{date} in {activity:?}"))
            .clone()
    }

    fn logged(dir: &Path) -> usize {
        let log = dir.join(FOLDER).join(format!("{}.jsonl", machine()));
        fs::read_to_string(log).unwrap_or_default().lines().count()
    }

    fn touch(file: &Path, at: SystemTime) {
        let file = fs::File::options().write(true).open(file).unwrap();
        file.set_modified(at).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn a_log_lode_cant_write_is_said_and_the_notes_still_read() {
        let dir = mine("history-unkept");
        let elsewhere = folder("history-unkept-elsewhere");
        std::os::unix::fs::symlink(&elsewhere, dir.join(".lode")).unwrap();
        fs::write(dir.join("a.md"), "# A\n").unwrap();
        let ws = recording(&dir);
        assert_eq!(ws.notes().count(), 1);
        let problems = activity(&ws).problems;
        assert!(
            matches!(&problems[..], [why] if why.contains("symlink")),
            "{problems:?}"
        );
    }

    #[test]
    fn a_log_line_that_isnt_utf8_is_passed_over_and_a_log_lode_cant_read_shows_nothing() {
        let dir = mine("history-utf8");
        fs::write(dir.join("a.md"), "# A\n").unwrap();
        recording(&dir);
        let log = dir.join(FOLDER).join(format!("{}.jsonl", machine()));
        let mut bytes = fs::read(&log).unwrap();
        bytes.extend(b"\xff\xfe garbage\n");
        fs::write(&log, &bytes).unwrap();
        let ws = recording(&dir);
        assert_eq!(
            fs::read(&log).unwrap(),
            bytes,
            "the restart logs nothing new"
        );
        let problems = activity(&ws).problems;
        assert!(
            matches!(&problems[..], [why] if why.contains("passed over")),
            "{problems:?}"
        );

        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&log, fs::Permissions::from_mode(0o000)).unwrap();
            let mut stopped = recording(&dir);
            let unread = activity(&stopped);
            fs::set_permissions(&log, fs::Permissions::from_mode(0o644)).unwrap();
            assert!(
                unread.notes.is_empty() && unread.days.is_empty(),
                "no made-up history: {unread:?}"
            );
            assert!(
                matches!(&unread.problems[..], [why] if why.contains("couldn't read")),
                "said once: {:?}",
                unread.problems
            );
            let problems = activity(&stopped).problems;
            assert!(
                problems.iter().any(|why| why.contains("keeps no history")),
                "the log reads again, but this process isn't recording yet: {problems:?}"
            );

            fs::write(dir.join("b.md"), "- [ ] Fix the log\n").unwrap();
            stopped.heard([News::Path(rel("b.md"))]).unwrap();
            assert_eq!(unkept(&stopped), None, "recording again");
            let today = day(
                &activity(&stopped),
                &Local::now().format("%Y-%m-%d").to_string(),
            );
            assert_eq!(today.tasks_added, 1, "the change that woke it is logged");
        }
    }

    #[test]
    fn a_note_keeps_its_key_through_edits_renames_and_restarts() {
        let dir = mine("history-key");
        let trip = "# Trip\n\n- [ ] Pack the tent\n- [ ] Book the ferry\n- [ ] Buy maps\n";
        fs::write(dir.join("a.md"), trip).unwrap();
        let mut ws = recording(&dir);
        let key = note(&activity(&ws), "a.md").key;

        let pack = ws.note(&rel("a.md")).unwrap().items[1].clone();
        let tick = EditRequest {
            path: rel("a.md"),
            item: pack.id,
            rev: pack.rev,
            changes: vec![Change::Toggle],
        };
        crate::edit::apply(
            &mut ws,
            &tick,
            crate::model::Day::parse("2026-12-10").unwrap(),
        )
        .unwrap();
        fs::rename(dir.join("a.md"), dir.join("b.md")).unwrap();
        let ferry = fs::read_to_string(dir.join("b.md")).unwrap();
        let ferry = ferry.replace("- [ ] Book the ferry", "- [x] Book the ferry");
        fs::write(dir.join("b.md"), ferry).unwrap();
        ws.heard([News::Path(rel("a.md")), News::Path(rel("b.md"))])
            .unwrap();
        assert_eq!(
            note(&activity(&ws), "b.md").key,
            key,
            "renamed and ticked as lode watched"
        );

        let lines = logged(&dir);
        recording(&dir);
        assert_eq!(logged(&dir), lines, "loading again adds nothing");

        fs::rename(dir.join("b.md"), dir.join("c.md")).unwrap();
        let edited = fs::read_to_string(dir.join("c.md")).unwrap() + "- [ ] Charge the lamp\n";
        fs::write(dir.join("c.md"), edited).unwrap();
        touch(
            &dir.join("c.md"),
            SystemTime::now() + Duration::from_secs(2),
        );
        let ws = recording(&dir);
        let c = note(&activity(&ws), "c.md");
        assert_eq!(
            c.key, key,
            "moved and edited while lode was closed: the same file"
        );
        assert!(c.changed > c.first, "{c:?}");

        fs::copy(dir.join("c.md"), dir.join("d.md")).unwrap();
        fs::remove_file(dir.join("c.md")).unwrap();
        fs::write(dir.join("e.md"), "Something else entirely\n").unwrap();
        let mut ws = recording(&dir);
        opened(&mut ws, &rel("d.md")).unwrap();
        let now = activity(&ws);
        assert_eq!(note(&now, "d.md").key, key, "a new file with the same text");
        assert_ne!(note(&now, "e.md").key, key, "a new note");
        assert!(note(&now, "d.md").opened.is_some());
        assert!(note(&now, "e.md").opened.is_none());
        assert_eq!(now.notes.len(), 2);

        let today = day(&now, &Local::now().format("%Y-%m-%d").to_string());
        let counts = (today.created, today.changed, today.opened, today.tasks_done);
        assert_eq!(counts, (2, 1, 1, 2), "{today:?}");
        assert_eq!(note(&now, "d.md").days_changed, 1);
    }

    #[test]
    fn the_git_history_and_the_live_one_are_one_note_counted_once_a_day() {
        let dir = mine("history-git");
        let at = |d: u32, h: u32| Local.with_ymd_and_hms(2026, 1, d, h, 0, 0).unwrap();
        let line = |key: &str, when: DateTime<Local>, what: &str, path: &str| {
            let at = when.to_rfc3339_opts(SecondsFormat::Secs, false);
            line("git", key, &at, what, path, None)
        };
        for (path, modified) in [("n.md", at(5, 18)), ("m.md", at(9, 12))] {
            fs::write(dir.join(path), format!("# {path}\n")).unwrap();
            touch(&dir.join(path), modified.into());
        }
        let git = format!("{FOLDER}/{GIT}");
        let before = [
            line("g1", at(2, 9), "created", "n.md"),
            line("g1", at(5, 9), "changed", "n.md"),
        ];
        put(&dir, &[(&git, before.concat())]);
        recording(&dir);

        let after = [
            line("g2", at(1, 9), "created", "m.md"),
            line("g2", at(9, 9), "changed", "m.md"),
        ];
        put(&dir, &[(&git, [before, after].concat().concat())]);
        let ws = recording(&dir);
        let now = activity(&ws);
        assert_eq!(note(&now, "n.md").key, NoteKey("g1".into()), "git first");
        assert_eq!(note(&now, "m.md").key, NoteKey("g2".into()), "git after");
        assert_eq!(now.notes.len(), 2);
        let counts = |date: &str| {
            let day = day(&now, date);
            (day.created, day.changed)
        };
        assert_eq!(
            counts("2026-01-05"),
            (0, 1),
            "a commit and a scan the same day"
        );
        assert_eq!(counts("2026-01-09"), (0, 1));
        assert_eq!(counts("2026-01-02"), (1, 0));
        assert_eq!(note(&now, "n.md").days_changed, 2);
        assert_eq!(note(&now, "n.md").first, stamp(at(2, 9).timestamp()));
    }
}
