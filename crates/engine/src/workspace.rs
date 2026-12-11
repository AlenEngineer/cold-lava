//! A workspace in memory: every note parsed, links resolved, backlinks known.

use crate::history::History;
use crate::model::{
    Day, Event, Hit, Item, ItemId, ItemKind, Link, Note, RelPath, Settings, Summary, TagCount,
    search_key,
};
use crate::resolve::Resolver;
use crate::watch::News;
use crate::{parse, settings};
use std::cmp::Reverse;
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use walkdir::WalkDir;

pub struct Workspace {
    root: PathBuf,
    settings: Settings,
    notes: BTreeMap<RelPath, Note>,
    /// Every file a link can lead to: the notes, attachments, and `.md` files that aren't text.
    files: BTreeSet<RelPath>,
    /// Over `files`, made again whenever they change.
    resolver: Resolver,
    /// The notes with a task id or a `dependsOn` in them: those that block a task or hold one
    /// that is blocked.
    tied: BTreeSet<RelPath>,
    /// Set by `history::start`: the changes the workspace reads are logged.
    pub(crate) history: Option<History>,
}

impl Workspace {
    /// Scans `root`: every `.md` file is a note, every other file can be linked to. Hidden
    /// folders, `node_modules` and symlinks are skipped.
    pub fn open(root: &Path) -> io::Result<Self> {
        let root = root.canonicalize()?;
        // A file, or a folder that can't be listed, is an error rather than an empty workspace.
        fs::read_dir(&root)?;
        let settings = settings::load(&root);
        let mut workspace = Workspace {
            root,
            settings,
            notes: BTreeMap::new(),
            files: BTreeSet::new(),
            resolver: Resolver::new([]),
            tied: BTreeSet::new(),
            history: None,
        };
        let paths = walk(&workspace.root, &workspace.root);
        let (root, settings) = (&workspace.root, &workspace.settings);
        let seen = par_map(&paths, |path| seen(root, path, settings));
        for (path, seen) in paths.iter().zip(seen) {
            workspace.put(path, seen);
        }
        workspace.relink();
        workspace.block();
        Ok(workspace)
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    pub fn settings(&self) -> &Settings {
        &self.settings
    }

    /// Sorted by path.
    pub fn notes(&self) -> Box<dyn Iterator<Item = &Note> + '_> {
        Box::new(self.notes.values())
    }

    /// The item with id `id`, in whichever note holds it.
    pub fn item(&self, id: &ItemId) -> Option<&Item> {
        self.notes().flat_map(|n| &n.items).find(|i| i.id == *id)
    }

    pub fn note(&self, path: &RelPath) -> Option<&Note> {
        self.notes.get(path)
    }

    /// Every file a link can lead to, notes included, sorted by path.
    pub fn files(&self) -> impl Iterator<Item = &RelPath> {
        self.files.iter()
    }

    /// The text of the note at `path` as it is on disk now, read the way the scan reads it.
    pub(crate) fn text(&self, path: &RelPath) -> Option<String> {
        match found(&self.root, path) {
            Found::Note(text) => Some(text),
            Found::Nothing | Found::File => None,
        }
    }

    /// The file a link written in `from` with this target leads to, as the notes' links are led.
    pub(crate) fn resolve(&self, from: &RelPath, target: &str) -> Option<RelPath> {
        self.resolver.resolve(from, target)
    }

    /// Every link in another note (or this one) that resolves to `path`, with the note it is in.
    pub fn backlinks(&self, path: &RelPath) -> Vec<(RelPath, Link)> {
        let to = Some(path);
        let links = self.notes.values().flat_map(|note| {
            let here = note
                .links
                .iter()
                .filter(|link| link.resolved.as_ref() == to);
            here.map(|link| (note.path.clone(), link.clone()))
        });
        links.collect()
    }

    /// Each note's links, as the files they lead to in the order written; a link that leads
    /// nowhere is left out. By path.
    pub fn links(&self) -> BTreeMap<&RelPath, Vec<&RelPath>> {
        let notes = self.notes.values().map(|note| {
            let led = note.links.iter().filter_map(|link| link.resolved.as_ref());
            (&note.path, led.collect())
        });
        notes.collect()
    }

    /// The workspace counted, with its tags, folders and task statuses, and its inbox note on
    /// `today`.
    pub fn summary(&self, today: Day) -> Summary {
        let items = self.notes.values().flat_map(|note| &note.items);
        let tasks: Vec<_> = items.filter(|i| i.kind == ItemKind::Task).collect();
        let mut tagged: BTreeMap<&str, usize> = BTreeMap::new();
        for tag in self.notes.values().flat_map(|note| &note.tags) {
            *tagged.entry(tag).or_default() += 1;
        }
        let tags = tagged.into_iter().map(|(tag, notes)| TagCount {
            tag: tag.to_string(),
            notes,
        });
        let mut tags: Vec<TagCount> = tags.collect();
        // Stable: tags on as many notes keep the map's order, by name.
        tags.sort_by_key(|t| Reverse(t.notes));
        let folders: BTreeSet<&str> = (self.notes.keys())
            .flat_map(|path| {
                let path = path.as_str();
                path.match_indices('/').map(move |(i, _)| &path[..i])
            })
            .collect();
        Summary {
            notes: self.notes.len(),
            tasks: tasks.len(),
            open_tasks: tasks.iter().filter(|t| t.done == Some(false)).count(),
            tags,
            folders: folders.into_iter().map(String::from).collect(),
            statuses: self.settings.statuses.clone(),
            done_date: self.settings.done_date,
            inbox: self.settings.inbox.path_on(today),
        }
    }

    /// The lines of notes that hold `text`, both folded by `search_key`, by path then line: at
    /// most 200, and none for blank `text`. Each note is read from disk now, as the scan reads
    /// it, since the workspace keeps no note's text; one that is gone or no longer a note is
    /// passed over.
    pub fn search(&self, text: &str) -> Vec<Hit> {
        let key = search_key(text.trim());
        let mut hits = Vec::new();
        if key.is_empty() {
            return hits;
        }
        let paths: Vec<&RelPath> = self.notes.keys().collect();
        // Some notes at a time, on several threads, so that a common word stops early.
        for some in paths.chunks(1024) {
            for hit in par_map(some, |path| self.hits(path, &key))
                .into_iter()
                .flatten()
            {
                hits.push(hit);
                if hits.len() == 200 {
                    return hits;
                }
            }
        }
        hits
    }

    /// The lines of the note at `path` that hold `key`, folded.
    fn hits(&self, path: &RelPath, key: &str) -> Vec<Hit> {
        let Found::Note(body) = found(&self.root, path) else {
            return Vec::new();
        };
        // `search_key` folds each character alone, so a line holds `key` only if the note does.
        if !search_key(&body).contains(key) {
            return Vec::new();
        }
        let lines = body.lines().enumerate();
        let lines = lines.filter(|(_, line)| search_key(line).contains(key));
        lines
            .map(|(n, line)| Hit {
                path: path.clone(),
                line: n as u32,
                text: line.trim().chars().take(200).collect(),
            })
            .collect()
    }

    /// Reads one file again from disk (added, changed or gone) and says what happened, or
    /// `None` when nothing changed for a client. Links in other notes follow a file that came
    /// or went, and tasks there that wait for one here are blocked or unblocked, unnamed;
    /// `heard` names those notes.
    pub fn reload(&mut self, path: &RelPath) -> Option<Event> {
        let tied = self.tied.contains(path);
        let before = self.before(path);
        let (event, listed) = self.take(path);
        if event.is_some() {
            self.noted(before.into_iter().collect());
        }
        if listed {
            self.relink();
        }
        if event.is_some() && (tied || self.tied.contains(path)) {
            self.block();
        }
        event
    }

    /// Reads settings and every file again. A workspace that records catches up on its history.
    pub fn rescan(&mut self) -> io::Result<()> {
        let recording = self.history.is_some();
        *self = Workspace::open(&self.root)?;
        if recording {
            crate::history::start(self);
        }
        Ok(())
    }

    /// Applies what the watcher heard, a batch at a time, so a rename's two paths are read
    /// together. A path is read again with everything under it, since a folder moves in or out
    /// whole, and a note whose links lead elsewhere afterwards, or whose tasks are blocked or
    /// unblocked, is `NoteChanged`. A rescan that fails (the root is gone) changes nothing and
    /// says nothing. A history stopped on a log lode couldn't read starts again first, if it can.
    pub fn heard(&mut self, news: impl IntoIterator<Item = News>) -> Vec<Event> {
        if let Some(History::Stopped { .. }) = self.history {
            crate::history::start(self);
        }
        let mut paths = BTreeSet::new();
        for news in news {
            let path = match news {
                News::Path(path) => path,
                News::Rescan => {
                    return self
                        .rescan()
                        .map_or(Vec::new(), |()| vec![Event::Rescanned]);
                }
            };
            let under = |file: &&RelPath| {
                let rest = file.as_str().strip_prefix(path.as_str());
                rest.is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
            };
            paths.extend(self.files.iter().filter(under).cloned());
            paths.extend(walk(&self.root, &path.to_fs(&self.root)));
        }
        let (mut listed, mut tied) = (false, false);
        let mut told = BTreeSet::new();
        let mut events = Vec::new();
        let mut before = Vec::new();
        for path in paths {
            let was = self.tied.contains(&path);
            let old = self.before(&path);
            let (event, changed) = self.take(&path);
            listed |= changed;
            if let Some(event) = event {
                tied |= was || self.tied.contains(&path);
                before.extend(old);
                told.insert(path);
                events.push(event);
            }
        }
        self.noted(before);
        let mut others = BTreeSet::new();
        if listed {
            others.extend(self.relink());
        }
        if tied {
            others.extend(self.block());
        }
        let others = others.difference(&told).cloned();
        events.extend(others.map(|path| Event::NoteChanged { path }));
        events
    }

    /// The note at `path` as it is before it is read again, for the history; `None` when the
    /// workspace doesn't record.
    fn before(&self, path: &RelPath) -> Option<(RelPath, Option<Note>)> {
        let Some(History::Recording(_)) = self.history else {
            return None;
        };
        Some((path.clone(), self.notes.get(path).cloned()))
    }

    fn noted(&mut self, before: Vec<(RelPath, Option<Note>)>) {
        if let Some(History::Recording(log)) = &mut self.history {
            log.noted(&self.root, &self.notes, &self.settings, before);
        }
    }

    /// Reads the file at `path` again into the files and the notes: what happened to the note
    /// there, and whether the set of files changed. A note read again has its links led by the
    /// resolver as it is, so a change to the set of files needs `relink` after.
    fn take(&mut self, path: &RelPath) -> (Option<Event>, bool) {
        let seen = seen(&self.root, path, &self.settings);
        self.put(path, seen)
    }

    /// `take` with the file at `path` already read.
    fn put(&mut self, path: &RelPath, seen: Seen) -> (Option<Event>, bool) {
        let (listed, new) = match seen {
            Seen::Nothing => (self.files.remove(path), None),
            Seen::File => (self.files.insert(path.clone()), None),
            Seen::Note(note) => (self.files.insert(path.clone()), Some(note)),
        };
        let old = self.notes.get(path).map(|note| note.rev.clone());
        let path = path.clone();
        let event = match (old, new) {
            (Some(old), Some(new)) if old == new.rev => None,
            (old, Some(mut new)) => {
                for link in &mut new.links {
                    link.resolved = self.resolver.resolve(&path, &link.target);
                }
                let tie =
                    |i: &Item| i.fields.contains_key("id") || i.fields.contains_key("dependsOn");
                if new.items.iter().any(tie) {
                    self.tied.insert(path.clone());
                } else {
                    self.tied.remove(&path);
                }
                self.notes.insert(path.clone(), new);
                Some(match old {
                    Some(_) => Event::NoteChanged { path },
                    None => Event::NoteAdded { path },
                })
            }
            (Some(_), None) => {
                self.notes.remove(&path);
                self.tied.remove(&path);
                Some(Event::NoteRemoved { path })
            }
            (None, None) => None,
        };
        (event, listed)
    }

    /// Makes the resolver again over the files as they are now and leads every link with it:
    /// the notes whose links lead elsewhere than before.
    fn relink(&mut self) -> BTreeSet<RelPath> {
        self.resolver = Resolver::new(&self.files);
        let mut relinked = BTreeSet::new();
        for (path, note) in &mut self.notes {
            for link in &mut note.links {
                let to = self.resolver.resolve(path, &link.target);
                if link.resolved != to {
                    link.resolved = to;
                    relinked.insert(path.clone());
                }
            }
        }
        relinked
    }

    /// Sets each task's `blocked` as the Tasks plugin blocks one: it isn't done, and a task its
    /// `dependsOn` names by `id` isn't either, anywhere in the workspace. Only `tied` notes are
    /// gone over: any other waits for no id, and was read with no task blocked. The notes whose
    /// tasks it changed.
    fn block(&mut self) -> BTreeSet<RelPath> {
        let notes = self.tied.iter().filter_map(|path| self.notes.get(path));
        let open = notes
            .flat_map(|note| &note.items)
            .filter(|i| i.done == Some(false));
        let held: BTreeSet<String> = open.filter_map(|i| i.fields.get("id").cloned()).collect();
        let mut changed = BTreeSet::new();
        for path in &self.tied {
            let Some(note) = self.notes.get_mut(path) else {
                continue;
            };
            for item in &mut note.items {
                let ids = item
                    .fields
                    .get("dependsOn")
                    .filter(|_| item.done == Some(false));
                let blocked =
                    ids.is_some_and(|ids| ids.split(',').any(|id| held.contains(id.trim())));
                if item.blocked != blocked {
                    item.blocked = blocked;
                    changed.insert(path.clone());
                }
            }
        }
        changed
    }
}

/// What the scan finds at a workspace path.
enum Found {
    /// Nothing, a folder, a symlink or something reached through one, or something skipped.
    Nothing,
    /// A file a link can lead to that isn't a note: an attachment, or a `.md` file that isn't
    /// UTF-8.
    File,
    /// A note's text.
    Note(String),
}

fn found(root: &Path, path: &RelPath) -> Found {
    let abs = path.to_fs(root);
    let is_file = fs::symlink_metadata(&abs).is_ok_and(|meta| meta.is_file());
    let is_link = |at: &Path| fs::symlink_metadata(at).is_ok_and(|meta| meta.is_symlink());
    let mut folders = abs.ancestors().skip(1).take_while(|at| *at != root);
    if !is_file || path.as_str().split('/').any(skipped) || folders.any(is_link) {
        return Found::Nothing;
    }
    if path.extension() != Some("md") {
        return Found::File;
    }
    match fs::read(&abs).map(String::from_utf8) {
        Ok(Ok(text)) => Found::Note(text),
        _ => Found::File,
    }
}

/// The note at `path` read as if it were at `read_as`, so its items' ids are the ones they would
/// have there; `None` when there is no note at `path`.
pub(crate) fn note_as(
    root: &Path,
    path: &RelPath,
    read_as: &RelPath,
    settings: &Settings,
) -> Option<Note> {
    match found(root, path) {
        Found::Note(text) => Some(parse::note(read_as, &text, settings)),
        Found::Nothing | Found::File => None,
    }
}

/// `Found`, with a note's text read into a `Note`.
enum Seen {
    Nothing,
    File,
    Note(Note),
}

fn seen(root: &Path, path: &RelPath, settings: &Settings) -> Seen {
    match found(root, path) {
        Found::Nothing => Seen::Nothing,
        Found::File => Seen::File,
        Found::Note(text) => Seen::Note(parse::note(path, &text, settings)),
    }
}

/// `f` of each item, in order, made on up to eight threads. A panic in `f` goes on in the caller.
pub(crate) fn par_map<T: Sync, R: Send>(items: &[T], f: impl Fn(&T) -> R + Sync) -> Vec<R> {
    let threads = std::thread::available_parallelism().map_or(1, |n| n.get().min(8));
    let threads = threads.min(items.len().div_ceil(64)).max(1);
    let f = &f;
    let parts = std::thread::scope(|scope| {
        // Thread t makes items t, t + threads, …, so that a run of big files is shared out.
        let handles: Vec<_> = (0..threads)
            .map(|t| scope.spawn(move || items.iter().skip(t).step_by(threads).map(f).collect()))
            .collect();
        let joined = handles.into_iter().map(|h| h.join());
        joined
            .map(|part| part.unwrap_or_else(|panic| std::panic::resume_unwind(panic)))
            .collect::<Vec<Vec<R>>>()
    });
    let mut parts: Vec<_> = parts.into_iter().map(Vec::into_iter).collect();
    (0..items.len())
        .filter_map(|i| parts[i % threads].next())
        .collect()
}

/// Hidden files and folders (`.obsidian`, `.git`, `.trash`) and `node_modules` are not in the
/// workspace.
pub(crate) fn skipped(name: &str) -> bool {
    name.starts_with('.') || name == "node_modules"
}

/// The files at or under `start`, by their workspace paths. Goes into no symlink and no
/// skipped folder.
fn walk(root: &Path, start: &Path) -> Vec<RelPath> {
    let walk = WalkDir::new(start)
        .follow_links(false)
        .follow_root_links(false);
    let walk = walk.into_iter().filter_entry(|entry| {
        entry.path() == root
            || entry
                .file_name()
                .to_str()
                .is_some_and(|name| !skipped(name))
    });
    let files = walk
        .filter_map(Result::ok)
        .filter(|entry| entry.file_type().is_file());
    files
        .filter_map(|entry| RelPath::from_fs(root, entry.path()))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rel(path: &str) -> RelPath {
        RelPath::new(path).unwrap()
    }

    /// Each link in the note at `path`, by target, with the file it leads to.
    fn leads(workspace: &Workspace, path: &str) -> Vec<(String, Option<String>)> {
        let note = workspace.note(&rel(path)).unwrap();
        let links = note
            .links
            .iter()
            .map(|l| (l.target.clone(), l.resolved.as_ref().map(|r| r.to_string())));
        let mut links: Vec<_> = links.collect();
        links.sort();
        links
    }

    fn linking(workspace: &Workspace, to: &str) -> Vec<String> {
        workspace
            .backlinks(&rel(to))
            .into_iter()
            .map(|(from, _)| from.to_string())
            .collect()
    }

    #[test]
    fn reads_the_files_resolves_links_and_follows_changes() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join(format!(
            "../../target/tmp-tests/workspace-{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&dir);
        let write = |path: &str, bytes: &[u8]| {
            let at = dir.join(path);
            fs::create_dir_all(at.parent().unwrap()).unwrap();
            fs::write(at, bytes).unwrap();
        };
        write("a.md", b"See [[b]], ![[pic.png]] and [[c]].\n");
        write("sub/b.md", b"# B\n");
        write("pic.png", b"");
        write("bad.md", &[0xff, 0xfe]);
        write(".trash/old.md", b"[[b]]\n");
        write("node_modules/pkg/readme.md", b"[[b]]\n");
        #[cfg(unix)]
        std::os::unix::fs::symlink(dir.join("a.md"), dir.join("link.md")).unwrap();

        let mut ws = Workspace::open(&dir).unwrap();
        let notes: Vec<String> = ws.notes().map(|note| note.path.to_string()).collect();
        assert_eq!(notes, ["a.md", "sub/b.md"]);
        let files: Vec<&str> = ws.files().map(RelPath::as_str).collect();
        assert_eq!(files, ["a.md", "bad.md", "pic.png", "sub/b.md"]);
        let to = |path: &str| Some(path.to_string());
        let links = |b: &str, c: Option<String>| {
            vec![
                ("b".into(), to(b)),
                ("c".into(), c),
                ("pic.png".into(), to("pic.png")),
            ]
        };
        assert_eq!(leads(&ws, "a.md"), links("sub/b.md", None));
        assert_eq!(linking(&ws, "sub/b.md"), ["a.md"]);

        let added = |path: &str| Event::NoteAdded { path: rel(path) };
        let changed = |path: &str| Event::NoteChanged { path: rel(path) };
        let removed = |path: &str| Event::NoteRemoved { path: rel(path) };
        let news = |path: &str| News::Path(rel(path));

        write("c.md", b"# C\n");
        assert_eq!(ws.heard([news("c.md")]), [added("c.md"), changed("a.md")]);
        assert_eq!(leads(&ws, "a.md"), links("sub/b.md", to("c.md")));

        write("sub/b.md", b"# B\n");
        assert_eq!(
            ws.heard([news("sub/b.md")]),
            Vec::<Event>::new(),
            "the same bytes"
        );

        fs::rename(dir.join("sub"), dir.join("moved")).unwrap();
        assert_eq!(
            ws.heard([news("sub")]),
            [removed("sub/b.md"), changed("a.md")]
        );
        assert_eq!(
            ws.heard([news("moved")]),
            [added("moved/b.md"), changed("a.md")]
        );
        assert_eq!(linking(&ws, "moved/b.md"), ["a.md"]);

        fs::remove_file(dir.join("c.md")).unwrap();
        assert_eq!(ws.heard([news("c.md")]), [removed("c.md"), changed("a.md")]);
        assert_eq!(leads(&ws, "a.md"), links("moved/b.md", None));
        let _ = fs::remove_dir_all(&dir);
    }

    fn workspace_of(name: &str, files: &[(&str, &str)]) -> Workspace {
        let dir = crate::write::tests::folder(name);
        for (path, text) in files {
            let at = dir.join(path);
            fs::create_dir_all(at.parent().unwrap()).unwrap();
            fs::write(at, text).unwrap();
        }
        Workspace::open(&dir).unwrap()
    }

    #[test]
    fn a_task_waits_for_the_open_task_its_depends_on_names_in_any_note() {
        let mut ws = workspace_of(
            "workspace-blocked",
            &[
                ("Base.md", "- [ ] Pour the base 🆔 base\n"),
                (
                    "Walls.md",
                    "- [ ] Raise the walls\n- [x] Order bricks ⛔ base ✅ 2026-12-01\n",
                ),
            ],
        );
        let walls = |ws: &Workspace| ws.note(&rel("Walls.md")).unwrap().items.clone();
        assert!(!walls(&ws)[0].blocked);
        let raise = &walls(&ws)[0];
        let wait = crate::model::EditRequest {
            path: rel("Walls.md"),
            item: raise.id.clone(),
            rev: raise.rev.clone(),
            changes: vec![crate::model::Change::SetField {
                name: "dependsOn".into(),
                value: Some("base".into()),
            }],
        };
        let waiting = crate::edit::apply(
            &mut ws,
            &wait,
            crate::model::Day::parse("2026-12-10").unwrap(),
        )
        .unwrap();
        assert!(
            waiting.item.blocked,
            "the edit says the task it made wait is blocked"
        );
        assert_eq!(
            fs::read_to_string(ws.root().join("Walls.md")).unwrap(),
            "- [ ] Raise the walls ⛔ base\n- [x] Order bricks ⛔ base ✅ 2026-12-01\n"
        );
        let blocked = |ws: &Workspace| walls(ws).iter().map(|i| i.blocked).collect::<Vec<_>>();
        assert_eq!(blocked(&ws), [true, false], "a done task waits for nothing");

        let base = "- [x] Pour the base 🆔 base ✅ 2026-12-09\n";
        fs::write(ws.root().join("Base.md"), base).unwrap();
        let changed = |path: &str| Event::NoteChanged { path: rel(path) };
        assert_eq!(
            ws.heard([News::Path(rel("Base.md"))]),
            [changed("Base.md"), changed("Walls.md")]
        );
        assert_eq!(blocked(&ws), [false, false], "the base is poured");

        fs::write(ws.root().join("Base.md"), "- [ ] Pour the base 🆔 base\n").unwrap();
        ws.reload(&rel("Base.md"));
        assert_eq!(blocked(&ws), [true, false], "and open again");
    }

    #[test]
    fn a_summary_counts_notes_tasks_tags_and_folders() {
        let ws = workspace_of(
            "workspace-summary",
            &[
                (
                    "a.md",
                    "---\ntags: [trip]\n---\n- [ ] Pack #home\n- [x] Book #home\n- [-] Skip\n",
                ),
                ("Home/Deep/b.md", "- [ ] Call #work #home\n"),
                ("c.md", "Plain #trip #home #inbox\n"),
                ("Files/pic.png", ""),
            ],
        );
        let summary = ws.summary(Day::parse("2026-12-10").unwrap());
        let counts = (summary.notes, summary.tasks, summary.open_tasks);
        assert_eq!(counts, (3, 4, 2));
        let tags: Vec<(&str, usize)> = (summary.tags.iter())
            .map(|t| (t.tag.as_str(), t.notes))
            .collect();
        assert_eq!(tags, [("home", 3), ("trip", 2), ("inbox", 1), ("work", 1)]);
        assert_eq!(
            serde_json::to_value(&summary.tags[0]).unwrap(),
            serde_json::json!({ "tag": "home", "notes": 3 })
        );
        assert_eq!(summary.folders, ["Home", "Home/Deep"]);
        assert_eq!(summary.statuses, Settings::default().statuses);
    }

    #[test]
    fn search_finds_lines_with_case_and_accents_folded() {
        let long = format!("kilauea {}", "x".repeat(300));
        let ws = workspace_of(
            "workspace-search",
            &[
                (
                    "b.md",
                    "# Kīlauea\n\n  Lava from KILAUEA reached the sea. \r\nAsh.\n",
                ),
                ("a.md", &long),
                ("pic.png", "kilauea"),
            ],
        );
        let hit = |path: &str, line, text: &str| Hit {
            path: rel(path),
            line,
            text: text.into(),
        };
        assert_eq!(
            ws.search("Kilauea"),
            [
                hit("a.md", 0, &long[..200]),
                hit("b.md", 0, "# Kīlauea"),
                hit("b.md", 2, "Lava from KILAUEA reached the sea."),
            ]
        );
        assert_eq!(ws.search("Kīlauea").len(), 3);
        assert!(ws.search(" ").is_empty());
    }
}
