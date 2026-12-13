//! The only way to change a file in a workspace.
//!
//! A write is "replace if still X". The new text is staged beside the file, the file is compared
//! with what the caller read, and the two are swapped in one step. What came out is compared
//! again: a write another program made after the compare goes back in, and this one is refused.
//! A text that can't go back is kept beside the file, never deleted.
//!
//! A new file appears whole, and never over one that is there. The only file removed is one a
//! change made, while it still holds what the change wrote. lode's own files under `.lode/` are
//! only ever made or appended to, and the `.lode.toml` that makes a folder a mine is only ever made.

use crate::mine;
use crate::model::RelPath;
use std::fs::{self, File};
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

#[derive(Debug)]
pub enum WriteError {
    /// The file doesn't hold `expected` any more. Another program's text is never replaced.
    Changed,
    /// Another program wrote the file while it was swapped, and its text couldn't go back to
    /// the path: it is kept in this file beside it.
    Kept(PathBuf),
    /// The path is a symlink, or leads through one.
    Link,
    /// The path is in this folder, which holds its own `.lode.toml` or `.obsidian/` and so is
    /// left out of the mine: the scan doesn't read it, and no write goes into it.
    LeftOut(PathBuf),
    Io(std::io::Error),
}

impl std::fmt::Display for WriteError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            WriteError::Changed => f.write_str("another program changed the file first"),
            WriteError::Kept(at) => write!(f, "another program's text is kept in {}", at.display()),
            WriteError::Link => f.write_str("the path is or goes through a symlink"),
            WriteError::LeftOut(folder) => write!(
                f,
                "{} has its own .lode.toml or .obsidian/, so it is left out of the mine",
                folder.display()
            ),
            WriteError::Io(e) => e.fmt(f),
        }
    }
}

/// Replaces the file's bytes with `new` when it still holds `expected`, atomically.
pub fn replace(root: &Path, path: &RelPath, expected: &[u8], new: &[u8]) -> Result<(), WriteError> {
    replace_with(root, path.as_str(), expected, new, || {})
}

/// `replace` for lode's own files under `.lode/`, which no workspace path names.
pub(crate) fn replace_own(
    root: &Path,
    path: &str,
    expected: &[u8],
    new: &[u8],
) -> Result<(), WriteError> {
    replace_with(root, path, expected, new, || {})
}

/// Takes away a staged file that is no longer needed, after the write succeeded or failed: what
/// that write returns is what the caller needs, and a staged file left behind is only a hidden
/// `.Name.lode-PID-N.tmp` beside the note, so failing to remove it isn't worth replacing that.
fn discard(staged: &Path) {
    if let Err(e) = fs::remove_file(staged)
        && e.kind() != std::io::ErrorKind::NotFound
    {
        eprintln!("lode: couldn't take away {}: {e}", staged.display());
    }
}

/// Makes the file with `new` in it, and the folders it is in, when nothing is at its path:
/// `Changed` when something is. The file appears whole.
pub fn create(root: &Path, path: &RelPath, new: &[u8]) -> Result<(), WriteError> {
    create_own(root, path.as_str(), new)
}

/// `create` for lode's own files, which no workspace path names: those under `.lode/`, and the
/// `.lode.toml` that `lode init` and `lode import` make.
pub(crate) fn create_own(root: &Path, path: &str, new: &[u8]) -> Result<(), WriteError> {
    make(root, path, &mut &new[..], None, true)
}

/// `create` for a note or an attachment `lode import` copies into a mine, read from `new`, with
/// `source` the file's metadata where it came from, taken once `new` is read, so it is the
/// metadata of the bytes the mine got. It keeps when the file last changed, so the history doesn't
/// see it change on the day of the import, and who may read and write it. It may not be on disk
/// until `sync_made`.
pub(crate) fn create_as_of(
    root: &Path,
    path: &RelPath,
    new: &mut dyn Read,
    source: &dyn Fn() -> io::Result<fs::Metadata>,
) -> Result<(), WriteError> {
    make(root, path.as_str(), new, Some(source), sync::EACH)
}

/// `create_as_of` for lode's own files, which no workspace path names: the history log.
pub(crate) fn create_own_as_of(
    root: &Path,
    path: &str,
    new: &mut dyn Read,
    source: &dyn Fn() -> io::Result<fs::Metadata>,
) -> Result<(), WriteError> {
    make(root, path, new, Some(source), sync::EACH)
}

pub(crate) use sync::made as sync_made;

/// On Linux, every file `create_as_of` makes under a folder goes on disk at once, as a sync per
/// file costs a journal commit each: 1000 notes took 5 to 10 s on btrfs.
#[cfg(any(target_os = "linux", target_os = "android"))]
mod sync {
    use super::{File, Path, WriteError};

    /// Whether each file is synced as it is made.
    pub(super) const EACH: bool = false;

    /// Puts every file `create_as_of` made under `root`, and the folders they are in, on disk:
    /// one `syncfs` of `root`'s file system.
    pub(crate) fn made(root: &Path) -> Result<(), WriteError> {
        let folder = File::open(root).map_err(WriteError::Io)?;
        rustix::fs::syncfs(&folder).map_err(|e| WriteError::Io(e.into()))
    }
}

/// Elsewhere each file `create_as_of` makes is synced as it is made, and the folders that hold
/// them aren't.
#[cfg(not(any(target_os = "linux", target_os = "android")))]
mod sync {
    use super::{Path, WriteError};

    /// Whether each file is synced as it is made.
    pub(super) const EACH: bool = true;

    /// Nothing: each file `create_as_of` made is on disk already, but not the folders it is in,
    /// so after the system crashes a folder may have lost a file.
    pub(crate) fn made(_: &Path) -> Result<(), WriteError> {
        Ok(())
    }
}

/// A folder `lode import` makes in a mine.
#[derive(Clone, Copy)]
pub(crate) enum Folder<'a> {
    /// The mine's own folder, which may be there already, empty, as `mine::makeable` allows.
    Root,
    /// One of the vault's folders.
    In(&'a RelPath),
    /// One of lode's own, which no workspace path names: `.lode/` and the history log's.
    Own(&'a str),
}

impl Folder<'_> {
    /// Its path from the mine's folder; `None` for that folder.
    pub(crate) fn path(&self) -> Option<&str> {
        match self {
            Folder::Root => None,
            Folder::In(path) => Some(path.as_str()),
            Folder::Own(path) => Some(path),
        }
    }
}

/// Makes `folder` in `root` for `lode import` to fill: with `source`'s permissions, the folder's
/// in the vault, and its owner's to read, write and pass, so the import can fill a folder the
/// vault keeps read-only. `keep_folder_as_of` sets `source`'s own once it is filled. Only the
/// mine's own folder may be there already.
pub(crate) fn create_folder_as_of(
    root: &Path,
    folder: Folder,
    source: &fs::Metadata,
) -> Result<(), WriteError> {
    let at = match folder.path() {
        Some(path) => {
            let at = free(root, path)?;
            fs::create_dir(&at).map_err(|e| match e.kind() {
                io::ErrorKind::AlreadyExists => WriteError::Changed,
                _ => WriteError::Io(e),
            })?;
            at
        }
        None => {
            match fs::create_dir(root) {
                Err(e) if e.kind() != io::ErrorKind::AlreadyExists => {
                    return Err(WriteError::Io(e));
                }
                _ => {}
            }
            root.to_path_buf()
        }
    };
    fs::set_permissions(&at, filling(source.permissions())).map_err(WriteError::Io)
}

/// Gives the folder `create_folder_as_of` made, once filled, `source`'s permissions.
pub(crate) fn keep_folder_as_of(
    root: &Path,
    folder: Folder,
    source: &fs::Metadata,
) -> Result<(), WriteError> {
    let at = match folder.path() {
        Some(path) => unlinked(root, path)?,
        None => root.to_path_buf(),
    };
    fs::set_permissions(&at, source.permissions()).map_err(WriteError::Io)
}

/// `permissions` with the owner's to read, write and pass added: no one else gets more.
#[cfg(unix)]
fn filling(permissions: fs::Permissions) -> fs::Permissions {
    use std::os::unix::fs::PermissionsExt;
    fs::Permissions::from_mode(permissions.mode() | 0o700)
}

#[cfg(not(unix))]
fn filling(mut permissions: fs::Permissions) -> fs::Permissions {
    permissions.set_readonly(false);
    permissions
}

fn make(
    root: &Path,
    path: &str,
    new: &mut dyn Read,
    source: Option<&dyn Fn() -> io::Result<fs::Metadata>>,
    synced: bool,
) -> Result<(), WriteError> {
    let file = free(root, path)?;
    if let Some(folder) = file.parent() {
        fs::create_dir_all(folder).map_err(WriteError::Io)?;
    }
    let (staged, mut f) = staged_file(&file).map_err(WriteError::Io)?;
    let finish = |f: &File, kept: Option<&fs::Metadata>| {
        if let Some(kept) = kept {
            f.set_permissions(kept.permissions())?;
            f.set_modified(kept.modified()?)?;
        }
        if synced { f.sync_all() } else { Ok(()) }
    };
    let made = io::copy(new, &mut f)
        .and_then(|_| source.map(|source| source()).transpose())
        .and_then(|kept| {
            let made = finish(&f, kept.as_ref()).and_then(|()| rename_new(&staged, &file));
            match made {
                // No rename that refuses to replace on this file system: the file is made in
                // place from what was staged, where a reader may see it before it is whole.
                Err(e) if e.kind() == io::ErrorKind::Unsupported => File::create_new(&file)
                    .and_then(|mut made| {
                        f.seek(SeekFrom::Start(0))?;
                        io::copy(&mut f, &mut made)?;
                        finish(&made, kept.as_ref())
                    }),
                made => made,
            }
        });
    discard(&staged);
    made.map_err(|e| match e.kind() {
        io::ErrorKind::AlreadyExists => WriteError::Changed,
        _ => WriteError::Io(e),
    })
}

/// Removes a file a change made, when it still holds `expected`: the only removal of a file in
/// a workspace. A write another program made in between goes back.
pub fn remove(root: &Path, path: &RelPath, expected: &[u8]) -> Result<(), WriteError> {
    let file = unlinked(root, path.as_str())?;
    if read_entry(&file).map_err(gone)? != expected {
        return Err(WriteError::Changed);
    }
    let (staged, _) = staged_file(&file).map_err(WriteError::Io)?;
    if let Err(e) = fs::rename(&file, &staged) {
        discard(&staged);
        return Err(gone(e));
    }
    if read_entry(&staged).is_ok_and(|out| out == expected) {
        return fs::remove_file(&staged).map_err(WriteError::Io);
    }
    match rename_new(&staged, &file) {
        Ok(()) => Err(WriteError::Changed),
        Err(_) => Err(WriteError::Kept(staged)),
    }
}

/// Adds lines to the end of one of lode's own files under `.lode/` (the history log), made
/// with its folders when missing. Each call is one write, so lines appended by two processes
/// don't interleave. A file that ends partway through a line (a write cut short by a crash or
/// a sync) gets a newline first, so the torn line doesn't swallow these.
pub(crate) fn append(root: &Path, path: &str, bytes: &[u8]) -> Result<(), WriteError> {
    let mut at = root.to_path_buf();
    let mut parts = path.split('/').peekable();
    while let Some(part) = parts.next() {
        at.push(part);
        match fs::symlink_metadata(&at) {
            Ok(meta) => passable(&at, &meta)?,
            Err(e) if e.kind() == io::ErrorKind::NotFound && parts.peek().is_some() => {
                match fs::create_dir(&at) {
                    Err(e) if e.kind() != io::ErrorKind::AlreadyExists => {
                        return Err(WriteError::Io(e));
                    }
                    _ => {}
                }
            }
            Err(e) if e.kind() == io::ErrorKind::NotFound => {}
            Err(e) => return Err(WriteError::Io(e)),
        }
    }
    let add = |mut file: File| {
        let torn = file.metadata()?.len() > 0 && {
            let mut last = [0];
            file.seek(SeekFrom::End(-1))?;
            file.read_exact(&mut last)?;
            last != *b"\n"
        };
        let lines = if torn {
            [b"\n", bytes].concat()
        } else {
            bytes.to_vec()
        };
        file.write_all(&lines)
    };
    appending(&at)
        .and_then(add)
        .map_err(|e| match e.raw_os_error() {
            #[cfg(unix)]
            Some(code) if code == rustix::io::Errno::LOOP.raw_os_error() => WriteError::Link,
            _ => WriteError::Io(e),
        })
}

#[cfg(unix)]
fn appending(path: &Path) -> io::Result<File> {
    use rustix::fs::{Mode, OFlags, open};
    let flags = OFlags::RDWR | OFlags::APPEND | OFlags::CREATE | OFlags::NOFOLLOW | OFlags::CLOEXEC;
    Ok(File::from(open(path, flags, Mode::from_raw_mode(0o644))?))
}

#[cfg(not(unix))]
fn appending(path: &Path) -> io::Result<File> {
    fs::OpenOptions::new()
        .read(true)
        .append(true)
        .create(true)
        .open(path)
}

/// The path when nothing is there, and every folder it is in can be passed.
fn free(root: &Path, path: &str) -> Result<PathBuf, WriteError> {
    let mut at = root.to_path_buf();
    for part in path.split('/') {
        at.push(part);
        match fs::symlink_metadata(&at) {
            Ok(meta) => passable(&at, &meta)?,
            Err(e) if e.kind() == io::ErrorKind::NotFound => {
                return Ok(path
                    .split('/')
                    .fold(root.to_path_buf(), |p, part| p.join(part)));
            }
            Err(e) => return Err(WriteError::Io(e)),
        }
    }
    Err(WriteError::Changed)
}

/// `replace`, with `compared` run between the compare and the swap, where a test lands
/// another program's write.
fn replace_with(
    root: &Path,
    path: &str,
    expected: &[u8],
    new: &[u8],
    compared: impl FnOnce(),
) -> Result<(), WriteError> {
    let file = unlinked(root, path)?;
    let staged = stage(&file, new)?;
    let swapped = swap(&file, &staged, expected, new, compared);
    if !matches!(swapped, Err(WriteError::Kept(_))) {
        discard(&staged);
    }
    swapped
}

fn unlinked(root: &Path, path: &str) -> Result<PathBuf, WriteError> {
    let mut at = root.to_path_buf();
    for part in path.split('/') {
        at.push(part);
        let meta = fs::symlink_metadata(&at).map_err(gone)?;
        passable(&at, &meta)?;
    }
    Ok(at)
}

/// Whether a write may go through `at`, a step of its path below the root: never through a
/// symlink, nor into a folder the mine leaves out.
fn passable(at: &Path, meta: &fs::Metadata) -> Result<(), WriteError> {
    if meta.file_type().is_symlink() {
        Err(WriteError::Link)
    } else if meta.is_dir() && mine::leaves_out(at) {
        Err(WriteError::LeftOut(at.to_path_buf()))
    } else {
        Ok(())
    }
}

fn stage(file: &Path, new: &[u8]) -> Result<PathBuf, WriteError> {
    let permissions = fs::symlink_metadata(file).map_err(gone)?.permissions();
    let (staged, mut f) = staged_file(file).map_err(WriteError::Io)?;
    let written = f
        .set_permissions(permissions)
        .and_then(|()| f.write_all(new))
        .and_then(|()| f.sync_all());
    match written {
        Ok(()) => Ok(staged),
        Err(e) => {
            discard(&staged);
            Err(WriteError::Io(e))
        }
    }
}

/// `.Name.lode-PID-N.tmp`: hidden, so the scan and watchers pass it by, and in the file's own
/// folder, so the swap stays on one file system. Opened to write and to read back.
fn staged_file(file: &Path) -> io::Result<(PathBuf, File)> {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let name = file.file_name().unwrap_or_default().to_string_lossy();
    loop {
        let n = NEXT.fetch_add(1, Ordering::Relaxed);
        let at = file.with_file_name(format!(".{name}.lode-{}-{n}.tmp", std::process::id()));
        let staged = fs::OpenOptions::new()
            .read(true)
            .write(true)
            .create_new(true)
            .open(&at);
        match staged {
            Ok(f) => return Ok((at, f)),
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {}
            Err(e) => return Err(e),
        }
    }
}

/// After the swap, `staged` holds what came out of the path: `expected` when this write is
/// done, `new` when another program's write went back in. Anything else is another program's
/// text, and it stays there (`Kept`).
fn swap(
    file: &Path,
    staged: &Path,
    expected: &[u8],
    new: &[u8],
    compared: impl FnOnce(),
) -> Result<(), WriteError> {
    if read_entry(file).map_err(gone)? != expected {
        return Err(WriteError::Changed);
    }
    compared();
    match exchange(staged, file) {
        Ok(()) => {}
        // No atomic swap on this file system (NFS, most FUSE mounts) or system: the new text is
        // renamed over the file, and a write that lands between the compare above and this
        // rename is lost.
        Err(e) if e.kind() == io::ErrorKind::Unsupported => {
            return fs::rename(staged, file).map_err(WriteError::Io);
        }
        Err(e) => return Err(gone(e)),
    }
    if read_entry(staged).is_ok_and(|out| out == expected) {
        return Ok(());
    }
    if exchange(staged, file).is_ok() && read_entry(staged).is_ok_and(|out| out == new) {
        return Err(WriteError::Changed);
    }
    Err(WriteError::Kept(staged.to_path_buf()))
}

/// A file that is gone was changed by whatever removed it.
fn gone(e: io::Error) -> WriteError {
    match e.kind() {
        io::ErrorKind::NotFound => WriteError::Changed,
        _ => WriteError::Io(e),
    }
}

/// Refused when `path` is a symlink: what a swap took out is read as the entry it is, so a link
/// swapped in by another program goes back rather than being read through and removed.
fn read_entry(path: &Path) -> io::Result<Vec<u8>> {
    let mut bytes = Vec::new();
    no_follow(path)?.read_to_end(&mut bytes)?;
    Ok(bytes)
}

#[cfg(unix)]
fn no_follow(path: &Path) -> io::Result<File> {
    use rustix::fs::{Mode, OFlags, open};
    let flags = OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::CLOEXEC;
    Ok(File::from(open(path, flags, Mode::empty())?))
}

#[cfg(not(unix))]
fn no_follow(path: &Path) -> io::Result<File> {
    File::open(path)
}

/// `renameat2(RENAME_EXCHANGE)` on Linux, `renameatx_np(RENAME_SWAP)` on macOS.
#[cfg(any(target_os = "linux", target_os = "android", target_vendor = "apple"))]
fn exchange(a: &Path, b: &Path) -> io::Result<()> {
    use rustix::fs::{CWD, RenameFlags, renameat_with};
    use rustix::io::Errno;
    let unsupported = [Errno::INVAL, Errno::NOSYS, Errno::NOTSUP, Errno::OPNOTSUPP];
    renameat_with(CWD, a, CWD, b, RenameFlags::EXCHANGE).map_err(|e| {
        if unsupported.contains(&e) {
            io::ErrorKind::Unsupported.into()
        } else {
            e.into()
        }
    })
}

#[cfg(not(any(target_os = "linux", target_os = "android", target_vendor = "apple")))]
fn exchange(_: &Path, _: &Path) -> io::Result<()> {
    Err(io::ErrorKind::Unsupported.into())
}

/// Renames `a` to `b` only when nothing is at `b`: `renameat2(RENAME_NOREPLACE)` on Linux,
/// `renameatx_np(RENAME_EXCL)` on macOS.
#[cfg(any(target_os = "linux", target_os = "android", target_vendor = "apple"))]
fn rename_new(a: &Path, b: &Path) -> io::Result<()> {
    use rustix::fs::{CWD, RenameFlags, renameat_with};
    use rustix::io::Errno;
    let unsupported = [Errno::INVAL, Errno::NOSYS, Errno::NOTSUP, Errno::OPNOTSUPP];
    renameat_with(CWD, a, CWD, b, RenameFlags::NOREPLACE).map_err(|e| {
        if unsupported.contains(&e) {
            io::ErrorKind::Unsupported.into()
        } else {
            e.into()
        }
    })
}

#[cfg(not(any(target_os = "linux", target_os = "android", target_vendor = "apple")))]
fn rename_new(_: &Path, _: &Path) -> io::Result<()> {
    Err(io::ErrorKind::Unsupported.into())
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::workspace::Workspace;

    /// An empty folder of the test's own under the workspace's `target/`: `/tmp` is memory here.
    pub(crate) fn folder(name: &str) -> PathBuf {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../target/tmp-tests")
            .join(name);
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    /// `folder` made a mine: its `.lode.toml` says `format = 1`.
    pub(crate) fn mine(name: &str) -> PathBuf {
        let dir = folder(name);
        fs::write(dir.join(".lode.toml"), "format = 1\n").unwrap();
        dir
    }

    /// The workspace in `mine(name)` that holds `files`, each a path and its text.
    pub(crate) fn workspace(name: &str, files: &[(&str, &str)]) -> Workspace {
        let dir = mine(name);
        for (path, text) in files {
            let at = dir.join(path);
            fs::create_dir_all(at.parent().unwrap()).unwrap();
            fs::write(at, text).unwrap();
        }
        Workspace::open(&dir).unwrap()
    }

    fn rel(s: &str) -> RelPath {
        RelPath::new(s).unwrap()
    }

    fn names(dir: &Path) -> Vec<String> {
        let mut names: Vec<String> = fs::read_dir(dir)
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        names.sort();
        names
    }

    #[test]
    fn a_file_that_holds_what_was_read_is_replaced_with_its_permissions() {
        let root = folder("write-replaced");
        fs::create_dir(root.join("sub")).unwrap();
        let file = root.join("sub/n.md");
        fs::write(&file, "old").unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&file, fs::Permissions::from_mode(0o640)).unwrap();
        }
        replace(&root, &rel("sub/n.md"), b"old", b"new").unwrap();
        assert_eq!(fs::read(&file).unwrap(), b"new");
        assert_eq!(names(&root.join("sub")), ["n.md"], "nothing staged is left");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(
                fs::metadata(&file).unwrap().permissions().mode() & 0o777,
                0o640
            );
        }
    }

    #[test]
    fn a_file_that_changed_is_never_replaced() {
        let root = folder("write-changed");
        let file = root.join("n.md");
        fs::write(&file, "theirs").unwrap();
        let before = replace(&root, &rel("n.md"), b"old", b"new");
        assert!(matches!(before, Err(WriteError::Changed)), "{before:?}");
        assert_eq!(fs::read(&file).unwrap(), b"theirs");

        fs::write(&file, "old").unwrap();
        let theirs = || fs::write(&file, "theirs").unwrap();
        let between = replace_with(&root, "n.md", b"old", b"new", theirs);
        assert!(matches!(between, Err(WriteError::Changed)), "{between:?}");
        assert_eq!(
            fs::read(&file).unwrap(),
            b"theirs",
            "a write after the compare goes back"
        );

        let gone = replace(&root, &rel("gone.md"), b"old", b"new");
        assert!(matches!(gone, Err(WriteError::Changed)), "{gone:?}");
        assert_eq!(names(&root), ["n.md"], "nothing staged or made is left");
    }

    #[cfg(unix)]
    #[test]
    fn a_symlink_or_a_folder_left_out_is_never_written_through() {
        let root = folder("write-link");
        fs::create_dir(root.join("real")).unwrap();
        fs::write(root.join("real/n.md"), "old").unwrap();
        std::os::unix::fs::symlink("real/n.md", root.join("n.md")).unwrap();
        std::os::unix::fs::symlink("real", root.join("linked")).unwrap();
        for path in ["n.md", "linked/n.md"] {
            let refused = replace(&root, &rel(path), b"old", b"new");
            assert!(
                matches!(refused, Err(WriteError::Link)),
                "{path}: {refused:?}"
            );
        }
        assert_eq!(fs::read(root.join("real/n.md")).unwrap(), b"old");
        assert_eq!(names(&root.join("real")), ["n.md"]);

        fs::create_dir(root.join("Theirs")).unwrap();
        fs::write(root.join("Theirs/.lode.toml"), "format = 1\n").unwrap();
        fs::write(root.join("Theirs/n.md"), "old").unwrap();
        let refused = [
            replace(&root, &rel("Theirs/n.md"), b"old", b"new"),
            create(&root, &rel("Theirs/Sub/new.md"), b"new"),
        ];
        for refused in refused {
            assert!(
                matches!(&refused, Err(WriteError::LeftOut(at)) if *at == root.join("Theirs")),
                "{refused:?}"
            );
        }
        assert_eq!(fs::read(root.join("Theirs/n.md")).unwrap(), b"old");
        assert_eq!(names(&root.join("Theirs")), [".lode.toml", "n.md"]);
    }

    #[cfg(unix)]
    #[test]
    fn appending_adds_lines_to_the_end_and_never_through_a_symlink() {
        let root = folder("write-append");
        let log = ".lode/history/m.jsonl";
        append(&root, log, b"one\n").unwrap();
        append(&root, log, b"two\n").unwrap();
        assert_eq!(fs::read(root.join(log)).unwrap(), b"one\ntwo\n");
        let mut torn = fs::OpenOptions::new()
            .append(true)
            .open(root.join(log))
            .unwrap();
        torn.write_all(b"{\"cut").unwrap();
        append(&root, log, b"three\n").unwrap();
        assert_eq!(
            fs::read(root.join(log)).unwrap(),
            b"one\ntwo\n{\"cut\nthree\n",
            "a torn last line doesn't take the next one with it"
        );

        fs::create_dir(root.join("elsewhere")).unwrap();
        std::os::unix::fs::symlink("elsewhere", root.join(".linked")).unwrap();
        std::os::unix::fs::symlink("m.jsonl", root.join(".lode/history/n.jsonl")).unwrap();
        for path in [".linked/m.jsonl", ".lode/history/n.jsonl"] {
            let refused = append(&root, path, b"three\n");
            assert!(
                matches!(refused, Err(WriteError::Link)),
                "{path}: {refused:?}"
            );
        }
        assert_eq!(
            fs::read(root.join(log)).unwrap(),
            b"one\ntwo\n{\"cut\nthree\n"
        );
        assert!(names(&root.join("elsewhere")).is_empty());
    }
}
