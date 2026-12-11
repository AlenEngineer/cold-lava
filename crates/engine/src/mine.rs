//! A mine: the folder lode keeps a person's notes in, found from any folder in it the way git
//! finds a repository, and made by `lode init` (docs/mine.md).

use crate::settings::Lode;
use crate::write;
use std::path::{Path, PathBuf};
use std::{fmt, fs, io};

/// The file that makes a folder a mine when it says `format = 1`.
pub const LODE_TOML: &str = ".lode.toml";

/// Why lode opens nothing at a folder: docs/mine.md's table, a variant for each row that opens
/// nothing, with the words every client shows. The row that opens a mine is `find`'s answer.
#[derive(Debug)]
pub enum Unopened {
    /// The nearest `.lode.toml` isn't valid TOML, has a `format` other than 1, or can't be read:
    /// `why` follows the file's name (or its line, when lode could read the file).
    Broken {
        file: PathBuf,
        line: Option<usize>,
        why: String,
    },
    /// The folder is in the mine at `root`, or is its root: `Workspace::open` takes only a mine's
    /// root, and `lode init` makes no mine where one is.
    InMine { folder: PathBuf, root: PathBuf },
    /// `.obsidian/` at the folder or above, and no `.lode.toml` that answers first: `folder` holds
    /// `.obsidian/`, and `unformatted` holds the nearest `.lode.toml` when it has no `format`.
    Vault {
        folder: PathBuf,
        unformatted: Option<PathBuf>,
    },
    /// The nearest `.lode.toml`, in `folder`, has no `format`, and no `.obsidian/` is at the folder
    /// or above: a workspace from before the mine, or a mine that lost its `format` line.
    Unformatted { folder: PathBuf },
    /// No `.lode.toml` and no `.obsidian/` at `folder` or above it.
    Nothing { folder: PathBuf },
    /// lode can't look: the folder is gone or a file, or a check on the way up failed.
    Unreadable { at: PathBuf, why: io::Error },
}

impl fmt::Display for Unopened {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let import = |f: &mut fmt::Formatter<'_>, folder: &Path, what: &str| {
            write!(
                f,
                "lode opens only a mine; once `lode import` is built, run it on {} to bring {what} \
                 into one.",
                folder.display()
            )
        };
        let put_back = |f: &mut fmt::Formatter<'_>, folder: &Path| {
            write!(
                f,
                " If {} was a mine, put back format = 1 in its .lode.toml.",
                folder.display()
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
                write!(
                    f,
                    "{} is an Obsidian vault: it holds .obsidian/. ",
                    folder.display()
                )?;
                import(f, folder, "the vault")?;
                unformatted.as_deref().map_or(Ok(()), |at| put_back(f, at))
            }
            Unopened::Unformatted { folder } => {
                write!(
                    f,
                    "{} is a lode workspace from before the mine: its .lode.toml has no format. ",
                    folder.display()
                )?;
                import(f, folder, "its notes")?;
                put_back(f, folder)
            }
            Unopened::Nothing { folder } => write!(
                f,
                "{} isn't in a mine: neither it nor a folder above it has a .lode.toml. Run \
                 `lode init` on it to make it a mine.",
                folder.display()
            ),
            Unopened::Unreadable { at, why } => write!(f, "can't read {}: {why}", at.display()),
        }
    }
}

impl std::error::Error for Unopened {}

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
/// Refused, with that row's words, for a folder where the table finds anything, so no mine is
/// made in a vault or in another mine.
pub fn init(folder: &Path) -> Result<PathBuf, String> {
    let folder = real(folder).map_err(|e| e.to_string())?;
    match lookup(&folder) {
        Ok((root, _)) => Err(Unopened::InMine { folder, root }.to_string()),
        Err(Unopened::Nothing { .. }) => {
            match write::create_own(&folder, LODE_TOML, b"format = 1\n") {
                Ok(()) => Ok(folder),
                Err(write::WriteError::Changed) => Err(format!(
                    "another program made {} first; nothing was written",
                    folder.join(LODE_TOML).display()
                )),
                Err(e) => Err(format!(
                    "can't write {}: {e}",
                    folder.join(LODE_TOML).display()
                )),
            }
        }
        Err(found) => Err(found.to_string()),
    }
}

/// Whether `dir` holds a `.lode.toml` of its own, which leaves it out of any mine around it. A
/// folder lode can't look into reads as one without, and nothing in it can be read either.
pub(crate) fn has_lode_toml(dir: &Path) -> bool {
    fs::symlink_metadata(dir.join(LODE_TOML)).is_ok()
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
        Ok(_) => Err(unreadable(io::Error::new(
            io::ErrorKind::NotADirectory,
            "it's a file, not a folder",
        ))),
        Err(why) => Err(unreadable(why)),
    }
}

/// docs/mine.md's table for `folder`: the first row that matches answers. Rows 1 and 2 go by the
/// nearest `.lode.toml` alone; rows 3 and 4 by it and the nearest `.obsidian/`.
fn lookup(folder: &Path) -> Result<(PathBuf, Lode), Unopened> {
    let (mut unformatted, mut vault) = (None, None);
    for dir in folder.ancestors() {
        if unformatted.is_none()
            && let Some((text, lode)) = read(dir)?
        {
            match &lode.format {
                None => unformatted = Some(dir.to_path_buf()),
                Some(format) if *format.get_ref() != toml::Value::Integer(1) => {
                    let span = format.span();
                    // As written, on one line and without control characters, since it is shown.
                    let written = text[span.clone()].lines().next().unwrap_or_default();
                    let written: String = written.chars().filter(|c| !c.is_control()).collect();
                    return Err(Unopened::Broken {
                        file: dir.join(LODE_TOML),
                        line: Some(line(text.as_bytes(), span.start)),
                        why: format!("says format = {written}, and lode reads only format = 1"),
                    });
                }
                Some(_) => return Ok((dir.to_path_buf(), lode)),
            }
        }
        if vault.is_none() && holds_obsidian(dir)? {
            vault = Some(dir.to_path_buf());
        }
        if unformatted.is_some() && vault.is_some() {
            break;
        }
    }
    Err(match (vault, unformatted) {
        (Some(folder), unformatted) => Unopened::Vault {
            folder,
            unformatted,
        },
        (None, Some(folder)) => Unopened::Unformatted { folder },
        (None, None) => Unopened::Nothing {
            folder: folder.to_path_buf(),
        },
    })
}

/// `dir`'s `.lode.toml`, as text and as read; `None` when there is none.
fn read(dir: &Path) -> Result<Option<(String, Lode)>, Unopened> {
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
    match toml::from_str::<Lode>(&text) {
        Ok(lode) => Ok(Some((text, lode))),
        Err(e) => Err(broken(
            e.span().map(|span| line(text.as_bytes(), span.start)),
            format!("isn't valid TOML: {}", e.message()),
        )),
    }
}

/// Whether `dir` holds `.obsidian/`, Obsidian's settings folder, which makes it a vault.
fn holds_obsidian(dir: &Path) -> Result<bool, Unopened> {
    let at = dir.join(".obsidian");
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
    fn a_folder_opens_the_mine_its_nearest_lode_toml_names_or_lode_says_what_to_do() {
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
            ("vault/.obsidian/", ""),
            ("vault/sub/", ""),
            ("vault/Old/.lode.toml", "inbox = \"Inbox.md\"\n"),
            ("vault/Old/sub/", ""),
            ("old/.lode.toml", "inbox = \"Inbox.md\"\n"),
            ("plain/sub/", ""),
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
            ("mine/Vault", "mine mine", ""),
            ("vault", "vault vault", "run it on"),
            ("vault/sub", "vault vault", "is an Obsidian vault"),
            (
                "vault/Old/sub",
                "vault vault, vault/Old",
                "Old was a mine, put back format = 1",
            ),
            ("old", "unformatted old", "put back format = 1"),
            ("plain/sub", "nothing plain/sub", "`lode init`"),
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
                    let old = unformatted.as_deref().map(|old| format!(", {}", at(old)));
                    format!("vault {}{}", at(folder), old.unwrap_or_default())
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
