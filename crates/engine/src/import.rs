//! `lode import VAULT MINE`: an Obsidian vault, or a lode workspace from before the mine, copied
//! into a new mine and translated as docs/mine.md's "What a mine doesn't have" says. Nothing is
//! written to the vault. Every note is read and translated, and every other file opened, before
//! the first write; the other files are copied after the notes, and the mine's `.lode.toml` is
//! written last, so an import cut short leaves a folder that isn't a mine.

use crate::fields::{self, Kind};
use crate::history::FOLDER as HISTORY;
use crate::mine::{self, LODE_TOML, OBSIDIAN};
use crate::model::{ItemKind, Link, LinkForm, RelPath, Resolution, Status};
use crate::parse::{self, HIDDEN, Layout};
use crate::resolve::{self, Resolver};
use crate::settings;
use crate::workspace::{NODE_MODULES, skipped};
use crate::write::{self, Folder};
use pulldown_cmark::{Event, LinkType, Tag, TagEnd};
use regex::Regex;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap};
use std::fs;
use std::io::Read;
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::sync::LazyLock;
use walkdir::WalkDir;

/// What an import made, and what it couldn't translate or didn't copy.
#[derive(Debug, Serialize)]
pub struct Imported {
    pub mine: PathBuf,
    pub notes: usize,
    pub attachments: usize,
    /// In the order of the vault's paths, then lines; what concerns no note first.
    pub reported: Vec<Reported>,
}

/// One thing the importer couldn't translate or didn't copy.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize)]
pub struct Reported {
    /// The file, or the folder ending in `/`, from the vault's root; none for what concerns the
    /// vault as a whole.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    /// Counted from 1.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub line: Option<u32>,
    pub what: String,
}

impl Reported {
    fn vault(what: impl Into<String>) -> Self {
        Reported {
            path: None,
            line: None,
            what: what.into(),
        }
    }

    /// About the file or folder at `path` that isn't copied, and `why`.
    fn left_out(path: &str, folder: bool, why: &str) -> Self {
        Reported::entry(path, folder, format!("isn't copied: {why}"))
    }

    /// About the file or folder at `path`, from the vault's root: a folder is written with a
    /// trailing `/`.
    fn entry(path: &str, folder: bool, what: impl Into<String>) -> Self {
        Reported {
            path: Some(if folder {
                format!("{path}/")
            } else {
                path.to_string()
            }),
            line: None,
            what: what.into(),
        }
    }

    fn at(path: &str, line: u32, what: impl Into<String>) -> Self {
        Reported {
            path: Some(path.to_string()),
            line: Some(line + 1),
            what: what.into(),
        }
    }
}

/// Copies the vault at `vault` into a new mine at `mine`, translating its notes and settings.
/// Refused, with nothing written, when docs/mine.md says no mine may be made at `mine`, when
/// `mine` is in `vault`, or when the vault can't be read.
pub fn import(vault: &Path, mine: &Path) -> Result<Imported, String> {
    let (vault, old) = mine::importable(vault)?;
    let target = mine::makeable(mine, &vault)?;
    let mut reported = Vec::new();
    let obsidian = Obsidian::read(&vault, &mut reported);
    let walked = walk(&vault, &obsidian, &mut reported)?;
    let history = history(&vault, &mut reported)?;
    let lode_toml = settings_for(old, &obsidian, &mut reported)?;
    let translated = Translated::of(&vault, &walked, &obsidian, &mut reported)?;
    let (notes, attachments) = (translated.notes.len(), translated.attachments.len());
    fill(
        &vault,
        &target,
        &walked,
        &translated,
        &history,
        &lode_toml,
        &mut reported,
    )?;
    reported.sort();
    Ok(Imported {
        mine: target,
        notes,
        attachments,
        reported,
    })
}

/// The vault's notes and attachments as the mine gets them, read before the first write.
struct Translated {
    /// Each note, translated, with the metadata of the file its text was read from.
    notes: Vec<(RelPath, String, fs::Metadata)>,
    /// Each attachment, copied as it is after the notes. Each is opened once here, so one that
    /// can't be read refuses the import before anything is written, but none is held, so a
    /// vault's attachments are never all in memory.
    attachments: Vec<RelPath>,
}

impl Translated {
    /// Each of the walked files read, and each note translated. Refused when one can't be read.
    fn of(
        vault: &Path,
        walked: &Walked,
        obsidian: &Obsidian,
        reported: &mut Vec<Reported>,
    ) -> Result<Translated, String> {
        let in_vault = InVault::new(walked.files.iter().chain(&walked.templates));
        let in_mine = Resolver::new(walked.files.iter());
        let mut translated = Translated {
            notes: Vec::new(),
            attachments: Vec::new(),
        };
        let mut unknown = BTreeMap::new();
        for path in &walked.files {
            let at = path.to_fs(vault);
            let mut file = fs::File::open(&at).map_err(|e| unreadable(&at, &e))?;
            if path.extension() != Some("md") {
                translated.attachments.push(path.clone());
                continue;
            }
            let mut bytes = Vec::new();
            file.read_to_end(&mut bytes)
                .map_err(|e| unreadable(&at, &e))?;
            let source = file.metadata().map_err(|e| unreadable(&at, &e))?;
            let Ok(text) = String::from_utf8(bytes) else {
                reported.push(Reported::entry(
                    path.as_str(),
                    false,
                    "isn't UTF-8 text, so it is copied as it is and lode reads it as an attachment",
                ));
                translated.attachments.push(path.clone());
                continue;
            };
            let translation = Translation {
                path,
                obsidian,
                in_vault: &in_vault,
                in_mine: &in_mine,
                templates: &walked.templates,
            };
            let text = translation.of(&text, reported, &mut unknown);
            translated.notes.push((path.clone(), text, source));
        }
        unknown_symbols(unknown, reported);
        Ok(translated)
    }
}

/// Writes the mine at `target`: every folder `walked` found, and lode's own under `.lode/`, then
/// the notes `translated` holds, then each attachment and history log copied from `vault`, then,
/// once all of them are on disk (and on Linux the folders too), `lode_toml`, so an import cut
/// short leaves a folder that isn't a mine. Until then each folder has its permissions in the
/// vault and its owner's to read, write and pass, so the person can delete what is left. Each
/// takes its own last, once `target` is a mine; one that can't is reported.
fn fill(
    vault: &Path,
    target: &Path,
    walked: &Walked,
    translated: &Translated,
    history: &History,
    lode_toml: &str,
    reported: &mut Vec<Reported>,
) -> Result<(), String> {
    let cut_short = |what: String| {
        format!(
            "{what}. {} holds part of the import and isn't a mine; delete it and run lode import \
             again. Nothing in {} changed.",
            target.display(),
            vault.display()
        )
    };
    let unwritten =
        |path: &str, e: write::WriteError| cut_short(format!("can't write {path}: {e}"));
    let read = |at: &Path| {
        fs::File::open(at).map_err(|e| cut_short(format!("can't read {}: {e}", at.display())))
    };
    let named = |folder: &Folder| {
        folder
            .path()
            .map_or(target.display().to_string(), String::from)
    };
    let folders = std::iter::once((Folder::Root, &walked.root))
        .chain((walked.folders.iter()).map(|(path, source)| (Folder::In(path), source)))
        .chain((history.folders.iter()).map(|(path, source)| (Folder::Own(path), source)));
    let folders: Vec<(Folder, &fs::Metadata)> = folders.collect();
    for (folder, source) in &folders {
        write::create_folder_as_of(target, *folder, source).map_err(|e| match folder {
            // The first write: nothing of the import is in it yet, though the folder may be made.
            Folder::Root => format!(
                "can't make {}: {e}; the import wrote nothing in it, and nothing in {} changed",
                target.display(),
                vault.display()
            ),
            _ => cut_short(format!("can't make {}: {e}", named(folder))),
        })?;
    }
    for (path, text, source) in &translated.notes {
        write::create_as_of(target, path, &mut text.as_bytes(), &|| Ok(source.clone()))
            .map_err(|e| unwritten(path.as_str(), e))?;
    }
    for path in &translated.attachments {
        let file = read(&path.to_fs(vault))?;
        write::create_as_of(target, path, &mut &file, &|| file.metadata())
            .map_err(|e| unwritten(path.as_str(), e))?;
    }
    for name in &history.files {
        let path = format!("{HISTORY}/{name}");
        let file = read(&vault.join(HISTORY).join(name))?;
        write::create_own_as_of(target, &path, &mut &file, &|| file.metadata())
            .map_err(|e| unwritten(&path, e))?;
    }
    write::sync_made(target)
        .map_err(|e| cut_short(format!("can't sync the files written: {e}")))?;
    write::create_own(target, LODE_TOML, lode_toml.as_bytes())
        .map_err(|e| unwritten(LODE_TOML, e))?;
    // Deepest first, the mine's own last: a folder that doesn't let its owner pass would stop the
    // ones in it. One that fails doesn't stop the others.
    for (folder, source) in folders.iter().rev() {
        if let Err(e) = write::keep_folder_as_of(target, *folder, source) {
            let what = |taken| {
                format!(
                    "couldn't take {taken} ({e}), so its owner can still read, write and pass \
                     it"
                )
            };
            // The mine's own folder has no path from the vault's root: it is the vault's.
            reported.push(match folder.path() {
                Some(path) => Reported::entry(path, true, what("its permissions in the vault")),
                None => Reported::vault(format!(
                    "the mine's own folder {}",
                    what("the vault's permissions")
                )),
            });
        }
    }
    Ok(())
}

/// The folder of lode's own data, in a vault from before the mine and in a mine.
const LODE: &str = ".lode";

/// The vault's history log.
#[derive(Default)]
struct History {
    /// `.lode/` and the log's folder, each with its metadata; none when the vault has no log.
    folders: Vec<(&'static str, fs::Metadata)>,
    /// Each file's name.
    files: Vec<String>,
}

/// The Tasks plugin's settings.
const TASKS: &str = "plugins/obsidian-tasks-plugin/data.json";
/// The daily notes plugin's settings.
const DAILY_NOTES: &str = "daily-notes.json";
/// The templates plugin's settings.
const TEMPLATES: &str = "templates.json";
/// Which core plugins are on.
const CORE_PLUGINS: &str = "core-plugins.json";
/// The `.obsidian/` files the importer reads. Every other setting is reported as not copied.
const READ: [&str; 4] = [TASKS, DAILY_NOTES, TEMPLATES, CORE_PLUGINS];
/// The folder in `.obsidian/` with a folder for each community plugin.
const PLUGINS: &str = "plugins";

/// What the importer reads of a vault's `.obsidian/` settings.
#[derive(Default)]
struct Obsidian {
    /// The type of each status the Tasks plugin has, by its symbol.
    statuses: HashMap<char, StatusType>,
    /// The daily notes folder and format, when the plugin is on.
    daily: Setting<DailyNotes>,
    /// The templates folder, without a leading or trailing `/`.
    templates: Option<String>,
}

#[derive(Clone, Copy, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
enum StatusType {
    Todo,
    InProgress,
    Done,
    Cancelled,
    NonTask,
    /// Any type a later Tasks plugin adds: left as it is.
    #[serde(other)]
    Other,
}

#[derive(Default, Deserialize)]
struct TasksData {
    #[serde(default, rename = "globalFilter")]
    global_filter: String,
    #[serde(default, rename = "statusSettings")]
    status_settings: StatusSettings,
}

#[derive(Default, Deserialize)]
struct StatusSettings {
    #[serde(default, rename = "coreStatuses")]
    core: Vec<TasksStatus>,
    #[serde(default, rename = "customStatuses")]
    custom: Vec<TasksStatus>,
}

#[derive(Deserialize)]
struct TasksStatus {
    symbol: String,
    name: String,
    r#type: StatusType,
}

#[derive(Default, Deserialize)]
struct DailyNotes {
    #[serde(default)]
    folder: String,
    #[serde(default)]
    format: String,
}

#[derive(Deserialize)]
struct Templates {
    #[serde(default)]
    folder: String,
}

impl Obsidian {
    /// The vault's settings the importer translates. A file it can't read is reported, and its
    /// settings aren't translated.
    fn read(vault: &Path, reported: &mut Vec<Reported>) -> Obsidian {
        let dir = vault.join(OBSIDIAN);
        let tasks: TasksData = setting(&dir, TASKS, reported).found().unwrap_or_default();
        let daily: Setting<DailyNotes> = setting(&dir, DAILY_NOTES, reported);
        let templates: Option<Templates> = setting(&dir, TEMPLATES, reported).found();
        let core: Option<serde_json::Value> = setting(&dir, CORE_PLUGINS, reported).found();
        let mut obsidian = Obsidian::default();

        if !tasks.global_filter.trim().is_empty() {
            reported.push(Reported::vault(format!(
                "the Tasks plugin's global filter {:?} isn't kept: in a mine every checkbox item \
                 is a task",
                tasks.global_filter
            )));
        }
        let all = tasks.status_settings.core.into_iter();
        for status in all.chain(tasks.status_settings.custom) {
            let mut symbol = status.symbol.chars();
            if let (Some(c), None) = (symbol.next(), symbol.next()) {
                // The first status with a symbol is the one the Tasks plugin uses.
                obsidian.statuses.entry(c).or_insert(status.r#type);
                if status.r#type == StatusType::Other {
                    reported.push(Reported::vault(format!(
                        "the Tasks plugin's status {:?} ([{c}]) has a type lode doesn't know, so \
                         its tasks keep [{c}], which lode reads as todo and won't tick",
                        status.name
                    )));
                }
            }
        }
        // `core-plugins.json` maps each core plugin to whether it is on, or, written by an older
        // Obsidian, lists those that are.
        let daily_on = match &core {
            Some(serde_json::Value::Object(on)) => on.get("daily-notes") != Some(&false.into()),
            Some(serde_json::Value::Array(on)) => on.contains(&"daily-notes".into()),
            _ => true,
        };
        if daily_on {
            obsidian.daily = daily;
        }
        obsidian.templates = templates
            .map(|t| t.folder.trim().trim_matches('/').to_string())
            .filter(|folder| !folder.is_empty());
        not_copied(&dir, reported);
        obsidian
    }
}

/// Reports the settings in `.obsidian/` (the folder `dir`) that aren't copied, as a mine has
/// nothing they set: each file and folder there, and each plugin's folder in `plugins/`, that
/// isn't and doesn't hold one of `READ`. A folder that can't be listed is reported, and the
/// import goes on: nothing in it is copied either way.
fn not_copied(dir: &Path, reported: &mut Vec<Reported>) {
    let reads = |path: &str| {
        (READ.iter()).any(|read| *read == path || read.starts_with(&format!("{path}/")))
    };
    let mut others: Vec<String> = Vec::new();
    for folder in ["", PLUGINS] {
        let at = dir.join(folder);
        let entries = fs::read_dir(&at).and_then(|entries| {
            entries
                .map(|entry| entry.map(|e| e.file_name().to_string_lossy().to_string()))
                .collect::<std::io::Result<Vec<String>>>()
        });
        let names = match entries {
            Ok(names) => names,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => continue,
            Err(e) => {
                let at = match folder {
                    "" => OBSIDIAN.to_string(),
                    folder => format!("{OBSIDIAN}/{folder}"),
                };
                reported.push(Reported::entry(
                    &at,
                    true,
                    format!("can't be listed ({e}); none of its settings are copied"),
                ));
                continue;
            }
        };
        for name in names {
            let path = match folder {
                "" => name,
                folder => format!("{folder}/{name}"),
            };
            if path != PLUGINS && !reads(&path) {
                others.push(path);
            }
        }
    }
    if !others.is_empty() {
        others.sort();
        reported.push(Reported::entry(
            OBSIDIAN,
            true,
            format!(
                "these settings aren't copied, as a mine has nothing they set: {}",
                others.join(", ")
            ),
        ));
    }
}

/// One of the vault's settings files.
#[derive(Default)]
enum Setting<T> {
    /// There is none.
    #[default]
    Absent,
    Read(T),
    /// There is one, but lode can't read it as those settings: reported, and none are
    /// translated from it.
    Unreadable,
}

impl StatusType {
    /// The mine's status a task of this type gets; `None` for a type that has none.
    fn status(self) -> Option<Status> {
        match self {
            StatusType::Todo => Some(Status::Todo),
            StatusType::InProgress => Some(Status::Doing),
            StatusType::Done => Some(Status::Done),
            StatusType::Cancelled => Some(Status::Cancelled),
            StatusType::NonTask | StatusType::Other => None,
        }
    }
}

impl<T> Setting<T> {
    /// The settings, when lode read them.
    fn found(self) -> Option<T> {
        match self {
            Setting::Read(settings) => Some(settings),
            Setting::Absent | Setting::Unreadable => None,
        }
    }
}

/// The settings file `{dir}/{name}`, `dir` being `.obsidian/`. One lode can't read as those
/// settings is reported.
fn setting<T: serde::de::DeserializeOwned>(
    dir: &Path,
    name: &str,
    reported: &mut Vec<Reported>,
) -> Setting<T> {
    let bytes = match fs::read(dir.join(name)) {
        Ok(bytes) => bytes,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Setting::Absent,
        Err(e) => {
            reported.push(Reported::vault(format!(
                "can't read {OBSIDIAN}/{name}: {e}; its settings aren't translated"
            )));
            return Setting::Unreadable;
        }
    };
    match serde_json::from_slice(&bytes) {
        Ok(settings) => Setting::Read(settings),
        Err(e) => {
            reported.push(Reported::vault(format!(
                "{OBSIDIAN}/{name} isn't settings lode can read ({e}), so none are translated \
                 from it"
            )));
            Setting::Unreadable
        }
    }
}

/// Every file of the vault, in the order Obsidian prefers them, indexed by lowercased path so
/// each link is a lookup, not a scan of every file (5000 notes with 10 links each: 192 s with a
/// scan, 3.2 to 4.2 s with the index).
struct InVault {
    files: Vec<RelPath>,
    /// Each file's path, and a note's without `.md`, to the first file it names.
    exact: HashMap<String, usize>,
    /// Each part of those paths after a `/`, to the first file whose path ends with it.
    ends: HashMap<String, usize>,
}

impl InVault {
    /// Obsidian's link rule over `files`, which `InVault::resolve` follows.
    fn new<'a>(files: impl IntoIterator<Item = &'a RelPath>) -> InVault {
        let mut files: Vec<RelPath> = files.into_iter().cloned().collect();
        // Shallowest first, then by path: the file Obsidian picks among those a link could mean.
        files.sort_by_key(|f| (f.as_str().matches('/').count(), f.as_str().to_lowercase()));
        let (mut exact, mut ends) = (HashMap::new(), HashMap::new());
        for (at, file) in files.iter().enumerate() {
            let name = file.as_str().to_lowercase();
            let bare = name.strip_suffix(".md").map(str::to_string);
            for name in [Some(name), bare].into_iter().flatten() {
                for (slash, _) in name.match_indices('/') {
                    ends.entry(name[slash + 1..].to_string()).or_insert(at);
                }
                exact.entry(name).or_insert(at);
            }
        }
        InVault { files, exact, ends }
    }

    /// The file Obsidian opens for a link to `target` from the note at `from`: a path from the
    /// note's folder, then from the root (a `/` before it makes it only from the root, a `./` or
    /// `../` only from the folder); else, unless `./` or `../`, the shallowest file whose path
    /// ends with it, then the first by path. Case doesn't matter, and a note may be named
    /// without `.md`.
    fn resolve(&self, from: &RelPath, target: &str) -> Option<&RelPath> {
        let target = target.trim();
        let relative = target.starts_with("./") || target.starts_with("../");
        let rooted = target.strip_prefix('/');
        let from_folder = match rooted {
            Some(_) => None,
            None => resolve::normalize(from.parent().unwrap_or(""), target),
        };
        let from_root = (!relative).then(|| rooted.unwrap_or(target).trim_start_matches('/'));
        let exact = [from_folder.as_deref(), from_root]
            .into_iter()
            .flatten()
            .find_map(|path| self.exact.get(&path.to_lowercase()));
        let at = exact.or_else(|| self.ends.get(&from_root?.to_lowercase()))?;
        self.files.get(*at)
    }
}

/// The vault's files and folders the import copies, and what it leaves out. Not the workspace's
/// `Walked`: the import keeps every folder's metadata to copy it, reports each entry it leaves
/// out, and refuses on a read error, where a scan passes over what it can't read; both skip by
/// `skipped`.
struct Walked {
    /// The vault's own folder's metadata.
    root: fs::Metadata,
    /// Every folder, each after the one it is in, with its metadata.
    folders: Vec<(RelPath, fs::Metadata)>,
    /// Notes and attachments.
    files: Vec<RelPath>,
    /// The templates folder's files, which aren't copied but which a link may lead to.
    templates: Vec<RelPath>,
}

/// The vault's files as a mine reads them. What a mine wouldn't read (names starting with `.`,
/// `node_modules` folders, symlinks) and the templates folder aren't copied, and each folder and
/// symlink of them is reported. Refused when a folder or a file can't be read, before anything
/// is written. `.obsidian/` and `.lode/` are skipped here: `Obsidian::read` reads the one and
/// `history` the other.
fn walk(vault: &Path, obsidian: &Obsidian, reported: &mut Vec<Reported>) -> Result<Walked, String> {
    let mut walked = Walked {
        root: fs::metadata(vault).map_err(|e| unreadable(vault, &e))?,
        folders: Vec::new(),
        files: Vec::new(),
        templates: Vec::new(),
    };
    let mut entries = WalkDir::new(vault)
        .follow_links(false)
        .follow_root_links(false)
        .sort_by_file_name()
        .into_iter();
    let mut left_out =
        |path: &str, folder: bool, why: &str| reported.push(Reported::left_out(path, folder, why));
    let mut templates = 0;
    while let Some(entry) = entries.next() {
        let entry = entry.map_err(|e| {
            let at = e.path().unwrap_or(vault).to_path_buf();
            unreadable(&at, &e)
        })?;
        if entry.depth() == 0 {
            continue;
        }
        let dir = entry.file_type().is_dir();
        let name = entry.file_name().to_string_lossy().to_string();
        let rel = entry.path().strip_prefix(vault).unwrap_or(entry.path());
        let path = (rel.components())
            .map(|c| c.as_os_str().to_string_lossy())
            .collect::<Vec<_>>()
            .join("/");
        let top = entry.depth() == 1;
        if skipped(&name) {
            match name.as_str() {
                OBSIDIAN if top => {}
                LODE if top => {}
                LODE_TOML if top => {}
                LODE_TOML => left_out(&path, dir, "a mine's settings are its root's .lode.toml"),
                LODE => left_out(&path, dir, "lode's data from a workspace inside the vault"),
                OBSIDIAN => left_out(&path, dir, "the settings of a vault inside the vault"),
                NODE_MODULES if dir => left_out(&path, dir, "a mine skips node_modules folders"),
                _ if dir => left_out(&path, dir, "a mine skips names starting with ."),
                _ if entry.path_is_symlink() => left_out(&path, false, SYMLINK),
                _ => {}
            }
            if dir {
                entries.skip_current_dir();
            }
            continue;
        }
        if entry.path_is_symlink() {
            left_out(&path, false, SYMLINK);
            continue;
        }
        let Some(path) = RelPath::from_fs(vault, entry.path()) else {
            left_out(&path, dir, BAD_NAME);
            if dir {
                entries.skip_current_dir();
            }
            continue;
        };
        if dir {
            if obsidian.templates.as_deref() == Some(path.as_str()) {
                for file in WalkDir::new(entry.path()).follow_links(false) {
                    let file = file.map_err(|e| unreadable(entry.path(), &e))?;
                    if file.file_type().is_file() {
                        walked
                            .templates
                            .extend(RelPath::from_fs(vault, file.path()));
                        templates += 1;
                    }
                }
                entries.skip_current_dir();
            } else {
                let source = entry.metadata().map_err(|e| unreadable(entry.path(), &e))?;
                walked.folders.push((path, source));
            }
            continue;
        }
        if !entry.file_type().is_file() {
            continue;
        }
        walked.files.push(path);
    }
    if let Some(folder) = &obsidian.templates
        && templates > 0
    {
        reported.push(Reported::entry(
            folder,
            true,
            format!(
                "the templates folder isn't copied ({templates} files): a template's empty task \
                 would show as an open task"
            ),
        ));
    }
    Ok(walked)
}

/// Why a symlink isn't copied, in the vault and in its history log.
const SYMLINK: &str = "it is a symlink, which a mine skips";
/// Why an entry whose name a mine can't hold isn't copied, in the vault and in its history log.
const BAD_NAME: &str = "its name isn't a path a mine can hold";

/// Why the import is refused when `at` can't be read: before anything is written.
fn unreadable(at: &Path, e: &dyn std::fmt::Display) -> String {
    format!("can't read {}: {e}; nothing was written", at.display())
}

/// The vault's history log, which the import copies as it is. A `.lode` or a log that isn't a
/// folder, and an entry that isn't a file or whose name a mine can't hold, is reported, not
/// copied. Refused when the log or a file in it can't be read.
fn history(vault: &Path, reported: &mut Vec<Reported>) -> Result<History, String> {
    let mut history = History::default();
    let mut folders = Vec::new();
    for (folder, holds) in [
        (LODE, "lode's data is a folder"),
        (HISTORY, "the history log is a folder"),
    ] {
        let at = vault.join(folder);
        match fs::symlink_metadata(&at) {
            Ok(meta) if meta.is_dir() => folders.push((folder, meta)),
            Ok(meta) => {
                reported.push(Reported::left_out(
                    folder,
                    meta.is_dir(),
                    &not_as(&meta, holds),
                ));
                return Ok(history);
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(history),
            Err(e) => return Err(unreadable(&at, &e)),
        }
    }
    history.folders = folders;
    let log = vault.join(HISTORY);
    for entry in fs::read_dir(&log).map_err(|e| unreadable(&log, &e))? {
        let entry = entry.map_err(|e| unreadable(&log, &e))?;
        let meta = fs::symlink_metadata(entry.path()).map_err(|e| unreadable(&entry.path(), &e))?;
        let path = format!("{HISTORY}/{}", entry.file_name().to_string_lossy());
        match entry.file_name().to_str() {
            Some(name) if meta.is_file() => {
                fs::File::open(entry.path()).map_err(|e| unreadable(&entry.path(), &e))?;
                history.files.push(name.to_string());
            }
            Some(_) => {
                let why = not_as(&meta, "the history log is files");
                reported.push(Reported::left_out(&path, meta.is_dir(), &why));
            }
            None => reported.push(Reported::left_out(&path, meta.is_dir(), BAD_NAME)),
        }
    }
    history.files.sort();
    Ok(history)
}

/// Why an entry of lode's data that isn't what `holds` says isn't copied: a symlink is skipped as
/// the walk skips one.
fn not_as(meta: &fs::Metadata, holds: &str) -> String {
    if meta.is_symlink() {
        SYMLINK.to_string()
    } else {
        format!("{holds}, and this isn't one")
    }
}

/// The mine's `.lode.toml`: `format = 1`, and the `inbox` and `date` that `old`, a `.lode.toml`
/// from before the mine, sets, else the ones the daily notes settings name. A setting lode
/// couldn't follow is reported, and the inbox is `Inbox.md`, written so the person sees where
/// tasks go.
fn settings_for(
    old: Option<toml::Table>,
    obsidian: &Obsidian,
    reported: &mut Vec<Reported>,
) -> Result<String, String> {
    let inbox_md = || settings::new_mine(Some(settings::INBOX.into()), None);
    if let Some(mut old) = old {
        let (inbox, date) = (old.remove("inbox"), old.remove("date"));
        for key in old.keys() {
            reported.push(Reported::entry(
                LODE_TOML,
                false,
                format!("{key} isn't carried over: a mine has no such setting"),
            ));
        }
        if inbox.is_some() || date.is_some() {
            return settings::new_mine(inbox.clone(), date.clone()).or_else(|why| {
                let set = [("inbox", inbox), ("date", date)].into_iter();
                let set: Vec<String> = set
                    .filter_map(|(key, value)| Some(format!("{key} = {}", value?)))
                    .collect();
                reported.push(Reported::entry(
                    LODE_TOML,
                    false,
                    format!(
                        "{} isn't carried over, as lode can't follow it ({why}); the inbox is \
                         Inbox.md",
                        set.join(" and ")
                    ),
                ));
                inbox_md()
            });
        }
    }
    let unfollowable = |why: &str, reported: &mut Vec<Reported>| {
        reported.push(Reported::entry(
            &format!("{OBSIDIAN}/{DAILY_NOTES}"),
            false,
            format!("the daily notes aren't the inbox, as lode can't follow them ({why}); the inbox is Inbox.md"),
        ));
        inbox_md()
    };
    match &obsidian.daily {
        Setting::Absent => settings::new_mine(None, None),
        Setting::Unreadable => unfollowable("their settings can't be read", reported),
        Setting::Read(daily) => {
            let inbox = match daily.folder.trim().trim_matches('/') {
                "" => "{date}.md".to_string(),
                folder => format!("{folder}/{{date}}.md"),
            };
            let date = match daily.format.trim() {
                "" | settings::DATE => None,
                format => Some(format.into()),
            };
            settings::new_mine(Some(inbox.into()), date).or_else(|why| unfollowable(&why, reported))
        }
    }
}

/// A checkbox symbol a mine has no status for and no Tasks plugin status maps: where it is first
/// seen, and how many tasks have it.
struct Unknown {
    path: String,
    /// Counted from 0.
    line: u32,
    tasks: usize,
}

/// Reports each checkbox symbol in `unknown` once for the vault, where it is first seen.
fn unknown_symbols(unknown: BTreeMap<char, Unknown>, reported: &mut Vec<Reported>) {
    for (symbol, first) in unknown {
        let (tasks, them) = match first.tasks {
            1 => ("its task".to_string(), "it"),
            n => (format!("its {n} tasks"), "them"),
        };
        reported.push(Reported::at(
            &first.path,
            first.line,
            format!(
                "[{symbol}] isn't a status a mine has: lode reads {tasks} as todo and won't tick \
                 {them}, here and in every note"
            ),
        ));
    }
}

/// One note's text translated into a mine's.
struct Translation<'a> {
    path: &'a RelPath,
    obsidian: &'a Obsidian,
    in_vault: &'a InVault,
    in_mine: &'a Resolver,
    templates: &'a [RelPath],
}

impl Translation<'_> {
    /// The note's text with each task's status and fields and each link translated. What can't
    /// be is reported, but a checkbox symbol a mine has no status for is counted in `unknown`,
    /// to be reported once for the vault (`unknown_symbols`).
    fn of(
        &self,
        text: &str,
        reported: &mut Vec<Reported>,
        unknown: &mut BTreeMap<char, Unknown>,
    ) -> String {
        let mut edits = self.tasks(text, reported, unknown);
        edits.extend(self.links(text, reported));
        let out = self.applied(text, edits, reported);
        self.untrusted(&out, reported);
        out
    }

    /// Each task's status and fields translated.
    fn tasks(
        &self,
        text: &str,
        reported: &mut Vec<Reported>,
        unknown: &mut BTreeMap<char, Unknown>,
    ) -> Vec<(Range<usize>, String)> {
        let (note, layouts) = parse::read(self.path, text);
        let mut edits = Vec::new();
        for (item, layout) in note.items.iter().zip(&layouts) {
            if item.kind != ItemKind::Task {
                continue;
            }
            let report = |what: String| Reported::at(self.path.as_str(), item.line, what);
            let symbol = item.status.unwrap_or(' ');
            // The box and the fields are among the task's words, so each has its place in the note.
            let edit = |at, new: String| Some((layout.in_note(&at)?, new));
            match self.obsidian.statuses.get(&symbol) {
                Some(StatusType::NonTask) => {
                    edits.extend(edit(0..layout.after_checkbox, String::new()));
                    reported.push(report(format!(
                        "[{symbol}] is the Tasks plugin's non-task status, so the line is a list \
                         item without its box"
                    )));
                    continue;
                }
                Some(kind) => {
                    if let Some(to) = kind.status().filter(|to| Status::of(symbol) != Some(*to)) {
                        let to = to.symbol().to_string();
                        edits.extend(edit(1..1 + symbol.len_utf8(), to));
                    }
                }
                None if Status::of(symbol).is_none() => {
                    let first = unknown.entry(symbol).or_insert_with(|| Unknown {
                        path: self.path.as_str().to_string(),
                        line: item.line,
                        tasks: 0,
                    });
                    first.tasks += 1;
                }
                None => {}
            }
            for (at, word, why) in task_fields(layout) {
                if let Some(word) = word
                    && let Some(at) = layout.in_note(&at)
                {
                    edits.push((at.clone(), spaced(text, &at, word)));
                }
                if let Some(why) = why {
                    reported.push(report(why));
                }
            }
        }
        edits
    }

    /// `text` with `edits` made, in the order they come in it.
    fn applied(
        &self,
        text: &str,
        mut edits: Vec<(Range<usize>, String)>,
        reported: &mut Vec<Reported>,
    ) -> String {
        edits.sort_by_key(|(at, _)| at.start);
        let mut out = String::with_capacity(text.len());
        let mut done = 0;
        for (at, new) in edits {
            // Field words are outside links and code, and links never nest, so only a field
            // inside another (`[note:: 📅 2026-12-01]`) overlaps: it is left as it is.
            if at.start < done {
                reported.push(Reported::at(
                    self.path.as_str(),
                    line_of(text, at.start),
                    format!(
                        "{} stays as it is: it is inside another field the import translates",
                        text[at].trim()
                    ),
                ));
                continue;
            }
            out.push_str(&text[done..at.start]);
            out.push_str(&new);
            done = at.end;
        }
        out.push_str(&text[done..]);
        out
    }

    /// Reports what the mine reads in the translated note `out` that lode won't trust: a task
    /// field it can't read, and `%%`.
    fn untrusted(&self, out: &str, reported: &mut Vec<Reported>) {
        for item in &parse::note(self.path, out).items {
            for problem in &item.problems {
                reported.push(Reported::at(
                    self.path.as_str(),
                    item.line,
                    format!(
                        "{}: {}; lode lists the task and won't change its status or fields until \
                         that's fixed",
                        problem.word, problem.why
                    ),
                ));
            }
        }
        if let Some(at) = out.find("%%") {
            reported.push(Reported::at(
                self.path.as_str(),
                line_of(out, at),
                "holds %%, which hides a comment in Obsidian and is text in a mine, so what's \
                 between shows",
            ));
        }
    }

    /// Each link Obsidian resolves to a file that the mine's rules don't lead it to, rewritten
    /// to that file's path.
    fn links(&self, text: &str, reported: &mut Vec<Reported>) -> Vec<(Range<usize>, String)> {
        let mut edits = Vec::new();
        let mut tables = 0;
        for (event, at) in parse::events(text) {
            let (link_type, dest, embed) = match &event {
                Event::Start(Tag::Table(_)) => {
                    tables += 1;
                    continue;
                }
                Event::End(TagEnd::Table) => {
                    tables -= 1;
                    continue;
                }
                Event::Start(Tag::Link {
                    link_type,
                    dest_url,
                    ..
                }) => (*link_type, dest_url, false),
                Event::Start(Tag::Image {
                    link_type,
                    dest_url,
                    ..
                }) => (*link_type, dest_url, true),
                _ => continue,
            };
            let Some((link, _)) = parse::as_link(link_type, dest, embed) else {
                continue;
            };
            if link.target.trim().is_empty() {
                continue;
            }
            let Some(file) = self.in_vault.resolve(self.path, &link.target) else {
                continue;
            };
            let mine = self.in_mine.resolve(self.path, &link);
            if mine == Some(Resolution::Resolved(file.clone())) {
                continue;
            }
            let line = line_of(text, at.start);
            if self.templates.contains(file) {
                reported.push(Reported::at(
                    self.path.as_str(),
                    line,
                    format!("the link to {} leads nowhere in the mine: the templates folder isn't copied", link.target),
                ));
                continue;
            }
            match rewritten(text, at.clone(), link_type, dest, &link, file, tables > 0) {
                Some(edit) => edits.push(edit),
                None => reported.push(Reported::at(
                    self.path.as_str(),
                    line,
                    format!(
                        "the link to {} couldn't be rewritten to {file}, so in the mine it leads \
                         {}",
                        link.target,
                        match mine {
                            Some(Resolution::Resolved(other)) => format!("to {other}"),
                            Some(Resolution::Ambiguous(_)) => "to no one note".to_string(),
                            None => "nowhere".to_string(),
                        }
                    ),
                )),
            }
        }
        edits
    }
}

/// The line, counted from 0, that byte `at` of `text` is on.
fn line_of(text: &str, at: usize) -> u32 {
    text[..at].matches('\n').count() as u32
}

/// The edit that makes the link written at `at` lead to `file` by its path. A wikilink without
/// shown text gets its old target as its shown text, so the note reads as it did. `None` when the
/// target isn't written where the importer looks for it.
fn rewritten(
    text: &str,
    at: Range<usize>,
    link_type: LinkType,
    dest: &str,
    link: &Link,
    file: &RelPath,
    in_table: bool,
) -> Option<(Range<usize>, String)> {
    let written = &text[at.clone()];
    match link.form {
        LinkForm::Wiki => {
            let start = at.start + written.find("[[")? + 2;
            let dest = dest.strip_suffix('\\').unwrap_or(dest);
            let target = dest.split('#').next().unwrap_or(dest);
            if !text[start..].starts_with(target) {
                return None;
            }
            let path = match file.extension() {
                Some("md") => file.as_str().strip_suffix(".md").unwrap_or(file.as_str()),
                _ => file.as_str(),
            };
            let shown = matches!(link_type, LinkType::WikiLink { has_pothole: true });
            let mut new = format!("{path}{}", &dest[target.len()..]);
            if !shown && !link.embed {
                new.push_str(if in_table { "\\|" } else { "|" });
                new.push_str(dest);
            }
            Some((start..start + dest.len(), new))
        }
        LinkForm::Markdown => {
            let open = written.rfind("](")? + 2;
            let open = open + usize::from(written[open..].starts_with('<'));
            let start = at.start + open;
            let target = dest.split('#').next().unwrap_or(dest);
            if !text[start..].starts_with(target) {
                return None;
            }
            Some((start..start + target.len(), encoded(file.as_str())))
        }
    }
}

/// A path as a Markdown link writes it.
fn encoded(path: &str) -> String {
    let mut out = String::with_capacity(path.len());
    for c in path.chars() {
        match c {
            ' ' => out.push_str("%20"),
            '%' => out.push_str("%25"),
            '(' => out.push_str("%28"),
            ')' => out.push_str("%29"),
            '<' => out.push_str("%3C"),
            '>' => out.push_str("%3E"),
            '#' => out.push_str("%23"),
            c => out.push(c),
        }
    }
    out
}

/// `word` to put at `at` in `text`, with a space before or after it where the text beside it
/// would join it into a longer word.
fn spaced(text: &str, at: &Range<usize>, word: String) -> String {
    if word.is_empty() {
        return word;
    }
    let before = text[..at.start].chars().next_back();
    let after = text[at.end..].chars().next();
    let joins = |c: Option<char>| c.is_some_and(|c| !c.is_whitespace());
    format!(
        "{}{word}{}",
        if joins(before) { " " } else { "" },
        if joins(after) { " " } else { "" }
    )
}

/// The Tasks plugin's emoji for each date field, the first the one it writes, in the order the
/// plugin tries them.
const DATES: [(&str, &[&str]); 6] = [
    (fields::DONE, &["✅"]),
    (fields::CANCELLED, &["❌"]),
    (fields::DUE, &["📅", "📆", "🗓"]),
    (fields::SCHEDULED, &["⏳", "⌛"]),
    (fields::START, &["🛫"]),
    (fields::CREATED, &["➕"]),
];

/// The Tasks plugin's priority emoji, highest first, as `fields::PRIORITIES` names them.
const PRIORITY_EMOJI: [&str; 5] = ["🔺", "⏫", "🔼", "🔽", "⏬"];

/// The Tasks plugin's emoji with no field in a mine: a task's id, the ids it waits for, and what
/// becomes of it when done.
const NO_FIELD: [(&str, &str); 3] = [
    ("🆔", "a task's id"),
    ("⛔", "the tasks a task waits for"),
    ("🏁", "what becomes of a task when it's done"),
];

/// What one of the Tasks plugin's emoji fields is.
enum Emoji {
    Date(&'static str),
    Priority(&'static str),
    Every,
    NoField(&'static str),
    /// A tag, which the Tasks plugin steps over.
    Tag,
}

/// The Tasks plugin's emoji fields, each with its pattern, which matches only at the end of the
/// text, tried in the order the plugin tries them.
static TRAILING: LazyLock<Vec<(Emoji, Regex)>> = LazyLock::new(|| {
    let any = |emoji: &[&str]| {
        let escaped: Vec<String> = emoji.iter().map(|e| regex::escape(e)).collect();
        escaped.join("|")
    };
    let mut patterns = Vec::new();
    for (emoji, name) in PRIORITY_EMOJI.iter().zip(fields::PRIORITIES) {
        patterns.push((
            Emoji::Priority(name),
            format!(r"{}\x{{FE0F}}?$", regex::escape(emoji)),
        ));
    }
    for (name, emoji) in DATES {
        patterns.push((
            Emoji::Date(name),
            format!(r"(?:{})\x{{FE0F}}?\s*(\S+)$", any(emoji)),
        ));
    }
    patterns.push((
        Emoji::Every,
        r"🔁\x{FE0F}?\s*([a-zA-Z0-9, !]+)$".to_string(),
    ));
    patterns.push((
        Emoji::NoField(NO_FIELD[2].1),
        r"🏁\x{FE0F}?\s*([A-Za-z]+)$".to_string(),
    ));
    patterns.push((
        Emoji::Tag,
        r#"(?:^|\s)#[^ !@#$%^&*(),.?":{}|<>]+$"#.to_string(),
    ));
    patterns.push((
        Emoji::NoField(NO_FIELD[0].1),
        r"🆔\x{FE0F}?\s*([A-Za-z0-9_-]+)$".to_string(),
    ));
    patterns.push((
        Emoji::NoField(NO_FIELD[1].1),
        r"⛔\x{FE0F}?\s*([A-Za-z0-9_-]+(?: *, *[A-Za-z0-9_-]+ *)*)$".to_string(),
    ));
    // Each pattern is a literal above; one that doesn't compile is a bug caught by any import.
    patterns
        .into_iter()
        .map(|(emoji, pattern)| {
            (
                emoji,
                Regex::new(&pattern).expect("an emoji field's pattern"),
            )
        })
        .collect()
});

/// Each Tasks emoji field and Dataview field on a task's first line, where it is in the layout's
/// words, the field word that takes its place (`None` to leave it as it is) and what to report.
fn task_fields(layout: &Layout) -> Vec<(Range<usize>, Option<String>, Option<String>)> {
    let (mask, written) = (&layout.mask, &layout.written);
    let span = layout.after_checkbox.min(layout.line_end)..layout.line_end;
    let mut found = Vec::new();
    let holds_link = |at: &Range<usize>| mask[at.clone()].contains(HIDDEN);
    let stays = |at: &Range<usize>| {
        format!(
            "{} stays text: its value holds a link or code, and a field's value is one word",
            written[at.clone()].trim()
        )
    };
    for (at, name, value) in dataview(written, mask, span.clone()) {
        found.push(match holds_link(&at) {
            true => (at.clone(), None, Some(stays(&at))),
            false => dataview_field(at, &name, &value),
        });
    }
    // The Tasks plugin reads its emoji from the end of the line, stepping over tags, until
    // nothing more matches. It gives up after 21 passes.
    let mut end = span.end;
    for _ in 0..21 {
        let head = mask[span.start..end].trim_end();
        let Some((emoji, c)) = TRAILING
            .iter()
            .find_map(|(emoji, pattern)| pattern.captures(head).map(|c| (emoji, c)))
        else {
            break;
        };
        let whole = c.get(0).map_or(0..0, |m| m.range());
        let at = span.start + whole.start..span.start + whole.end;
        end = at.start;
        let value = c.get(1).map_or("", |v| v.as_str().trim());
        let shown = written[at.clone()].trim();
        found.push(match emoji {
            Emoji::Tag => continue,
            _ if holds_link(&at) => (at.clone(), None, Some(stays(&at))),
            Emoji::Date(name) => (at, Some(format!("{name}:{value}")), None),
            Emoji::Priority(name) => (at, Some(format!("{}:{name}", fields::PRIORITY)), None),
            Emoji::Every => (at, Some(rule_word(value)), None),
            Emoji::NoField(what) => (
                at,
                None,
                Some(format!(
                    "{shown} stays text: a mine has no field for {what}"
                )),
            ),
        });
    }
    found
}

/// A Dataview field on a task translated: one whose name is a mine field's, or the Tasks
/// plugin's `completion` or `repeat`, becomes that field; others stay text and are reported.
fn dataview_field(
    at: Range<usize>,
    name: &str,
    value: &str,
) -> (Range<usize>, Option<String>, Option<String>) {
    let lower = name.to_lowercase();
    let mine = match lower.as_str() {
        "completion" => Some(fields::DONE),
        "repeat" => Some(fields::EVERY),
        other => fields::field(other).map(|(name, _)| name),
    };
    let Some(field) = mine else {
        return (
            at,
            None,
            Some(format!(
                "[{name}:: {value}] stays text: a mine has no field {name:?}"
            )),
        );
    };
    let word = match fields::field(field) {
        Some((_, Kind::Rule)) => rule_word(value),
        _ => format!(
            "{field}:{}",
            value.trim().replace(", ", ",").replace(' ', "-")
        ),
    };
    (at, Some(word), None)
}

/// A repeat rule as an `every` word: the rule as lode writes it when lode follows it; else
/// without its leading `every`, lowercased, `-` for spaces and nothing after a comma, for the
/// mine to list until it's fixed.
fn rule_word(rule: &str) -> String {
    match fields::write(fields::EVERY, rule) {
        Ok(value) => value.word,
        Err(_) => {
            let rule = rule.trim().to_lowercase().replace(", ", ",");
            let rule = rule.strip_prefix("every ").unwrap_or(&rule);
            let words: Vec<&str> = rule.split_whitespace().collect();
            format!("{}:{}", fields::EVERY, words.join("-"))
        }
    }
}

/// `[name:: value]` and `(name:: value)` in `range`, found in the mask so that brackets in code
/// don't count, and read from the words as written.
fn dataview(written: &str, mask: &str, range: Range<usize>) -> Vec<(Range<usize>, String, String)> {
    let bytes = mask.as_bytes();
    let mut fields = Vec::new();
    let mut i = range.start;
    while i < range.end {
        let (open, close) = match bytes[i] {
            b'[' => (b'[', b']'),
            b'(' => (b'(', b')'),
            _ => {
                i += 1;
                continue;
            }
        };
        let mut depth = 0usize;
        let end = (i..range.end).find(|&j| {
            if bytes[j] == open {
                depth += 1;
            } else if bytes[j] == close {
                depth -= 1;
            }
            depth == 0
        });
        let field = end.and_then(|end| {
            let inside = &mask[i + 1..end];
            let colons = inside.find("::")?;
            let name = written.get(i + 1..i + 1 + colons)?.trim();
            let value = written.get(i + 1 + colons + 2..end)?.trim();
            let named = !name.is_empty() && !name.contains(['[', ']', '(', ')', ':']);
            named.then(|| (i..end + 1, name.to_string(), value.to_string()))
        });
        match field {
            Some(field) => {
                i = field.0.end;
                fields.push(field);
            }
            None => i += 1,
        }
    }
    fields
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::history::tests::line;
    use crate::write::tests::{MINE, folder, put};
    use std::time::{Duration, SystemTime};

    /// Every file under `root` but lode's own data, by path from `root`, with its bytes.
    fn files(root: &Path) -> BTreeMap<String, Vec<u8>> {
        let walk = WalkDir::new(root).sort_by_file_name().into_iter();
        let walk = walk.filter_entry(|e| e.file_name() != ".lode");
        let files = walk.map(Result::unwrap).filter(|e| e.file_type().is_file());
        files
            .map(|e| {
                let path = e
                    .path()
                    .strip_prefix(root)
                    .unwrap()
                    .to_string_lossy()
                    .to_string();
                (path, fs::read(e.path()).unwrap())
            })
            .collect()
    }

    fn modified(path: &Path) -> SystemTime {
        fs::metadata(path).unwrap().modified().unwrap()
    }

    #[test]
    fn the_example_vault_imports_as_the_example_mine_and_is_left_as_it_was() {
        let repo = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let top = folder("import-example");
        let vault = top.join("vault");
        put(
            &vault,
            &Vec::from_iter(files(&repo.join("example-workspace"))),
        );
        let at = "2026-12-01T12:00:00+00:00";
        let made = line("live", "k", at, "created", "Projects/Samples.md", None);
        put(&vault, &[(".lode/history/arco-laptop.jsonl", made)]);
        let log = vault.join(".lode/history/arco-laptop.jsonl");
        let long_ago = SystemTime::UNIX_EPOCH + Duration::from_secs(1_790_000_000);
        for file in [&log, &vault.join("Projects/Field Kit.md")] {
            fs::File::options()
                .write(true)
                .open(file)
                .unwrap()
                .set_modified(long_ago)
                .unwrap();
        }
        let before = files(&vault);

        let imported = import(&vault, &top.join("Mine")).unwrap();
        let mine = top.join("Mine");
        assert_eq!(files(&vault), before, "the vault is left as it was");
        let made = files(&mine);
        let want = files(&repo.join("example-mine"));
        assert_eq!(
            made.keys().collect::<Vec<_>>(),
            want.keys().collect::<Vec<_>>()
        );
        for (path, bytes) in &want {
            assert_eq!(
                String::from_utf8_lossy(&made[path]),
                String::from_utf8_lossy(bytes),
                "{path}"
            );
        }
        assert_eq!(
            fs::read(mine.join(".lode/history/arco-laptop.jsonl")).unwrap(),
            fs::read(&log).unwrap()
        );
        for path in [".lode/history/arco-laptop.jsonl", "Projects/Field Kit.md"] {
            assert_eq!(
                modified(&mine.join(path)),
                long_ago,
                "{path} keeps its modified time"
            );
        }
        assert_eq!((imported.notes, imported.attachments), (41, 2));
        fs::write(
            vault.join(".lode.toml"),
            "inbox = \"Journal/{date}\"\ndate = \"DD.MM.YYYY\"\n",
        )
        .unwrap();
        let old = import(&vault, &top.join("new/deep/Old")).unwrap();
        assert_eq!(
            fs::read_to_string(top.join("new/deep/Old/.lode.toml")).unwrap(),
            "format = 1\ninbox = \"Journal/{date}\"\ndate = \"DD.MM.YYYY\"\n",
            "a .lode.toml from before the mine keeps its inbox and date"
        );
        assert_eq!(
            old.reported.len(),
            imported.reported.len(),
            "{:#?}",
            old.reported
        );
        let reported: Vec<(Option<&str>, Option<u32>)> = (imported.reported.iter())
            .map(|r| (r.path.as_deref(), r.line))
            .collect();
        let kit = Some("Projects/Field Kit.md");
        assert_eq!(
            reported,
            [
                (Some(".obsidian/"), None),
                (Some("Inbox/Field Season.md"), Some(20)),
                (kit, Some(15)),
                (kit, Some(16)),
                (kit, Some(16)),
                (kit, Some(17)),
                (kit, Some(17)),
                (Some("Templates/"), None),
            ],
            "{:#?}",
            imported.reported
        );
    }

    #[cfg(unix)]
    #[test]
    fn a_hand_made_vault_reads_in_the_mine_as_it_did_in_obsidian() {
        use std::os::unix::fs::PermissionsExt;
        let top = folder("import-hand-made");
        let vault = top.join("vault");
        let files = [
            (".obsidian/app.json", "{}"),
            (".obsidian/plugins/calendar/data.json", "{}"),
            (".obsidian/daily-notes.json", "{\"folder\": "),
            ("Y.md", ""),
            ("a/Y.md", ""),
            ("a/X.md", "[y](Y.md)\n"),
            ("a/b/Dup.md", ""),
            ("c/Dup.md", ""),
            ("Z.md", "[[Dup]]\n"),
            ("ro/N.md", ""),
            (".lode/history/m.jsonl", ""),
            (
                "Tasks.md",
                "- [ ] Pay [due:: [[2026-12-22]]]\n- [ ] Ship 📅 [[2026-12-22]]\n\
                 - [?] Ask\n- [>] Later\n- [?] Ask again\n",
            ),
            ("empty/", ""),
        ];
        put(&vault, &files);
        let mode = |path: &str, mode| {
            fs::set_permissions(vault.join(path), fs::Permissions::from_mode(mode)).unwrap()
        };
        for (path, set) in [
            ("", 0o700),
            ("a", 0o700),
            ("empty", 0o750),
            ("ro", 0o555),
            (".lode", 0o700),
            (".lode/history", 0o750),
        ] {
            mode(path, set);
        }
        mode("a/X.md", 0o600);
        mode(".obsidian/plugins", 0o000);
        let mine = top.join("Mine");
        let imported = import(&vault, &mine);
        mode(".obsidian/plugins", 0o755);
        let modes: Vec<u32> = ["", "a", "empty", "ro", "a/X.md", ".lode", ".lode/history"]
            .iter()
            .map(|path| fs::metadata(mine.join(path)).map_or(0, |m| m.permissions().mode() & 0o777))
            .collect();
        mode("ro", 0o755);
        if mine.join("ro").exists() {
            fs::set_permissions(mine.join("ro"), fs::Permissions::from_mode(0o755)).unwrap();
        }
        let imported = imported.unwrap();
        assert_eq!(
            modes,
            [0o700, 0o700, 0o750, 0o555, 0o600, 0o700, 0o750],
            "a folder or a note only its owner could read still is, lode's own folders too, and \
             empty folders are copied"
        );

        let note = |path: &str| fs::read_to_string(mine.join(path)).unwrap();
        assert_eq!(
            note("a/X.md"),
            "[y](a/Y.md)\n",
            "a Markdown link leads from its note's folder first"
        );
        assert_eq!(
            note("Z.md"),
            "[[c/Dup|Dup]]\n",
            "a name several notes share leads to the shallowest, as in Obsidian"
        );
        assert_eq!(
            note(".lode.toml"),
            "format = 1\ninbox = \"Inbox.md\"\n",
            "daily notes lode can't read leave the inbox where the person sees it"
        );
        assert_eq!(
            note("Tasks.md"),
            fs::read_to_string(vault.join("Tasks.md")).unwrap(),
            "a field whose value is a link stays text"
        );
        let reported: Vec<(Option<&str>, Option<u32>, &str)> = (imported.reported.iter())
            .map(|r| (r.path.as_deref(), r.line, r.what.as_str()))
            .collect();
        let said = [
            ("", None, "daily-notes.json isn't settings lode can read"),
            (
                "",
                None,
                "can't read .obsidian/plugins/obsidian-tasks-plugin/data.json",
            ),
            (".obsidian/", None, "app.json"),
            (".obsidian/daily-notes.json", None, "the inbox is Inbox.md"),
            (".obsidian/plugins/", None, "can't be listed"),
            ("Tasks.md", Some(1), "[due:: [[2026-12-22]]] stays text"),
            ("Tasks.md", Some(2), "📅 [[2026-12-22]] stays text"),
            (
                "Tasks.md",
                Some(3),
                "[?] isn't a status a mine has: lode reads its 2 tasks",
            ),
            (
                "Tasks.md",
                Some(4),
                "[>] isn't a status a mine has: lode reads its task",
            ),
        ];
        assert_eq!(reported.len(), said.len(), "{reported:#?}");
        for ((path, line, what), (want_path, want_line, word)) in reported.iter().zip(said) {
            let want_path = Some(want_path).filter(|path| !path.is_empty());
            assert_eq!((*path, *line), (want_path, want_line), "{what}");
            assert!(what.contains(word), "{path:?}: {what}");
        }
    }

    #[test]
    fn a_box_alone_on_its_line_goes_with_the_line_break_after_it() {
        let top = folder("import-box-alone");
        let vault = top.join("vault");
        let data = ".obsidian/plugins/obsidian-tasks-plugin/data.json";
        let info = r#"{"statusSettings":{"customStatuses":[{"symbol":"i","name":"Info","type":"NON_TASK"}]}}"#;
        let rows = [
            ("Quoted.md", "> - [i]\n>   words\n", "> - words\n"),
            ("Indented.md", "- [i]\n      words\n", "- words\n"),
            (
                "Beside.md",
                "> - [i] words\n>   more\n",
                "> - words\n>   more\n",
            ),
        ];
        put(&vault, &[(data, info)]);
        put(&vault, &rows.map(|(path, text, _)| (path, text)));
        import(&vault, &top.join("Mine")).unwrap();
        let made = rows.map(|(path, ..)| fs::read_to_string(top.join("Mine").join(path)).unwrap());
        assert_eq!(made, rows.map(|(_, _, want)| want));
    }

    #[test]
    fn no_mine_is_made_where_docs_mine_md_says_none_may_be_and_nothing_is_written() {
        let top = folder("import-refused");
        let made = [
            ("vault/.obsidian/app.json", "{}"),
            ("vault/Trip.md", "- [ ] Pack 📅 2026-12-12\n"),
            ("mine/.lode.toml", MINE),
            ("full/Note.md", ""),
            ("locked/.lode/history/m.jsonl", ""),
            ("other/.obsidian/app.json", "{}"),
            ("shut/Kept.md", ""),
        ];
        put(&top, &made);
        let before = files(&top);
        let rows = [
            ("vault", "full", "isn't empty"),
            (
                "vault",
                "vault/Mine",
                "never writes into the vault it reads",
            ),
            ("vault", "mine/Inner", "is in the mine at"),
            ("vault", "mine", "isn't empty"),
            (
                "vault",
                "other/Mine",
                "Obsidian vault: it holds .obsidian/. lode import makes no mine inside one",
            ),
            ("mine", "New", "is a mine already"),
            ("vault/.obsidian", "New", "import"),
            ("nowhere", "New", "There's no folder at"),
            ("locked", "New", ".lode/history: Permission denied"),
            (
                "vault",
                "shut/Mine",
                "Permission denied (os error 13); the import wrote nothing in it",
            ),
        ];
        #[cfg(unix)]
        let locked = |mode, shut| {
            use std::os::unix::fs::PermissionsExt;
            let lode = top.join("locked/.lode");
            fs::set_permissions(lode, fs::Permissions::from_mode(mode)).unwrap();
            fs::set_permissions(top.join("shut"), fs::Permissions::from_mode(shut)).unwrap();
        };
        #[cfg(unix)]
        locked(0o000, 0o555);
        let whys: Vec<_> = (rows.iter())
            .map(|(vault, mine, _)| import(&top.join(vault), &top.join(mine)))
            .collect();
        #[cfg(unix)]
        locked(0o755, 0o755);
        for ((vault, mine, said), why) in rows.iter().zip(whys) {
            if cfg!(not(unix)) && (*vault == "locked" || mine.starts_with("shut")) {
                continue;
            }
            let why = why.unwrap_err();
            assert!(why.contains(said), "{vault} into {mine}: {why}");
        }
        assert_eq!(files(&top), before, "nothing was written");
        assert!(!top.join("New").exists() && !top.join("vault/Mine").exists());
    }
}
