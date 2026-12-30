//! A workspace in memory: every note parsed, links resolved, backlinks known.

use crate::edit;
use crate::fold::{found_in, search_key};
use crate::follow::follow;
use crate::frontmatter;
use crate::history::History;
use crate::mine::{self, Unopened};
use crate::model::{
    Day, EditError, Event, FileBefore, FrontmatterSaved, Hit, ImageSaved, Item, ItemId, ItemKind,
    Link, LinkedFrom, Note, NoteFit, NoteRow, NoteSaved, NoteText, PropChange, RelPath, Resolution,
    Rev, Summary, TagCount, Undo,
};
use crate::parse;
use crate::places::INBOX_LABEL;
use crate::query::tag_key;
use crate::render::{self, IMAGE_LIMIT};
use crate::resolve::Resolver;
use crate::settings::{self, Settings};
use crate::watch::News;
use crate::write::{self, WriteError};
use std::cmp::Reverse;
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};
use walkdir::WalkDir;

pub struct Workspace {
    root: PathBuf,
    settings: Settings,
    notes: BTreeMap<RelPath, Note>,
    /// Every file a link can lead to: the notes, attachments, and `.md` files that aren't text.
    files: BTreeSet<RelPath>,
    /// The folders left out because each holds its own `.lode.toml` or `.obsidian/` (docs/mine.md).
    left_out: BTreeSet<RelPath>,
    /// Over `files`, made again whenever they change.
    resolver: Resolver,
    /// Set by `history::start`: the changes the workspace reads are logged.
    pub(crate) history: Option<History>,
}

impl Workspace {
    /// Reads the mine whose root is `root`: every `.md` file is a note, every other file can be
    /// linked to. Hidden folders, `node_modules`, symlinks and folders with their own
    /// `.lode.toml` or `.obsidian/` are skipped. Any other folder opens nothing and says why in
    /// docs/mine.md's words; `mine::find` gives the root of the mine a folder is in.
    pub fn open(root: &Path) -> Result<Self, Unopened> {
        let (root, lode) = mine::root(root)?;
        // A folder that can't be listed is an error rather than an empty workspace.
        if let Err(why) = fs::read_dir(&root) {
            return Err(Unopened::Unreadable { at: root, why });
        }
        let walked = walk(&root, &root);
        let mut workspace = Workspace {
            root,
            settings: settings::load(&lode),
            notes: BTreeMap::new(),
            files: BTreeSet::new(),
            left_out: walked.left_out.into_iter().collect(),
            resolver: Resolver::new([]),
            history: None,
        };
        let root = &workspace.root;
        let shut = shut(root, &walked.files);
        let seen = par_map(&walked.files, |path| seen(root, path, &shut));
        for (path, seen) in walked.files.iter().zip(seen) {
            workspace.put(path, seen);
        }
        workspace.relink();
        Ok(workspace)
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    pub fn settings(&self) -> &Settings {
        &self.settings
    }

    /// The mine's `inbox` and `date` as a client shows them to be changed.
    pub fn settings_view(&self) -> settings::MineSettingsView {
        self.settings.view(self.root.join(mine::LODE_TOML))
    }

    /// Saves `next` as `.lode.toml`'s `inbox` and `date` through `write::replace_own`, and reads
    /// them at once, keeping the rest of the file as it is on disk, with whatever else another
    /// program changed in it. `was` is the `inbox` and `date` the person was shown: when the file
    /// no longer says those, another program changed them since, and nothing is written. Nor is
    /// anything written for values lode can't follow, or a file that isn't TOML any more.
    pub fn save_settings(
        &mut self,
        was: &settings::MineSettings,
        next: settings::MineSettings,
    ) -> Result<(), String> {
        let file = self.root.join(mine::LODE_TOML);
        let changed = || {
            format!(
                "another program changed {} since it was read; nothing was written",
                file.display()
            )
        };
        let expected =
            fs::read(&file).map_err(|e| format!("can't read {}: {e}", file.display()))?;
        let broken = |why: String| format!("{} {why}; nothing was written", file.display());
        let text = std::str::from_utf8(&expected).map_err(|_| broken("isn't UTF-8 text".into()))?;
        let doc = settings::document(text).map_err(broken)?;
        if settings::held(&doc) != *was {
            return Err(changed());
        }
        let (written, text) = settings::edited(doc, &next)?;
        crate::write::replace_own(&self.root, mine::LODE_TOML, &expected, text.as_bytes())
            .map_err(|e| match e {
                crate::write::WriteError::Changed => changed(),
                e => format!("can't write {}: {e}", file.display()),
            })?;
        self.settings = written;
        Ok(())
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
        match found(&self.root, path, &shut(&self.root, [path])) {
            Found::Note(text) => Some(text),
            Found::Nothing | Found::File => None,
        }
    }

    /// The whole text of the note at `path` as it is on disk now, to edit as text. `NotFound` when
    /// the scan would find no file there: nothing, a symlink, or a file in a folder left out.
    pub fn read_note(&self, path: &RelPath) -> Result<NoteText, EditError> {
        edit::markdown(path)?;
        match found(&self.root, path, &shut(&self.root, [path])) {
            Found::Note(text) => Ok(NoteText {
                path: path.clone(),
                title: path.stem().into(),
                eol: edit::eol_of(&text).into(),
                text,
                follow: None,
            }),
            Found::File => Err(EditError::refused(format!(
                "lode can't read {path} as UTF-8 text"
            ))),
            Found::Nothing => Err(EditError::NotFound {
                what: path.to_string(),
            }),
        }
    }

    /// `read_note` for an editor that holds `was`: with where its caret goes when the text is another now.
    pub fn reread_note(&self, path: &RelPath, was: &str) -> Result<NoteText, EditError> {
        let mut read = self.read_note(path)?;
        read.follow = (read.text != was).then(|| follow(path, was, &read.text));
        Ok(read)
    }

    /// Writes `new` as the whole text of the note at `path` when it still holds `expected`, what
    /// the person's editing started from. `Changed` when another program changed or removed the
    /// note since, and nothing is written.
    pub fn save_note(
        &mut self,
        path: &RelPath,
        expected: &str,
        new: &str,
    ) -> Result<NoteSaved, EditError> {
        edit::markdown(path)?;
        // Writing the same bytes would only move the file's time, which the history's next catch
        // up takes for a change.
        let files = if new == expected && self.text(path).as_deref() == Some(new) {
            Vec::new()
        } else {
            vec![edit::put(self, path.clone(), Some(expected.into()), new)?]
        };
        Ok(NoteSaved {
            path: path.clone(),
            undo: Undo { files },
        })
    }

    /// Makes `change` to the frontmatter of the note at `path`, and nothing else in it
    /// (`frontmatter::apply`). `Changed` when `expected` is given and the note on disk is another
    /// version, and nothing is written.
    pub fn edit_frontmatter(
        &mut self,
        path: &RelPath,
        expected: Option<&Rev>,
        change: &PropChange,
    ) -> Result<FrontmatterSaved, EditError> {
        self.has_note(path)?;
        let text = self.read_note(path)?.text;
        if expected.is_some_and(|rev| *rev != Rev::of(text.as_bytes())) {
            return Err(EditError::Changed {
                what: path.to_string(),
                kept: None,
            });
        }
        frontmatter::apply(self, path, text, change)
    }

    /// The tags the frontmatter of the note at `path` lists: those `edit_frontmatter` can take out.
    pub fn frontmatter_tags(&self, path: &RelPath) -> Vec<String> {
        let note = self.note(path);
        note.map_or_else(Vec::new, |note| parse::frontmatter_tags(&note.properties))
    }

    /// The properties of the note at `path` that are numbers, as it writes them on disk now: `2.50`,
    /// where `Note::properties` has 2.5. One `edit_frontmatter` can't change may be missing.
    pub fn number_texts(&self, path: &RelPath) -> BTreeMap<String, String> {
        // Any property will do, not only a number: `.inf` is one in the note and null in `properties`.
        let held = self.note(path).filter(|note| !note.properties.is_empty());
        let text = held.and_then(|_| self.text(path));
        text.map_or_else(BTreeMap::new, |text| frontmatter::number_texts(&text))
    }

    /// Makes the note `typed` names (`RelPath::of_note`), with the folders it is in, holding
    /// `text`. `Exists` when something is there already, and it stays as it is.
    pub fn create_note(&mut self, typed: &str, text: &str) -> Result<NoteSaved, EditError> {
        let path = RelPath::of_note(typed)?;
        edit::markdown(&path)?;
        let made = edit::put(self, path.clone(), None, text).map_err(taken)?;
        Ok(NoteSaved {
            path,
            undo: Undo { files: vec![made] },
        })
    }

    /// Takes the note at `from` to the path `typed` names (`RelPath::of_note`), with the folders it
    /// is in: the same file at another path (`write::rename`), and `edit::undo` takes it back the
    /// same way. Links to it in other notes stay as written. `Exists` when something is there
    /// already, which on a file system that ignores case is the note itself when only the case
    /// differs.
    pub fn rename_note(&mut self, from: &RelPath, typed: &str) -> Result<NoteSaved, EditError> {
        let to = RelPath::of_note(typed)?;
        edit::markdown(&to)?;
        self.has_note(from)?;
        if to == *from {
            let undo = Undo::default();
            return Ok(NoteSaved { path: to, undo });
        }
        self.reload(from);
        self.has_note(from)?;
        let text = self.read_note(from)?.text;
        let moved = write::rename(&self.root, from, &to, text.as_bytes());
        // Tell history the move only when the rename succeeded; the error is returned right after.
        let known = match &moved {
            Ok(()) => crate::history::Known::Renamed {
                from: from.clone(),
                to: to.clone(),
            },
            Err(_) => crate::history::Known::None,
        };
        self.reload_known([from.clone(), to.clone()], known);
        moved.map_err(|e| match e {
            WriteError::Changed if self.text(from).as_deref() != Some(&text) => {
                edit::unwritten(&self.root, from, e)
            }
            // The note is as it was read, so what is in the way is at `to`.
            e => taken(edit::unmoved(&self.root, from, &to, e)),
        })?;
        let made = FileBefore {
            path: to.clone(),
            before: None,
            after: Some(Rev::of(text.as_bytes())),
            note: None,
        };
        let gone = FileBefore {
            path: from.clone(),
            before: Some(text),
            after: None,
            note: None,
        };
        Ok(NoteSaved {
            path: to,
            undo: Undo {
                files: vec![gone, made],
            },
        })
    }

    /// Removes the note at `path`, whose whole text the undo holds. Links to it stay as written.
    pub fn delete_note(&mut self, path: &RelPath) -> Result<NoteSaved, EditError> {
        self.has_note(path)?;
        self.reload(path);
        self.has_note(path)?;
        let note = self.note_key(path);
        let text = self.read_note(path)?.text;
        write::remove(&self.root, path, text.as_bytes())
            .map_err(|e| edit::unwritten(&self.root, path, e))?;
        self.reload(path);
        let gone = FileBefore {
            path: path.clone(),
            before: Some(text),
            after: None,
            note,
        };
        Ok(NoteSaved {
            path: path.clone(),
            undo: Undo { files: vec![gone] },
        })
    }

    /// The history key currently assigned to `path`, when history is recording.
    fn note_key(&self, path: &RelPath) -> Option<crate::model::NoteKey> {
        match &self.history {
            Some(History::Recording(log)) => log.at(path),
            _ => None,
        }
    }

    /// Refuses a `path` that names no note of the mine's.
    fn has_note(&self, path: &RelPath) -> Result<(), EditError> {
        edit::markdown(path)?;
        if self.notes.contains_key(path) {
            return Ok(());
        }
        Err(EditError::NotFound {
            what: path.to_string(),
        })
    }

    /// Puts an image in the folder of `note`: `bytes`, of the type `mime` says, or `name`'s
    /// extension when it says none. It is called `name`, `image` without one, with `-2`, `-3` and
    /// so on after it when any file in the mine is called that: no file is written over, and every
    /// link by a name still leads where it did. `NotFound` when the mine has no such note.
    pub fn create_image(
        &mut self,
        note: &RelPath,
        name: Option<&str>,
        mime: &str,
        bytes: &[u8],
    ) -> Result<ImageSaved, EditError> {
        self.has_note(note)?;
        let name = name.unwrap_or_default();
        let name = name.rsplit(['/', '\\']).next().unwrap_or(name);
        let extension = render::image_extension(mime, name).ok_or_else(|| {
            let what = [name, mime].into_iter().find(|said| !said.is_empty());
            let what = what.unwrap_or("this");
            EditError::refused(format!("{what} isn't an image of a kind lode shows"))
        })?;
        if bytes.is_empty() {
            return Err(EditError::refused("the image is empty"));
        }
        if bytes.len() > IMAGE_LIMIT {
            return Err(EditError::refused(render::over_limit()));
        }
        let folder = note.parent().map(|folder| format!("{folder}/"));
        let folder = folder.unwrap_or_default();
        let stem = image_stem(name);
        let mut n = 1usize;
        loop {
            let nth = if n == 1 {
                String::new()
            } else {
                format!("-{n}")
            };
            n += 1;
            let path = RelPath::new(format!("{folder}{stem}{nth}.{extension}"))?;
            if self.resolver.has_name(path.file_name()) {
                continue;
            }
            match write::create(&self.root, &path, bytes) {
                Ok(()) => {}
                // Another program put a file there that lode hasn't read yet.
                Err(WriteError::Changed) => continue,
                Err(e) => return Err(edit::unwritten(&self.root, &path, e)),
            }
            self.reload(&path);
            let embed = format!("![[{}]]", path.file_name());
            return Ok(ImageSaved { path, embed });
        }
    }

    /// Where `link`, written in the note at `from`, leads, as the notes' links are led.
    pub(crate) fn resolve(&self, from: &RelPath, link: &Link) -> Option<Resolution> {
        self.resolver.resolve(from, link)
    }

    /// Every link in another note (or this one) that resolves to `path`, with the note it is in,
    /// `by_path`.
    pub fn backlinks(&self, path: &RelPath) -> Vec<(RelPath, Link)> {
        self.links_where(|link| link.resolved() == Some(path))
    }

    /// How many other notes link to `path`, and with how many links: what renaming or deleting it
    /// leaves as written. A note's links to itself (`[[#Heading]]`) go where it goes.
    pub fn linked_from(&self, path: &RelPath) -> LinkedFrom {
        let others = self.notes.values().filter(|note| note.path != *path);
        let links = others.map(|note| {
            let here = note.links.iter();
            here.filter(|link| link.resolved() == Some(path)).count()
        });
        let linking = links.filter(|links| *links > 0);
        linking.fold(LinkedFrom::default(), |all, links| LinkedFrom {
            notes: all.notes + 1,
            links: all.links + links,
        })
    }

    /// Every link that leads to no file because two or more have the name it gives, with the note
    /// it is in: the notes `by_path`, each one's links as written.
    pub fn ambiguous(&self) -> Vec<(RelPath, Link)> {
        self.links_where(|link| matches!(link.resolution, Some(Resolution::Ambiguous(_))))
    }

    fn links_where(&self, keep: impl Fn(&Link) -> bool) -> Vec<(RelPath, Link)> {
        let holds = |note: &&Note| note.links.iter().any(&keep);
        let notes = by_path(self.notes.values().filter(holds));
        let links = notes.into_iter().flat_map(|(_, note)| {
            let here = note.links.iter().filter(|link| keep(link));
            here.map(|link| (note.path.clone(), link.clone()))
        });
        links.collect()
    }

    /// Each note's links, as the files they lead to in the order written; a link that leads
    /// nowhere, or is ambiguous, is left out. By path.
    pub fn links(&self) -> BTreeMap<&RelPath, Vec<&RelPath>> {
        let notes = self.notes.values().map(|note| {
            let led = note.links.iter().filter_map(Link::resolved);
            (&note.path, led.collect())
        });
        notes.collect()
    }

    /// The workspace counted, with its tags and folders, and its inbox note on `today` or what lode
    /// refuses while it can't follow a setting.
    pub fn summary(&self, today: Day) -> Summary {
        let items = self.notes.values().flat_map(|note| &note.items);
        let tasks: Vec<_> = items.filter(|i| i.kind == ItemKind::Task).collect();
        let folders: BTreeSet<&str> = (self.notes.keys())
            .flat_map(|path| {
                let path = path.as_str();
                path.match_indices('/').map(move |(i, _)| &path[..i])
            })
            .collect();
        let (inbox, refusing) = match self.settings.inbox_on(today) {
            Ok(inbox) => (Some(inbox), Vec::new()),
            Err(refusing) => (None, vec![refusing]),
        };
        let left_out: Vec<RelPath> = self.left_out.iter().cloned().collect();
        let left_out_why = (!left_out.is_empty()).then(|| mine::left_out_why(&left_out));
        Summary {
            root: self.root.to_string_lossy().into_owned(),
            reads: reads(&self.root),
            notes: self.notes.len(),
            tasks: tasks.len(),
            open_tasks: tasks.iter().filter(|t| t.done == Some(false)).count(),
            problem_tasks: tasks.iter().filter(|t| !t.problems.is_empty()).count(),
            tags: self.tags_matching(""),
            folders: folders.into_iter().map(String::from).collect(),
            left_out,
            left_out_why,
            inbox_label: INBOX_LABEL.into(),
            inbox,
            refusing,
        }
    }

    /// The tags that start with `prefix`, both folded by `search_key`, each with how many notes have
    /// it and whether `prefix` is that tag in full, as a query reads one: most first, then by name.
    pub fn tags_matching(&self, prefix: &str) -> Vec<TagCount> {
        let mut tagged: BTreeMap<&str, usize> = BTreeMap::new();
        for tag in self.notes.values().flat_map(|note| &note.tags) {
            *tagged.entry(tag).or_default() += 1;
        }
        let (start, whole) = (search_key(prefix), tag_key(prefix));
        let tags = (tagged.into_iter())
            .filter(|(tag, _)| search_key(tag).starts_with(&start))
            .map(|(tag, notes)| TagCount {
                tag: tag.to_string(),
                notes,
                exact: tag_key(tag) == whole,
            });
        let mut tags: Vec<TagCount> = tags.collect();
        // Stable: tags on as many notes keep the map's order, by name.
        tags.sort_by_key(|t| Reverse(t.notes));
        tags
    }

    /// The notes list: every note, or those whose path and tags hold each word of `search`, both
    /// folded by `search_key`, in the order of `by_path`. Each title has the words it holds found,
    /// and when searching each row says how closely its name fits. Only with `links` is each
    /// row's `link` worked out.
    pub fn note_rows(&self, search: &str, links: bool) -> Vec<NoteRow> {
        let words = search_key(search);
        let words: Vec<&str> = words.split_whitespace().collect();
        let phrase = words.join(" ");
        let exact_path = (!words.is_empty())
            .then(|| RelPath::of_note(search).ok())
            .flatten()
            .map(|p| search_key(p.as_str()));
        let holds = |path: &str, note: &Note| {
            let tags = search_key(&note.tags.join("\n"));
            (words.iter()).all(|word| path.contains(word) || tags.contains(word))
        };
        (by_path(self.notes()).into_iter())
            .filter(|(path, note)| holds(path, note))
            .map(|(path, note)| NoteRow {
                path: note.path.clone(),
                title: note.title.clone(),
                found: found_in(&note.title, &words),
                fit: (!words.is_empty())
                    .then(|| note_fit(&path, &note.title, &phrase, &words, exact_path.as_deref())),
                link: links.then(|| self.resolver.link_to(&note.path)).flatten(),
                folder: note.path.parent().map(str::to_owned),
                tags: note.tags.clone(),
                open: (note.items.iter())
                    .filter(|item| item.done == Some(false))
                    .count(),
            })
            .collect()
    }

    /// The lines of notes that hold `text`, both folded by `search_key`, `by_path` then line: at
    /// most 200, and none for blank `text`, each with `text` found in it. Each note is read from
    /// disk now, as the scan reads it, since the workspace keeps no note's text; one that is gone
    /// or no longer a note is passed over.
    pub fn search(&self, text: &str) -> Vec<Hit> {
        let key = search_key(text.trim());
        let mut hits = Vec::new();
        if key.is_empty() {
            return hits;
        }
        let notes = by_path(self.notes()).into_iter();
        let paths: Vec<&RelPath> = notes.map(|(_, note)| &note.path).collect();
        let shut = shut(&self.root, self.notes.keys());
        // Some notes at a time, on several threads, so that a common word stops early.
        'notes: for some in paths.chunks(1024) {
            for hit in par_map(some, |path| self.hits(path, &key, &shut))
                .into_iter()
                .flatten()
            {
                hits.push(hit);
                if hits.len() == 200 {
                    break 'notes;
                }
            }
        }
        // Only in the lines kept, not in every line the notes read hold: a common word is in many.
        for hit in &mut hits {
            hit.found = found_in(&hit.text, &[&key]);
        }
        hits
    }

    /// The lines of the note at `path` that hold `key`, folded.
    fn hits(&self, path: &RelPath, key: &str, shut: &BTreeSet<&str>) -> Vec<Hit> {
        let Found::Note(body) = found(&self.root, path, shut) else {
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
                found: Vec::new(),
            })
            .collect()
    }

    /// Reads one file again from disk (added, changed or gone) and says what happened, or
    /// `None` when nothing changed for a client. Links in other notes follow a file that came
    /// or went, unnamed; `heard` names those notes.
    pub fn reload(&mut self, path: &RelPath) -> Option<Event> {
        let before = self.before(path);
        let (event, listed) = self.take(path);
        if event.is_some() {
            self.noted(before.into_iter().collect(), &crate::history::Known::None);
        }
        if listed {
            self.relink();
        }
        event
    }

    /// Reads settings and every file again. A workspace that records catches up on its history.
    /// A folder that no longer opens is `Err`, and the workspace is as it was.
    pub fn rescan(&mut self) -> Result<(), Unopened> {
        let recording = self.history.is_some();
        *self = Workspace::open(&self.root)?;
        if recording {
            crate::history::start(self);
        }
        Ok(())
    }

    /// Applies what the watcher heard, a batch at a time, so a rename's two paths are read
    /// together. A path is read again with everything under it, since a folder moves in or out
    /// whole, and a note whose links lead elsewhere afterwards is `NoteChanged`. A rescan that
    /// finds the folder no longer opens (its `.lode.toml` broke, went, or lost `format = 1`) is
    /// `Err` and leaves the workspace as it was, for the caller to close. A history stopped on a
    /// log lode couldn't read starts again first, if it can.
    pub fn heard(&mut self, news: impl IntoIterator<Item = News>) -> Result<Vec<Event>, Unopened> {
        if let Some(History::Stopped { .. }) = self.history {
            crate::history::start(self);
        }
        let mut paths = BTreeSet::new();
        for news in news {
            let path = match news {
                News::Path(path) => path,
                News::Rescan => return self.rescan().map(|()| vec![Event::Rescanned]),
            };
            let under = |file: &RelPath| {
                let rest = file.as_str().strip_prefix(path.as_str());
                rest.is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
            };
            paths.extend(self.files.iter().filter(|file| under(file)).cloned());
            // Nothing in a folder left out is the mine's, nor are the mines inside it.
            let walked = if left_out(&self.root, &path) {
                Walked::default()
            } else {
                walk(&self.root, &path.to_fs(&self.root))
            };
            self.left_out.retain(|folder| !under(folder));
            self.left_out.extend(walked.left_out);
            paths.extend(walked.files);
        }
        Ok(self.reload_all(paths))
    }

    /// `reload` for several files read together, so that a note gone from one path and come to
    /// another is one note that moved, in the history too: what happened to each, and
    /// `NoteChanged` for every other note whose links lead elsewhere afterwards.
    pub(crate) fn reload_all(&mut self, paths: impl IntoIterator<Item = RelPath>) -> Vec<Event> {
        self.reload_known(paths, crate::history::Known::None)
    }

    /// `reload_all` with what lode's own edit did to a note's identity (`Known::Renamed` or
    /// `Known::Restored`), so the history doesn't have to guess from inode or shape.
    pub(crate) fn reload_known(
        &mut self,
        paths: impl IntoIterator<Item = RelPath>,
        known: crate::history::Known,
    ) -> Vec<Event> {
        let mut listed = false;
        let mut told = BTreeSet::new();
        let mut events = Vec::new();
        let mut before = Vec::new();
        for path in paths {
            let old = self.before(&path);
            let (event, changed) = self.take(&path);
            listed |= changed;
            if let Some(event) = event {
                before.extend(old);
                told.insert(path);
                events.push(event);
            }
        }
        self.noted(before, &known);
        let mut others = BTreeSet::new();
        if listed {
            others.extend(self.relink());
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

    fn noted(&mut self, before: Vec<(RelPath, Option<Note>)>, known: &crate::history::Known) {
        if let Some(History::Recording(log)) = &mut self.history {
            log.noted(&self.root, &self.notes, before, known);
        }
    }

    /// Reads the file at `path` again into the files and the notes: what happened to the note
    /// there, and whether the set of files changed. A note read again has its links led by the
    /// resolver as it is, so a change to the set of files needs `relink` after.
    fn take(&mut self, path: &RelPath) -> (Option<Event>, bool) {
        let mut seen = seen(&self.root, path, &shut(&self.root, [path]));
        if let Seen::Note(note) = &mut seen {
            for link in &mut note.links {
                self.resolver.lead(path, link);
            }
        }
        self.put(path, seen)
    }

    /// `take` with the file at `path` already read and its links left as they are: `open` leads
    /// them once, when every file is in.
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
            (old, Some(new)) => {
                self.notes.insert(path.clone(), new);
                Some(match old {
                    Some(_) => Event::NoteChanged { path },
                    None => Event::NoteAdded { path },
                })
            }
            (Some(_), None) => {
                self.notes.remove(&path);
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
                if self.resolver.lead(path, link) {
                    relinked.insert(path.clone());
                }
            }
        }
        relinked
    }
}

/// What a new image called `name` is called, without its extension: `name` without what a file's
/// name or a link to it can't hold, or `image` when nothing is left.
fn image_stem(name: &str) -> String {
    let stem = match name.rsplit_once('.') {
        Some((stem, extension)) if render::image_mime(extension.trim()).is_some() => stem,
        _ => name,
    };
    // The last five end a link's target, or start its heading or shown text.
    const DROPPED: [char; 13] = [
        '\u{2028}', '\u{2029}', ':', '*', '?', '"', '<', '>', '|', '[', ']', '#', '^',
    ];
    let kept = |c: &char| !c.is_control() && !DROPPED.contains(c);
    let stem: String = stem.chars().filter(kept).collect();
    let stem = stem.trim_matches(|c: char| c.is_whitespace() || c == '.');
    if stem.is_empty() { "image" } else { stem }.into()
}

/// `notes`, each with its path folded by `search_key`, in the order `note_rows`, `search`,
/// `ambiguous`, `backlinks` and `places` list them: folder by folder, the mine's top level first,
/// and by name in each, case and accents aside. As written where those are all that differ, so a
/// folder's own notes are always together.
pub(crate) fn by_path<'n>(notes: impl Iterator<Item = &'n Note>) -> Vec<(String, &'n Note)> {
    fn split(folded: &str) -> (&str, &str) {
        folded.rsplit_once('/').unwrap_or(("", folded))
    }
    let mut notes: Vec<(String, &Note)> = notes
        .map(|note| (search_key(note.path.as_str()), note))
        .collect();
    notes.sort_unstable_by(|(a_fold, a), (b_fold, b)| {
        let (a_dir, a_name) = split(a_fold);
        let (b_dir, b_name) = split(b_fold);
        a_dir
            .split('/')
            .cmp(b_dir.split('/'))
            .then_with(|| a.path.parent().cmp(&b.path.parent()))
            .then_with(|| a_name.cmp(b_name))
            .then_with(|| a.path.cmp(&b.path))
    });
    notes
}

/// What the scan finds at a workspace path.
enum Found {
    /// Nothing, a folder, a symlink or something reached through one, something skipped, or
    /// something in a folder the mine leaves out.
    Nothing,
    /// A file a link can lead to that isn't a note: an attachment, or a `.md` file that isn't
    /// UTF-8.
    File,
    /// A note's text.
    Note(String),
}

/// What is at `path` now. `shut` holds the folders nothing can be read through, as `shut` found
/// them for the paths read together with this one.
fn found(root: &Path, path: &RelPath, shut: &BTreeSet<&str>) -> Found {
    let abs = path.to_fs(root);
    let is_file = fs::symlink_metadata(&abs).is_ok_and(|meta| meta.is_file());
    if !is_file
        || path.as_str().split('/').any(skipped)
        || path.parent().is_some_and(|folder| shut.contains(folder))
    {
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

/// Why a note wasn't made: a file at its path is there already, rather than changed since.
fn taken(e: EditError) -> EditError {
    match e {
        EditError::Changed { what, kept: None } => EditError::Exists { what },
        e => e,
    }
}

/// The folders `paths` are in that nothing can be read through now: each is, or is in, a symlink
/// or a folder the mine leaves out, below the root. A folder is asked once however many of
/// `paths` are in it, so that a scan or a search looks at it once rather than once for each note.
fn shut<'a>(root: &Path, paths: impl IntoIterator<Item = &'a RelPath>) -> BTreeSet<&'a str> {
    let is_link = |at: &Path| fs::symlink_metadata(at).is_ok_and(|meta| meta.is_symlink());
    let mut asked = BTreeMap::new();
    for path in paths {
        if let Some(folder) = path.parent() {
            asked.entry(folder).or_insert_with(|| {
                folders(root, &path.to_fs(root)).any(|at| is_link(at) || mine::leaves_out(at))
            });
        }
    }
    asked
        .into_iter()
        .filter_map(|(folder, shut)| shut.then_some(folder))
        .collect()
}

/// The note at `path` read as if it were at `read_as`, so its items' ids are the ones they would
/// have there; `None` when there is no note at `path`.
pub(crate) fn note_as(root: &Path, path: &RelPath, read_as: &RelPath) -> Option<Note> {
    match found(root, path, &shut(root, [path])) {
        Found::Note(text) => Some(parse::note(read_as, &text)),
        Found::Nothing | Found::File => None,
    }
}

/// `Found`, with a note's text read into a `Note`.
enum Seen {
    Nothing,
    File,
    Note(Note),
}

fn seen(root: &Path, path: &RelPath, shut: &BTreeSet<&str>) -> Seen {
    match found(root, path, shut) {
        Found::Nothing => Seen::Nothing,
        Found::File => Seen::File,
        Found::Note(text) => Seen::Note(parse::note(path, &text)),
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

/// A name `skipped` leaves out, beside the hidden ones.
pub(crate) const NODE_MODULES: &str = "node_modules";

/// Hidden files and folders (`.obsidian`, `.git`, `.trash`) and `NODE_MODULES` are not in the
/// workspace.
pub(crate) fn skipped(name: &str) -> bool {
    name.starts_with('.') || name == NODE_MODULES
}

/// What lode reads of the mine at `root`, as a sentence for showing: what the scan skips
/// (`skipped`, symlinks) and `mine::leaves_out`, in words.
fn reads(root: &Path) -> String {
    format!(
        "lode reads every .md file in {} and its subfolders, but not hidden files and folders, \
         {NODE_MODULES}, symlinks, or a folder with its own {} or {}/.",
        root.display(),
        mine::LODE_TOML,
        mine::OBSIDIAN
    )
}

/// Whether a folder `path` is in, below the root, holds its own `.lode.toml` or `.obsidian/`,
/// which leaves it out of the mine (docs/mine.md). Asked of the folders as they are now.
pub(crate) fn left_out(root: &Path, path: &RelPath) -> bool {
    folders(root, &path.to_fs(root)).any(mine::leaves_out)
}

/// The folders `abs` is in, below `root`, nearest first.
fn folders<'a>(root: &'a Path, abs: &'a Path) -> impl Iterator<Item = &'a Path> {
    abs.ancestors().skip(1).take_while(move |at| *at != root)
}

/// What the scan finds at or under a path. The import walks a vault with its own `Walked`, which
/// copies folders and reports what it leaves out; both skip by `skipped`.
#[derive(Default)]
struct Walked {
    /// The files, by their workspace paths.
    files: Vec<RelPath>,
    /// The folders left out because each holds its own `.lode.toml` or `.obsidian/`.
    left_out: Vec<RelPath>,
}

/// The files at or under `start`, by their workspace paths. Goes into no symlink, no skipped
/// folder and no folder the mine leaves out.
fn walk(root: &Path, start: &Path) -> Walked {
    let mut left_out = Vec::new();
    let walk = WalkDir::new(start)
        .follow_links(false)
        .follow_root_links(false);
    let walk = walk.into_iter().filter_entry(|entry| {
        if entry.path() == root {
            return true;
        }
        let named = (entry.file_name().to_str()).is_some_and(|name| !skipped(name));
        let own = named && entry.file_type().is_dir() && mine::leaves_out(entry.path());
        if own {
            left_out.extend(RelPath::from_fs(root, entry.path()));
        }
        named && !own
    });
    let files = walk
        .filter_map(Result::ok)
        .filter(|entry| entry.file_type().is_file())
        .filter_map(|entry| RelPath::from_fs(root, entry.path()))
        .collect();
    Walked { files, left_out }
}

/// How closely a note's folded title or path fits a non-empty search.
fn note_fit(
    path: &str,
    title: &str,
    phrase: &str,
    words: &[&str],
    exact_path: Option<&str>,
) -> NoteFit {
    let title = search_key(title);
    let joined = title.split_whitespace().collect::<Vec<_>>().join(" ");
    if joined == phrase || exact_path == Some(path) {
        NoteFit::Exact
    } else if joined.starts_with(phrase) {
        NoteFit::Prefix
    } else if words.iter().all(|word| title.contains(word)) {
        NoteFit::Title
    } else {
        NoteFit::Other
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::history::{self, tests::line};
    use crate::model::{NoteActivity, Stretch};
    use crate::write::tests::{MINE, mine, put, rel, workspace};

    /// Each link in the note at `path`, by target, with the file it leads to.
    fn leads(workspace: &Workspace, path: &str) -> Vec<(String, Option<String>)> {
        let note = workspace.note(&rel(path)).unwrap();
        let links = note
            .links
            .iter()
            .map(|l| (l.target.clone(), l.resolved().map(|r| r.to_string())));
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
        let dir = mine("workspace-follows");
        let write = |path: &str, text: &str| put(&dir, &[(path, text)]);
        write("a.md", "See [[b]], ![[pic.png]] and [[c]].\n");
        write("sub/b.md", "# B\n");
        write("pic.png", "");
        put(&dir, &[("bad.md", [0xffu8, 0xfe])]);
        write(".trash/old.md", "[[b]]\n");
        write("node_modules/pkg/readme.md", "[[b]]\n");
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

        write("c.md", "# C\n");
        assert_eq!(
            ws.heard([news("c.md")]).unwrap(),
            [added("c.md"), changed("a.md")]
        );
        assert_eq!(leads(&ws, "a.md"), links("sub/b.md", to("c.md")));

        write("sub/b.md", "# B\n");
        assert_eq!(
            ws.heard([news("sub/b.md")]).unwrap(),
            Vec::<Event>::new(),
            "the same bytes"
        );

        fs::rename(dir.join("sub"), dir.join("moved")).unwrap();
        assert_eq!(
            ws.heard([news("sub")]).unwrap(),
            [removed("sub/b.md"), changed("a.md")]
        );
        assert_eq!(
            ws.heard([news("moved")]).unwrap(),
            [added("moved/b.md"), changed("a.md")]
        );
        assert_eq!(linking(&ws, "moved/b.md"), ["a.md"]);

        write("other/b.md", "# Another B\n");
        assert_eq!(
            ws.heard([news("other")]).unwrap(),
            [added("other/b.md"), changed("a.md")],
            "a second b leaves [[b]] leading to neither"
        );
        let ambiguous = ws.ambiguous();
        let ambiguous: Vec<(&str, &str)> = (ambiguous.iter())
            .map(|(from, link)| (from.as_str(), link.target.as_str()))
            .collect();
        assert_eq!(ambiguous, [("a.md", "b")]);
        assert!(linking(&ws, "moved/b.md").is_empty());
        fs::remove_dir_all(dir.join("other")).unwrap();
        assert_eq!(
            ws.heard([news("other")]).unwrap(),
            [removed("other/b.md"), changed("a.md")]
        );
        assert!(ws.ambiguous().is_empty());
        assert_eq!(linking(&ws, "moved/b.md"), ["a.md"]);

        fs::remove_file(dir.join("c.md")).unwrap();
        assert_eq!(
            ws.heard([news("c.md")]).unwrap(),
            [removed("c.md"), changed("a.md")]
        );
        assert_eq!(leads(&ws, "a.md"), links("moved/b.md", None));
    }

    #[test]
    fn a_folder_with_its_own_lode_toml_is_left_out_and_a_root_that_stops_being_a_mine_closes() {
        let dir = mine("workspace-left-out");
        let write = |path: &str, text: &str| put(&dir, &[(path, text)]);
        write("a.md", "- [ ] Here\n");
        write("Other/b.md", "- [ ] There\n");
        write("Other/.lode.toml", MINE);
        let mut ws = Workspace::open(&dir).unwrap();
        let day = Day::parse("2026-12-10").unwrap();
        let seen = |ws: &Workspace| -> (Vec<String>, Vec<String>) {
            let notes = ws.notes().map(|note| note.path.to_string()).collect();
            let left = ws
                .summary(day)
                .left_out
                .iter()
                .map(RelPath::to_string)
                .collect();
            (notes, left)
        };
        assert_eq!(seen(&ws), (vec!["a.md".into()], vec!["Other".into()]));

        write("Other/b.md", "- [ ] There, changed\n");
        let news = ws.heard([News::Path(rel("Other/b.md"))]).unwrap();
        assert_eq!(news, [], "a note in a folder left out is no news");
        fs::remove_file(dir.join("Other/.lode.toml")).unwrap();
        assert_eq!(ws.heard([News::Rescan]).unwrap(), [Event::Rescanned]);
        let both = vec!["Other/b.md".into(), "a.md".into()];
        assert_eq!(seen(&ws), (both.clone(), vec![]));

        let outside = mine("workspace-left-out-outside");
        fs::write(outside.join("c.md"), "- [ ] Elsewhere\n").unwrap();
        fs::rename(&outside, dir.join("Moved in")).unwrap();
        let news = ws.heard([News::Path(rel("Moved in"))]).unwrap();
        assert_eq!(news, [], "a mine moved in stays its own");
        assert_eq!(seen(&ws), (both.clone(), vec!["Moved in".into()]));
        write("Moved in/Its own/.lode.toml", MINE);
        ws.heard([News::Path(rel("Moved in/Its own"))]).unwrap();
        assert_eq!(
            seen(&ws),
            (both, vec!["Moved in".into()]),
            "the mine moved in has it"
        );

        write(".lode.toml", "inbox = \"Inbox.md\"\n");
        let closed = ws.heard([News::Rescan]);
        assert!(closed.is_err(), "{closed:?}");
    }

    #[test]
    fn a_note_is_saved_as_text_only_over_what_was_read() {
        let before = "# Trip\r\n- [ ] Pack\r\n";
        let mixed = "One\nTwo\r\n";
        let mut ws = workspace("workspace-save", &[("n.md", before), ("mixed.md", mixed)]);
        crate::history::start(&mut ws);
        let (n, file) = (rel("n.md"), ws.root().join("n.md"));
        let read = ws.read_note(&n).unwrap();
        assert_eq!(read.text, before, "line endings as written");
        assert_eq!((read.title.as_str(), read.eol.as_str()), ("n", "\r\n"));
        let first = ws.read_note(&rel("mixed.md")).unwrap().eol;
        assert_eq!(first, "\n", "a new line ends as the first one does");

        let after = "# Trip\r\n- [x] Pack\r\n- [ ] Book\r\n";
        let saved = ws.save_note(&n, &read.text, after).unwrap();
        assert_eq!(fs::read_to_string(&file).unwrap(), after);
        assert_eq!(ws.note(&n).unwrap().items.len(), 3, "read again at once");
        let days = crate::history::activity(&ws).days;
        let logged = days
            .last()
            .map(|d| (d.changed, d.tasks_done, d.tasks_added));
        assert_eq!(logged, Some((1, 1, 1)));

        let modified = || fs::metadata(&file).unwrap().modified().unwrap();
        let at = modified();
        let same = ws.save_note(&n, after, after).unwrap();
        assert!(same.undo.files.is_empty(), "{same:?}");
        assert_eq!(modified(), at, "the same text isn't written again");

        for (expected, new) in [(before, "mine"), (before, before)] {
            let stale = ws.save_note(&n, expected, new);
            assert!(
                matches!(stale, Err(EditError::Changed { kept: None, .. })),
                "{stale:?}"
            );
            assert_eq!(fs::read_to_string(&file).unwrap(), after);
        }
        edit::undo(&mut ws, &saved.undo).unwrap();
        assert_eq!(fs::read_to_string(&file).unwrap(), before);

        fs::remove_file(&file).unwrap();
        let gone = ws.save_note(&n, before, after);
        assert!(matches!(gone, Err(EditError::Changed { .. })), "{gone:?}");
        assert!(!file.exists(), "a removed note isn't made again");
        let gone = ws.read_note(&n);
        assert!(matches!(gone, Err(EditError::NotFound { .. })), "{gone:?}");
    }

    #[test]
    fn a_note_is_made_with_its_folders_and_only_where_a_note_can_be() {
        let files = [
            ("a.md", "See [[New]].\n"),
            ("Other/.lode.toml", MINE),
            ("Other/b.md", "# B\n"),
        ];
        let mut ws = workspace("workspace-create", &files);
        let new = rel("Trips/2026/New.md");
        let made = ws.create_note(" Trips/2026/New ", "- [ ] Pack\n").unwrap();
        assert_eq!(made.path, new, "named as typed, with .md");
        assert_eq!(ws.read_note(&new).unwrap().text, "- [ ] Pack\n");
        assert_eq!(linking(&ws, new.as_str()), ["a.md"], "links lead to it");
        edit::undo(&mut ws, &made.undo).unwrap();
        assert!(ws.note(&new).is_none() && !new.to_fs(ws.root()).exists());

        let twice = ws.create_note("a", "");
        assert!(matches!(twice, Err(EditError::Exists { .. })), "{twice:?}");
        let kept = fs::read_to_string(ws.root().join("a.md")).unwrap();
        assert_eq!(kept, "See [[New]].\n");
        for path in ["New.MD", "Plans/", "Other/New.md", "node_modules/New.md"] {
            let refused = ws.create_note(path, "");
            assert!(
                matches!(refused, Err(EditError::Refused { .. })),
                "{path}: {refused:?}"
            );
            assert!(!ws.root().join(path).exists(), "{path}");
        }
        let left_out = ws.save_note(&rel("Other/b.md"), "# B\n", "mine");
        assert!(
            matches!(left_out, Err(EditError::Refused { .. })),
            "{left_out:?}"
        );
    }

    /// Three notes `workspace` can lose, last changed on 2 November and only their owner's to
    /// read: one with a task the history saw written the day before, one known only from git
    /// (`file: None` in history), and one with no words. Besides, a note that links to the first,
    /// which also links to itself, and a folder left out.
    fn to_lose(name: &str) -> (Workspace, &'static str) {
        let text = "# Trip\r\n- [ ] Pack\nSee [[#Trip]]";
        let log = |src, key, at, path| {
            [("created", None), ("task-added", Some("Pack"))]
                .map(|(what, task)| line(src, key, at, what, path, task))
                .concat()
        };
        let live = log("live", "k", "2026-11-01T12:00:00Z", "Trip.md");
        // Logged after its file's mtime (2 Nov), so `catch_up` leaves `Chain.file` as `None`.
        let git = log("git", "g", "2026-11-03T12:00:00Z", "Git.md");
        let files = [
            ("Trip.md", text),
            ("Git.md", "# Git\n- [ ] Pack\n"),
            ("Empty.md", ""),
            ("a.md", "See [[Trip]], [[Trip]].\n"),
            ("Other/.lode.toml", MINE),
            ("Other/b.md", "# B\n"),
            (".lode/history/other.jsonl", live.as_str()),
            (".lode/history/git.jsonl", git.as_str()),
        ];
        let mut ws = workspace(name, &files);
        for path in ["Trip.md", "Git.md", "Empty.md"] {
            let file = fs::File::options()
                .write(true)
                .open(ws.root().join(path))
                .unwrap();
            let at = std::time::UNIX_EPOCH + std::time::Duration::from_secs(1_793_620_800);
            file.set_modified(at).unwrap();
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                file.set_permissions(fs::Permissions::from_mode(0o600))
                    .unwrap();
            }
        }
        history::start(&mut ws);
        (ws, text)
    }

    /// What the history knows of the note at `path`, wherever that is, and the day its task was
    /// added.
    fn past(ws: &Workspace, path: &str) -> (NoteActivity, Option<Day>) {
        let notes = history::activity(ws).notes;
        let note = notes.into_iter().find(|note| note.path == rel(path));
        let added = history::added(ws).unwrap();
        let note = NoteActivity {
            path: rel("n.md"),
            ..note.unwrap()
        };
        (note, added.get(&(rel(path), "Pack".into())).copied())
    }

    #[test]
    fn a_note_renamed_is_the_same_note_elsewhere_and_undo_brings_it_back() {
        let (mut ws, text) = to_lose("workspace-rename");
        let on_disk = |ws: &Workspace, path: &str| fs::read_to_string(ws.root().join(path)).ok();
        // Everything a note keeps: its text, who may read it, when it changed, and its history.
        let all = |ws: &Workspace, path: &str| {
            let meta = fs::metadata(ws.root().join(path)).unwrap();
            let file = (meta.permissions(), meta.modified().unwrap());
            (on_disk(ws, path), file, past(ws, path))
        };
        for (from, typed, to, linked) in [
            ("Trip.md", "Voyage", "Voyage.md", &["Voyage.md"][..]),
            (
                "Trip.md",
                " Old/2026/Trip.md ",
                "Old/2026/Trip.md",
                &["a.md", "a.md", "Old/2026/Trip.md"],
            ),
            ("Git.md", "GitMoved", "GitMoved.md", &[]),
            ("Empty.md", "Full", "Full.md", &[]),
        ] {
            let was = all(&ws, from);
            let moved = ws.rename_note(&rel(from), typed).unwrap();
            assert_eq!(moved.path, rel(to));
            assert_eq!(all(&ws, to), was, "{from} at {to}");
            assert_eq!(on_disk(&ws, from), None);
            assert_eq!(linking(&ws, to), linked, "a link by its name follows it");
            edit::undo(&mut ws, &moved.undo).unwrap();
            ws.rescan().unwrap();
            assert_eq!(all(&ws, from), was, "{from} back from {to}");
            assert_eq!(on_disk(&ws, to), None);
        }
        let others = LinkedFrom { notes: 1, links: 2 };
        assert_eq!(ws.linked_from(&rel("Trip.md")), others, "but not itself");

        // Undoing a rename of an empty note whose inode changed still keeps its key.
        let empty_key = past(&ws, "Empty.md").0.key;
        let moved = ws.rename_note(&rel("Empty.md"), "Full").unwrap();
        let full = ws.root().join("Full.md");
        fs::remove_file(&full).unwrap();
        fs::write(&full, "").unwrap();
        edit::undo(&mut ws, &moved.undo).unwrap();
        assert_eq!(past(&ws, "Empty.md").0.key, empty_key);

        let moved = ws.rename_note(&rel("Trip.md"), "Voyage").unwrap();
        put(ws.root(), &[("Voyage.md", "theirs")]);
        let stale = edit::undo(&mut ws, &moved.undo);
        assert!(matches!(stale, Err(EditError::Changed { .. })), "{stale:?}");
        assert_eq!(on_disk(&ws, "Voyage.md").as_deref(), Some("theirs"));
        assert_eq!(on_disk(&ws, "Trip.md"), None, "nothing is put back");
        put(ws.root(), &[("Voyage.md", text)]);
        edit::undo(&mut ws, &moved.undo).unwrap();

        let same = ws.rename_note(&rel("Trip.md"), "Trip").unwrap();
        assert!(same.undo.files.is_empty(), "{same:?}");
        for (path, to, kind) in [
            ("Trip.md", "a", "exists"),
            ("Trip.md", "Trip.MD", "refused"),
            ("Trip.md", "Other/Trip", "refused"),
            ("Gone.md", "New", "not-found"),
            ("Other/b.md", "New", "not-found"),
        ] {
            let refused = ws.rename_note(&rel(path), to).unwrap_err();
            let said = serde_json::to_value(refused).unwrap();
            assert_eq!(said["error"], kind, "{path} to {to}");
        }
        assert_eq!(on_disk(&ws, "Trip.md").as_deref(), Some(text));
        assert!(on_disk(&ws, "a.md").unwrap().starts_with("See [[Trip]]"));
        assert_eq!(
            on_disk(&ws, "New.md").or(on_disk(&ws, "Other/Trip.md")),
            None
        );
    }

    #[test]
    fn a_note_deleted_comes_back_whole_unless_another_took_its_place() {
        let (mut ws, text) = to_lose("workspace-delete");
        let (path, file) = (rel("Trip.md"), ws.root().join("Trip.md"));
        let first = past(&ws, "Trip.md");
        assert_eq!(first.1, Day::parse("2026-11-01").ok(), "{first:?}");
        for (path, text) in [
            ("Trip.md", text),
            ("Git.md", "# Git\n- [ ] Pack\n"),
            ("Empty.md", ""),
        ] {
            let was = past(&ws, path);
            let gone = ws.delete_note(&rel(path)).unwrap();
            assert!(ws.note(&rel(path)).is_none() && !ws.root().join(path).exists());
            edit::undo(&mut ws, &gone.undo).unwrap();
            ws.rescan().unwrap();
            assert_eq!(ws.text(&rel(path)).as_deref(), Some(text));
            assert_eq!(past(&ws, path), was, "the note it was, no newer");
        }
        assert_eq!(linking(&ws, "Trip.md"), ["a.md", "a.md", "Trip.md"]);

        // Reusing a deleted path in between (create, rename, or add task) still restores the
        // original note's key and task age when both edits are undone.
        let day = Day::parse("2026-11-10").unwrap();
        let reuse: [fn(&mut Workspace, Day) -> Undo; 3] = [
            |ws, _| ws.create_note("Trip", "# Other\n").unwrap().undo,
            |ws, _| ws.rename_note(&rel("Empty.md"), "Trip").unwrap().undo,
            |ws, day| {
                let req = crate::CreateRequest {
                    text: "Added".into(),
                    place: Some(crate::Place {
                        path: rel("Trip.md"),
                        at: crate::At::End,
                    }),
                    changes: Vec::new(),
                };
                edit::create(ws, &req, day).unwrap().undo
            },
        ];
        for between in reuse {
            let gone = ws.delete_note(&path).unwrap();
            let mid = between(&mut ws, day);
            edit::undo(&mut ws, &mid).unwrap();
            edit::undo(&mut ws, &gone.undo).unwrap();
            ws.rescan().unwrap();
            assert_eq!(past(&ws, "Trip.md"), first);
        }

        // Creating a new empty note where one was deleted is a new note, not `Restored`.
        let old_empty = past(&ws, "Empty.md").0.key;
        ws.delete_note(&rel("Empty.md")).unwrap();
        ws.create_note("Empty", "").unwrap();
        assert_ne!(past(&ws, "Empty.md").0.key, old_empty);

        // External reappearance with a duplicate line (identical MinHash shape) is still new.
        let before_ext = past(&ws, "Trip.md").0.key;
        ws.delete_note(&path).unwrap();
        fs::write(&file, format!("{text}\n- [ ] Pack\n")).unwrap();
        ws.reload(&path);
        assert_ne!(past(&ws, "Trip.md").0.key, before_ext);

        let before_stale = past(&ws, "Trip.md").0.key;
        let gone = ws.delete_note(&path).unwrap();
        fs::write(&file, "theirs").unwrap();
        let stale = edit::undo(&mut ws, &gone.undo);
        assert!(matches!(stale, Err(EditError::Changed { .. })), "{stale:?}");
        assert_eq!(fs::read_to_string(&file).unwrap(), "theirs");
        ws.reload(&path);
        let other = past(&ws, "Trip.md").0;
        assert_ne!(other.key, before_stale, "another note at its path");

        for lost in ["Gone.md", "Other/b.md"] {
            let lost = ws.delete_note(&rel(lost));
            assert!(matches!(lost, Err(EditError::NotFound { .. })), "{lost:?}");
        }
        assert!(ws.root().join("Other/b.md").exists());
    }

    #[test]
    fn an_image_goes_beside_its_note_under_a_name_only_it_has_so_every_embed_leads_to_its_own() {
        let files = [
            ("n.md", ""),
            ("A/n.md", ""),
            ("B/n.md", ""),
            ("A/Taken.PNG", ""),
            ("Other/.lode.toml", MINE),
            ("Other/n.md", ""),
        ];
        let mut ws = workspace("workspace-image", &files);
        // Put there by another program since the mine was read.
        put(ws.root(), &[("unread.png", "theirs")]);
        let png = b"\x89PNG\r\n\x1a\n";
        let odd = "C:\\x/../.a|b [1]#^ & *c*?.png";
        let mut all = Vec::new();
        // Each made after those above it.
        for (note, name, mime, path) in [
            ("A/n.md", None, "image/png", "A/image.png"),
            ("B/n.md", None, "IMAGE/PNG; x=1", "B/image-2.png"),
            ("n.md", None, "image/png", "image-3.png"),
            ("n.md", Some("taken.png"), "", "taken-2.png"),
            ("n.md", Some("unread.png"), "", "unread-2.png"),
            ("n.md", Some("Me.JPG"), "image/jpeg", "Me.jpg"),
            ("n.md", Some("v1.2"), "image/gif", "v1.2.gif"),
            (
                "n.md",
                Some(odd),
                "application/octet-stream",
                "ab 1 & c.png",
            ),
            ("n.md", Some("..#.png"), "image/webp", "image.webp"),
        ] {
            let note = rel(note);
            let made = ws.create_image(&note, name, mime, png).unwrap();
            let embed = format!("![[{}]]", rel(path).file_name());
            assert_eq!((made.path.as_str(), &made.embed), (path, &embed));
            assert_eq!(fs::read(made.path.to_fs(ws.root())).unwrap(), png, "{path}");
            let text = ws.text(&note).unwrap() + &embed + "\n";
            put(ws.root(), &[(note.as_str(), text)]);
            ws.reload(&note);
            all.push((note, made.path));
        }
        let theirs = fs::read(ws.root().join("unread.png")).unwrap();
        assert_eq!(theirs, b"theirs", "no file is written over");
        ws.rescan().unwrap();
        for (note, image) in all {
            let from: Vec<_> = (ws.backlinks(&image).into_iter().map(|(n, _)| n)).collect();
            assert_eq!(from, [note], "{image}");
        }

        let before = ws.files().count();
        let big = vec![0; IMAGE_LIMIT + 1];
        for (note, mime, bytes) in [
            ("n.md", "image/tiff", &png[..]),
            ("n.md", "", png),
            ("n.md", "image/png", b""),
            ("n.md", "image/png", &big),
            ("n.txt", "image/png", png),
        ] {
            let refused = ws.create_image(&rel(note), None, mime, bytes);
            assert!(
                matches!(refused, Err(EditError::Refused { .. })),
                "{note}, {mime}: {refused:?}"
            );
        }
        for folder in ["Gone", "Other"] {
            let note = rel(&format!("{folder}/n.md"));
            let lost = ws.create_image(&note, Some("new.png"), "", png);
            assert!(matches!(lost, Err(EditError::NotFound { .. })), "{lost:?}");
            assert!(!ws.root().join(folder).join("new.png").exists());
        }
        ws.rescan().unwrap();
        assert_eq!(ws.files().count(), before, "a refusal writes nothing");
    }

    #[test]
    fn a_summary_counts_notes_tasks_tags_and_folders() {
        let ws = workspace(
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
    }

    #[test]
    fn tags_are_found_by_how_they_start_and_exact_only_as_a_query_finds_them() {
        let text = "#música #Musical #ore/silver #ʻaʻā #amúsica\n";
        let ws = workspace(
            "workspace-tags",
            &[("a.md", text), ("b.md", "#ore/silver #ore")],
        );
        for (typed, want, exactly) in [
            ("musica", &["Musical", "música"][..], None),
            ("MÚSICA", &["Musical", "música"], Some("música")),
            ("musical", &["Musical"], Some("Musical")),
            ("aa", &["ʻaʻā"], None),
            ("ore", &["ore/silver", "ore"], Some("ore")),
            ("ore/", &["ore/silver"], None),
            ("silver", &[], None),
        ] {
            let found = ws.tags_matching(typed);
            let tags: Vec<&str> = found.iter().map(|t| t.tag.as_str()).collect();
            assert_eq!(tags, want, "{typed}");
            let exact: Vec<&str> = (found.iter().filter(|t| t.exact))
                .map(|t| t.tag.as_str())
                .collect();
            assert_eq!(exact, Vec::from_iter(exactly), "{typed}, in full");
        }
    }

    #[test]
    fn search_finds_lines_and_notes_with_case_and_accents_folded() {
        let long = format!("kilauea {}", "x".repeat(300));
        let ws = workspace(
            "workspace-search",
            &[
                (
                    "b.md",
                    "# Kīlauea\n\n  Lava from KILAUEA reached the sea. \r\nAsh.\n",
                ),
                ("a.md", &long),
                ("Trips/Tromsø.md", "- [ ] Dvořák in Tromsø\n"),
                ("pic.png", "kilauea"),
            ],
        );
        // Words in {braces} are those found.
        let marked = |text: &str| {
            let stretches = text.split(['{', '}']).enumerate();
            let stretch = |(n, s): (usize, &str)| match n % 2 {
                0 => Stretch::Text { text: s.into() },
                _ => Stretch::Found { found: s.into() },
            };
            stretches
                .filter(|(_, s)| !s.is_empty())
                .map(stretch)
                .collect()
        };
        let hit = |path: &str, line, text: &str| Hit {
            path: rel(path),
            line,
            text: text.replace(['{', '}'], ""),
            found: marked(text),
        };
        assert_eq!(
            ws.search("Kilauea"),
            [
                hit("a.md", 0, &format!("{{kilauea}}{}", &long[7..200])),
                hit("b.md", 0, "# {Kīlauea}"),
                hit("b.md", 2, "Lava from {KILAUEA} reached the sea."),
            ]
        );
        assert_eq!(ws.search("Kīlauea").len(), 3);
        for (typed, line) in [
            ("dvorak", "- [ ] {Dvořák} in Tromsø"),
            ("tromso", "- [ ] Dvořák in {Tromsø}"),
            ("Dvořák in Tromso", "- [ ] {Dvořák in Tromsø}"),
        ] {
            assert_eq!(
                ws.search(typed),
                [hit("Trips/Tromsø.md", 0, line)],
                "{typed}"
            );
        }
        assert!(ws.search(" ").is_empty());
        assert_eq!(
            ws.note_rows("TROMSO trips", false),
            [NoteRow {
                path: rel("Trips/Tromsø.md"),
                title: "Tromsø".into(),
                found: marked("{Tromsø}"),
                fit: Some(NoteFit::Other),
                link: None,
                folder: Some("Trips".into()),
                tags: Vec::new(),
                open: 1,
            }],
            "each word in the path, the title's found"
        );
        let empty = ws.note_rows("", false);
        assert_eq!(empty.len(), 3);
        assert!(empty.iter().all(|row| row.fit.is_none()));
        // Fit levels: folded exact title, path with/without .md, prefix, word order, tag-only.
        let ws = workspace(
            "workspace-note-fit",
            &[
                ("Volcanoes/Kīlauea.md", "# Kīlauea\n"),
                ("Trips/Tromsø.md", "# Tromsø\n"),
                ("Plan Trip.md", "# Plan Trip\n"),
                ("Trip Plan.md", "# Trip Plan\n"),
                ("Ash.md", "# Ash\n#lava\n"),
                ("Concepts/Lava.md", "# Lava\n"),
            ],
        );
        let fits = |q: &str| -> Vec<(String, Option<NoteFit>)> {
            ws.note_rows(q, false)
                .into_iter()
                .map(|r| (r.title, r.fit))
                .collect()
        };
        assert_eq!(fits("kilauea"), [("Kīlauea".into(), Some(NoteFit::Exact))]);
        assert_eq!(
            fits("Trips/Tromso"),
            [("Tromsø".into(), Some(NoteFit::Exact))]
        );
        assert_eq!(
            fits("Trips/Tromso.md"),
            [("Tromsø".into(), Some(NoteFit::Exact))]
        );
        assert_eq!(fits("kil"), [("Kīlauea".into(), Some(NoteFit::Prefix))]);
        assert_eq!(
            fits("trip plan"),
            [
                ("Plan Trip".into(), Some(NoteFit::Title)),
                ("Trip Plan".into(), Some(NoteFit::Exact)),
            ]
        );
        assert_eq!(
            fits("lava"),
            [
                ("Ash".into(), Some(NoteFit::Other)),
                ("Lava".into(), Some(NoteFit::Exact)),
            ]
        );
    }
}
