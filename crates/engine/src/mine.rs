//! A mine: the folder lode keeps a person's notes in, found from any folder in it the way git
//! finds a repository, and made by `lode init` (docs/mine.md).

use crate::settings::{self, Lode};
use crate::write;
use serde::Deserialize;
use std::path::{Path, PathBuf};
use std::{fmt, fs, io};

/// The file that makes a folder a mine when it says `format = 1`.
pub const LODE_TOML: &str = ".lode.toml";

/// The `format` a mine's `.lode.toml` says, the one lode reads and writes.
pub(crate) const FORMAT: i64 = 1;

/// Obsidian's settings folder, which makes the folder holding it a vault.
pub(crate) const OBSIDIAN: &str = ".obsidian";

/// Why lode opens nothing at a folder: docs/mine.md's table, a variant for each row that opens
/// nothing, with the words every client shows. The row that opens a mine is `find`'s answer.
/// The table goes by the nearest folder, at the folder or above it, that holds a `.lode.toml` or
/// `.obsidian/`.
#[derive(Debug)]
pub enum Unopened {
    /// The nearest folder's `.lode.toml` isn't valid TOML, has a `format` other than 1, or can't be
    /// read: `why` follows the file's name (or its line, when lode could read the file).
    Broken {
        file: PathBuf,
        line: Option<usize>,
        why: String,
    },
    /// The folder is in the mine at `root`, or is its root: `Workspace::open` takes only a mine's
    /// root, and `lode init` makes no mine where one is.
    InMine { folder: PathBuf, root: PathBuf },
    /// The nearest folder, `folder`, holds `.obsidian/` and no mine's `.lode.toml`; `unformatted`
    /// when it also holds a `.lode.toml` without `format`.
    Vault { folder: PathBuf, unformatted: bool },
    /// The nearest folder, `folder`, holds a `.lode.toml` without `format` and no `.obsidian/`: a
    /// workspace from before the mine, or a mine that lost its `format` line.
    Unformatted { folder: PathBuf },
    /// No folder at `folder` or above it holds a `.lode.toml` or `.obsidian/`.
    Nothing { folder: PathBuf },
    /// `lode import` was given `folder`, a folder in `vault`, which holds `.obsidian/` or a
    /// `.lode.toml` without `format`: the vault to import.
    InVault { folder: PathBuf, vault: PathBuf },
    /// `at` is a file, not a folder.
    File { at: PathBuf },
    /// lode can't look: nothing is at `at` (`NotFound`, or `NotADirectory` when a folder on the
    /// way is a file), or a check on the way up failed. The app, the CLI and the harness all show
    /// these words.
    Unreadable { at: PathBuf, why: io::Error },
}

impl fmt::Display for Unopened {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let import = |f: &mut fmt::Formatter<'_>, folder: &Path, what: &str| {
            write!(
                f,
                "lode opens only a mine; run lode import {} MINE to bring {what} into a new \
                 mine, the folder MINE.",
                shell(folder)
            )
        };
        match self {
            Unopened::Broken {
                file,
                line: Some(line),
                why,
            } => write!(
                f,
                "{}:{line} {why}. Fix that line to open the folder.",
                file.display()
            ),
            Unopened::Broken {
                file,
                line: None,
                why,
            } => write!(f, "{} {why}.", file.display()),
            Unopened::InMine { folder, root } if folder == root => {
                write!(f, "{} is a mine already.", folder.display())
            }
            Unopened::InMine { folder, root } => write!(
                f,
                "{} is in the mine at {}.",
                folder.display(),
                root.display()
            ),
            Unopened::Vault {
                folder,
                unformatted,
            } => {
                write!(f, "{} is {}. ", folder.display(), VAULT)?;
                import(f, folder, "the vault")?;
                f.write_str(&put_back(folder, *unformatted))
            }
            Unopened::Unformatted { folder } => {
                write!(f, "{} is {}. ", folder.display(), UNFORMATTED)?;
                import(f, folder, "its notes")?;
                f.write_str(&put_back(folder, true))
            }
            Unopened::Nothing { folder } => write!(
                f,
                "{} isn't in a mine: neither it nor a folder above it has a .lode.toml. \
                 Run lode init on it to make it a mine.",
                folder.display()
            ),
            Unopened::InVault { folder, vault } => write!(
                f,
                "{} is in {}, which holds .obsidian/ or a .lode.toml from before the mine: run \
                 lode import {} MINE instead.",
                folder.display(),
                vault.display(),
                shell(vault)
            ),
            Unopened::File { at } => write!(f, "{} is a file, not a folder.", at.display()),
            Unopened::Unreadable { at, why } => match why.kind() {
                io::ErrorKind::NotFound | io::ErrorKind::NotADirectory => {
                    write!(f, "There's no folder at {}.", at.display())
                }
                _ => write!(f, "Can't open {}: {why}.", at.display()),
            },
        }
    }
}

impl std::error::Error for Unopened {}

/// What the nearest folder is when it holds `.obsidian/` and no mine's `.lode.toml`.
/// `Unopened`'s words, which `makeable` says too.
const VAULT: &str = "an Obsidian vault: it holds .obsidian/";

/// What the nearest folder is when its `.lode.toml` has no format. `Unopened`'s words, which
/// `makeable` says too.
const UNFORMATTED: &str = "a lode workspace from before the mine: its .lode.toml has no format";

/// For a `folder` whose `.lode.toml` has no format, which may be a mine that lost that line, how
/// to make it one again; nothing for a folder with no `.lode.toml`.
fn put_back(folder: &Path, unformatted: bool) -> String {
    if unformatted {
        format!(
            " If {} was a mine, put back format = {FORMAT} in its .lode.toml.",
            folder.display()
        )
    } else {
        String::new()
    }
}

/// The root of the mine `folder` is in, or why lode opens nothing there. A folder in a mine opens
/// that mine.
pub fn find(folder: &Path) -> Result<PathBuf, Unopened> {
    lookup(&real(folder)?).map(|(root, _)| root)
}

/// `root` and what its `.lode.toml` says, when `root` is a mine's root: what `Workspace::open`
/// and backfill check before they read or write anything. A folder in a mine is refused with the
/// mine it is in.
pub(crate) fn root(root: &Path) -> Result<(PathBuf, Lode), Unopened> {
    let folder = real(root)?;
    match lookup(&folder)? {
        (root, lode) if root == folder => Ok((root, lode)),
        (root, _) => Err(Unopened::InMine { folder, root }),
    }
}

/// Makes `folder` a mine by writing its `.lode.toml`, which says `format = 1`: the mine's root.
/// Creates `folder` (and any missing parent folders) when it doesn't exist yet. Refused, with
/// that row's words, when `folder` or its nearest existing ancestor has anything in docs/mine.md's
/// table, so no mine is made in a vault or in another mine, and nothing is created on refusal. The
/// table looks only upward, so a vault or a mine inside an existing `folder` doesn't stop it, and
/// the new mine leaves that folder out.
pub fn init(folder: &Path) -> Result<PathBuf, String> {
    if folder.as_os_str().is_empty() {
        return Err("choose a folder for the mine".into());
    }
    // `check` is the folder that exists, where the table is read and the write starts; `tail` the
    // folders under it that `write::create_own` makes with `.lode.toml`, so nothing is made when
    // the table refuses, and folders are made only the way every other file of a mine is.
    let (check, tail) = match fs::symlink_metadata(folder) {
        Ok(_) => (real(folder).map_err(|e| e.to_string())?, Vec::new()),
        Err(e) if e.kind() == io::ErrorKind::NotFound => {
            let (ancestor, tail) = split_missing(folder)?;
            (real(&ancestor).map_err(|e| e.to_string())?, tail)
        }
        Err(e) => return Err(format!("can't read {}: {e}", folder.display())),
    };
    let target = tail.iter().fold(check.clone(), |p, c| p.join(c));
    match lookup(&check) {
        Ok((root, _)) => Err(Unopened::InMine {
            folder: target,
            root,
        }
        .to_string()),
        Err(Unopened::Nothing { .. }) => {
            let lode_toml = settings::new_mine(None, None)?;
            let path = tail
                .iter()
                .map(String::as_str)
                .chain([LODE_TOML])
                .collect::<Vec<_>>()
                .join("/");
            match write::create_own(&check, &path, lode_toml.as_bytes()) {
                Ok(()) => Ok(target),
                Err(write::WriteError::Changed) => Err(format!(
                    "another program made {} first; nothing was written",
                    target.join(LODE_TOML).display()
                )),
                Err(e) => Err(format!(
                    "can't write {}: {e}",
                    target.join(LODE_TOML).display()
                )),
            }
        }
        Err(found) => Err(found.to_string()),
    }
}

/// Splits a non-existent `folder` into its nearest existing ancestor and the missing folder names
/// beneath it. Refuses `..` in the missing tail so a typo never climbs unexpectedly, and a name
/// that isn't UTF-8, since a mine's paths are text.
fn split_missing(folder: &Path) -> Result<(PathBuf, Vec<String>), String> {
    let mut cur = folder;
    let mut tail = Vec::new();
    loop {
        if cur.as_os_str().is_empty() {
            tail.reverse();
            return Ok((PathBuf::from("."), tail));
        }
        match fs::symlink_metadata(cur) {
            Ok(_) => {
                tail.reverse();
                return Ok((cur.to_path_buf(), tail));
            }
            Err(e) if e.kind() == io::ErrorKind::NotFound => {
                let Some(name) = cur.file_name().and_then(|name| name.to_str()) else {
                    return Err(format!("can't create {}", folder.display()));
                };
                tail.push(name.to_owned());
                cur = cur.parent().unwrap_or_else(|| Path::new(""));
            }
            Err(e) => return Err(format!("can't read {}: {e}", cur.display())),
        }
    }
}

/// The folder `lode import` reads, when docs/mine.md's table finds, for `vault`, a vault or a
/// workspace from before the mine at `vault` itself, or nothing, with what its `.lode.toml` from
/// before the mine says, when it has one; else why not, in the table's words. A folder in a vault
/// is told to import the vault.
pub(crate) fn importable(vault: &Path) -> Result<(PathBuf, Option<toml::Table>), String> {
    let vault = real(vault).map_err(|e| e.to_string())?;
    match nearest(&vault).map_err(|e| e.to_string())? {
        Some(Nearest {
            dir,
            lode: Some(Format::One(_)),
            ..
        }) => Err(Unopened::InMine {
            folder: vault,
            root: dir,
        }
        .to_string()),
        Some(Nearest { dir, .. }) if dir != vault => Err(Unopened::InVault {
            folder: vault,
            vault: dir,
        }
        .to_string()),
        Some(Nearest {
            lode: Some(Format::Missing(old)),
            ..
        }) => Ok((vault, Some(old))),
        Some(_) | None => Ok((vault, None)),
    }
}

/// Where `lode import` may make a mine from `vault`: `mine`, an empty folder or none yet in a
/// folder that is, outside `vault`, for which the table finds nothing. Else why not: a `mine` in
/// another vault is told it is in one, not to import that vault. Makes nothing.
pub(crate) fn makeable(mine: &Path, vault: &Path) -> Result<PathBuf, String> {
    let made = match fs::symlink_metadata(mine) {
        Ok(_) => real(mine).map_err(|e| e.to_string())?,
        Err(e) if e.kind() == io::ErrorKind::NotFound => {
            let (Some(parent), Some(name)) = (mine.parent(), mine.file_name()) else {
                return Err(format!("can't make a mine at {}", mine.display()));
            };
            let parent = if parent.as_os_str().is_empty() {
                Path::new(".")
            } else {
                parent
            };
            real(parent).map_err(|e| e.to_string())?.join(name)
        }
        Err(e) => return Err(format!("can't read {}: {e}", mine.display())),
    };
    if made.starts_with(vault) {
        return Err(format!(
            "{} is in {}: lode import never writes into the vault it reads.",
            made.display(),
            vault.display()
        ));
    }
    let at = match fs::read_dir(&made).map(|mut entries| entries.next().is_some()) {
        Ok(true) => {
            return Err(format!(
                "{} isn't empty: lode import makes a mine only in an empty folder or a new one.",
                made.display()
            ));
        }
        Ok(false) => made.as_path(),
        Err(e) if e.kind() == io::ErrorKind::NotFound => made.parent().unwrap_or(&made),
        Err(e) => return Err(format!("can't read {}: {e}", made.display())),
    };
    let inside = |folder: &Path, what: &str, unformatted: bool| {
        format!(
            "{} is in {}, which is {}. lode import makes no mine inside one. Choose a MINE \
             outside it.{}",
            made.display(),
            folder.display(),
            what,
            put_back(folder, unformatted)
        )
    };
    match lookup(at) {
        Err(Unopened::Nothing { .. }) => Ok(made),
        Ok((root, _)) => Err(Unopened::InMine { folder: made, root }.to_string()),
        Err(Unopened::Vault {
            folder,
            unformatted,
        }) => Err(inside(&folder, VAULT, unformatted)),
        Err(Unopened::Unformatted { folder }) => Err(inside(&folder, UNFORMATTED, true)),
        Err(e) => Err(e.to_string()),
    }
}

/// `path` as one word a shell reads as it is written: in single quotes when it holds anything
/// but letters, digits and `/._-+,:@%=`, so a command lode prints pastes.
fn shell(path: &Path) -> String {
    let path = path.display().to_string();
    let plain = |c: char| c.is_ascii_alphanumeric() || "/._-+,:@%=".contains(c);
    if !path.is_empty() && path.chars().all(plain) {
        path
    } else {
        format!("'{}'", path.replace('\'', r"'\''"))
    }
}

/// Whether `dir` holds a `.lode.toml` or `.obsidian/`, which leaves it out of any mine around it,
/// as the table's walk up from a folder in it stops there. A folder lode can't look into reads
/// as one without either, and nothing in it can be read either.
pub(crate) fn leaves_out(dir: &Path) -> bool {
    fs::symlink_metadata(dir.join(LODE_TOML)).is_ok() || holds_obsidian(dir).unwrap_or(false)
}

/// Why `folders`, one or more, are left out of the mine around them, as a clause for showing:
/// `Vault has its own .lode.toml or .obsidian/, so it's left out`, or `A, B have their own …, so
/// they're left out`. `leaves_out`'s rule in words: every message about a folder left out says it
/// so.
pub(crate) fn left_out_why(folders: &[impl fmt::Display]) -> String {
    let (has, is) = match folders {
        [_] => ("has its", "it's"),
        _ => ("have their", "they're"),
    };
    let folders: Vec<String> = folders.iter().map(ToString::to_string).collect();
    format!(
        "{} {has} own {LODE_TOML} or {OBSIDIAN}/, so {is} left out",
        folders.join(", ")
    )
}

/// `folder` as the folders it is really in, symlinks resolved, as git takes a folder.
fn real(folder: &Path) -> Result<PathBuf, Unopened> {
    let unreadable = |why| Unopened::Unreadable {
        at: folder.to_path_buf(),
        why,
    };
    let real = folder.canonicalize().map_err(unreadable)?;
    match fs::metadata(&real) {
        Ok(meta) if meta.is_dir() => Ok(real),
        Ok(_) => Err(Unopened::File {
            at: folder.to_path_buf(),
        }),
        Err(why) => Err(unreadable(why)),
    }
}

/// docs/mine.md's table for `folder`: the nearest folder at `folder` or above it that holds a
/// `.lode.toml` or `.obsidian/` answers, by what it holds, the first row that matches answering.
/// A mine leaves out each subfolder that holds either (`leaves_out`), so a folder in one gets
/// that subfolder's answer, never the mine's around it.
fn lookup(folder: &Path) -> Result<(PathBuf, Lode), Unopened> {
    match nearest(folder)? {
        Some(Nearest {
            dir,
            lode: Some(Format::One(lode)),
            ..
        }) => Ok((dir, lode)),
        Some(Nearest {
            dir,
            lode,
            obsidian: true,
        }) => Err(Unopened::Vault {
            folder: dir,
            unformatted: lode.is_some(),
        }),
        Some(Nearest { dir, .. }) => Err(Unopened::Unformatted { folder: dir }),
        None => Err(Unopened::Nothing {
            folder: folder.to_path_buf(),
        }),
    }
}

/// The nearest folder at a folder or above it that holds a `.lode.toml` or `.obsidian/`.
struct Nearest {
    dir: PathBuf,
    /// What its `.lode.toml` says; `None` when it has none.
    lode: Option<Format>,
    /// Whether it holds `.obsidian/`.
    obsidian: bool,
}

/// The nearest folder at `folder` or above it that holds a `.lode.toml` or `.obsidian/`; `None`
/// when none does.
fn nearest(folder: &Path) -> Result<Option<Nearest>, Unopened> {
    for dir in folder.ancestors() {
        let lode = read(dir)?;
        // A mine's `.lode.toml` decides; an `.obsidian/` beside it changes nothing.
        let obsidian = !matches!(lode, Some(Format::One(_))) && holds_obsidian(dir)?;
        if lode.is_some() || obsidian {
            return Ok(Some(Nearest {
                dir: dir.to_path_buf(),
                lode,
                obsidian,
            }));
        }
    }
    Ok(None)
}

/// A `.lode.toml` lode can read, by its `format`: `1`, a mine's, or none, one from before the
/// mine, with what it says.
enum Format {
    One(Lode),
    Missing(toml::Table),
}

/// What `dir`'s `.lode.toml` says; `None` when there is none. One lode can't read, or whose
/// `format` isn't 1, is `Broken`.
fn read(dir: &Path) -> Result<Option<Format>, Unopened> {
    let file = dir.join(LODE_TOML);
    let broken = |line, why: String| Unopened::Broken {
        file: file.clone(),
        line,
        why,
    };
    let bytes = match fs::read(&file) {
        Ok(bytes) => bytes,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(broken(None, format!("can't be read: {e}"))),
    };
    let text = String::from_utf8(bytes).map_err(|e| {
        let at = e.utf8_error().valid_up_to();
        broken(Some(line(e.as_bytes(), at)), "isn't UTF-8 text".into())
    })?;
    let invalid = |e: toml::de::Error| {
        broken(
            e.span().map(|span| line(text.as_bytes(), span.start)),
            format!("isn't valid TOML: {}", e.message()),
        )
    };
    // Parsed once. A mine's file is read for `format` and the settings only, so a key lode
    // doesn't read can hold any value the parse takes; one from before the mine, read whole.
    let doc = toml::de::DeTable::parse(&text).map_err(invalid)?;
    let format = doc
        .get_ref()
        .iter()
        .find(|(key, _)| key.get_ref() == "format");
    let Some(format) = format.map(|(_, value)| value.clone()) else {
        let old = toml::Table::deserialize(toml::de::Deserializer::from(doc)).map_err(invalid)?;
        return Ok(Some(Format::Missing(old)));
    };
    let span = format.span();
    let value = toml::Value::deserialize(toml::de::ValueDeserializer::from(format));
    let lode = Lode::deserialize(toml::de::Deserializer::from(doc));
    // Of `format` and the settings, the first one in the file lode can't read is named.
    let (value, lode) = match (value, lode) {
        (Ok(value), Ok(lode)) => (value, lode),
        (Err(e), Ok(_)) | (Ok(_), Err(e)) => return Err(invalid(e)),
        (Err(a), Err(b)) => {
            let start = |e: &toml::de::Error| e.span().map(|span| span.start);
            return Err(invalid(if start(&b) < start(&a) { b } else { a }));
        }
    };
    if value == toml::Value::Integer(FORMAT) {
        return Ok(Some(Format::One(lode)));
    }
    // As written, on one line.
    let written = text[span.clone()].lines().next().unwrap_or_default();
    Err(broken(
        Some(line(text.as_bytes(), span.start)),
        format!("says format = {written}, and lode reads only format = {FORMAT}"),
    ))
}

/// Whether `dir` holds `.obsidian/`, Obsidian's settings folder, which makes it a vault.
fn holds_obsidian(dir: &Path) -> Result<bool, Unopened> {
    let at = dir.join(OBSIDIAN);
    match fs::metadata(&at) {
        Ok(meta) => Ok(meta.is_dir()),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(false),
        Err(why) => Err(Unopened::Unreadable { at, why }),
    }
}

/// The line, counted from 1, that byte `at` of `bytes` is on.
fn line(bytes: &[u8], at: usize) -> usize {
    1 + bytes[..at.min(bytes.len())]
        .iter()
        .filter(|&&b| b == b'\n')
        .count()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_nearest_folder_holding_lode_toml_or_obsidian_decides_what_a_folder_opens() {
        let top = crate::write::tests::folder("mine-lookup");
        let files = [
            ("broken/.lode.toml", "format = 1\ninbox = \"Inbox.md\n"),
            ("broken/sub/", ""),
            ("two/.lode.toml", "# made by a later lode\nformat = 2\n"),
            ("mine/.lode.toml", "format = 1\n"),
            ("mine/.obsidian/", ""),
            ("mine/Deep/er/", ""),
            ("mine/Inner/.lode.toml", "format = 1\n"),
            ("mine/Inner/sub/", ""),
            ("mine/Vault/.obsidian/", ""),
            ("mine/Old/.lode.toml", "inbox = \"Inbox.md\"\n"),
            ("vault/.obsidian/", ""),
            ("vault/.lode.toml", "inbox = \"Inbox.md\"\n"),
            ("vault/sub/", ""),
            ("old/.lode.toml", "inbox = \"Inbox.md\"\n"),
            ("plain/sub/", ""),
            ("My Vault/.obsidian/", ""),
        ];
        for (path, text) in files {
            match path.strip_suffix('/') {
                Some(folder) => fs::create_dir_all(top.join(folder)).unwrap(),
                None => {
                    fs::create_dir_all(top.join(path).parent().unwrap()).unwrap();
                    fs::write(top.join(path), text).unwrap();
                }
            }
        }
        let top = top.canonicalize().unwrap();
        let at = |path: &Path| path.strip_prefix(&top).unwrap().display().to_string();
        // Where lode looks from, what it finds, and a piece of what it says.
        let rows = [
            (
                "broken",
                "broken broken/.lode.toml:2",
                "lode.toml:2 isn't valid TOML",
            ),
            ("broken/sub", "broken broken/.lode.toml:2", "Fix that line"),
            (
                "two",
                "broken two/.lode.toml:2",
                "format = 2, and lode reads only format = 1",
            ),
            ("mine", "mine mine", ""),
            ("mine/Deep/er", "mine mine", ""),
            ("mine/Inner/sub", "mine mine/Inner", ""),
            ("mine/Vault", "vault mine/Vault", "is an Obsidian vault"),
            (
                "mine/Old",
                "unformatted mine/Old",
                "is a lode workspace from before the mine",
            ),
            ("vault", "vault vault unformatted", "put back format = 1"),
            (
                "vault/sub",
                "vault vault unformatted",
                "is an Obsidian vault",
            ),
            ("old", "unformatted old", "put back format = 1"),
            ("plain/sub", "nothing plain/sub", "Run lode init on it"),
            ("My Vault", "vault My Vault", "/My Vault' MINE"),
        ];
        for (from, found, said) in rows {
            let answer = find(&top.join(from));
            let got = match &answer {
                Ok(root) => format!("mine {}", at(root)),
                Err(Unopened::Broken { file, line, .. }) => {
                    format!("broken {}:{}", at(file), line.unwrap_or(0))
                }
                Err(Unopened::Vault {
                    folder,
                    unformatted,
                }) => {
                    let old = if *unformatted { " unformatted" } else { "" };
                    format!("vault {}{old}", at(folder))
                }
                Err(Unopened::Unformatted { folder }) => format!("unformatted {}", at(folder)),
                Err(Unopened::Nothing { folder }) => format!("nothing {}", at(folder)),
                Err(e) => format!("{e:?}"),
            };
            assert_eq!(got, found, "from {from}");
            let words = answer.err().map(|e| e.to_string()).unwrap_or_default();
            assert!(words.contains(said), "from {from}: {words}");
        }
    }
}
