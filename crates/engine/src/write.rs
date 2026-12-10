//! The only way to change a file in a workspace.
//!
//! A write is "replace if still X". The new text is staged beside the file, the file is compared
//! with what the caller read, and the two are swapped in one step. What came out is compared
//! again: a write another program made after the compare goes back in, and this one is refused.
//! A text that can't go back is kept beside the file, never deleted.
//!
//! A new file appears whole, and never over one that is there. The only file removed is one a
//! change made, while it still holds what the change wrote.

use crate::model::RelPath;
use std::fs::{self, File};
use std::io::{self, Read, Write};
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
    Io(std::io::Error),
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

/// Makes the file with `new` in it, and the folders it is in, when nothing is at its path:
/// `Changed` when something is. The file appears whole.
pub fn create(root: &Path, path: &RelPath, new: &[u8]) -> Result<(), WriteError> {
    create_own(root, path.as_str(), new)
}

/// `create` for lode's own files under `.lode/`, which no workspace path names.
pub(crate) fn create_own(root: &Path, path: &str, new: &[u8]) -> Result<(), WriteError> {
    let file = free(root, path)?;
    if let Some(folder) = file.parent() {
        fs::create_dir_all(folder).map_err(WriteError::Io)?;
    }
    let (staged, mut f) = staged_file(&file).map_err(WriteError::Io)?;
    let made = f
        .write_all(new)
        .and_then(|()| f.sync_all())
        .and_then(|()| rename_new(&staged, &file));
    let _ = fs::remove_file(&staged);
    let taken = |e: io::Error| match e.kind() {
        io::ErrorKind::AlreadyExists => WriteError::Changed,
        _ => WriteError::Io(e),
    };
    match made {
        // No rename that refuses to replace on this file system: the file is made in place,
        // where a reader may see it before it is whole.
        Err(e) if e.kind() == io::ErrorKind::Unsupported => {
            let mut f = File::create_new(&file).map_err(taken)?;
            f.write_all(new)
                .and_then(|()| f.sync_all())
                .map_err(WriteError::Io)
        }
        made => made.map_err(taken),
    }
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
        let _ = fs::remove_file(&staged);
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

/// The path when nothing is there and no folder it is in is a symlink.
fn free(root: &Path, path: &str) -> Result<PathBuf, WriteError> {
    let mut at = root.to_path_buf();
    for part in path.split('/') {
        at.push(part);
        match fs::symlink_metadata(&at) {
            Ok(meta) if meta.file_type().is_symlink() => return Err(WriteError::Link),
            Ok(_) => {}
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
        let _ = fs::remove_file(&staged);
    }
    swapped
}

fn unlinked(root: &Path, path: &str) -> Result<PathBuf, WriteError> {
    let mut at = root.to_path_buf();
    for part in path.split('/') {
        at.push(part);
        if fs::symlink_metadata(&at)
            .map_err(gone)?
            .file_type()
            .is_symlink()
        {
            return Err(WriteError::Link);
        }
    }
    Ok(at)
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
            let _ = fs::remove_file(&staged);
            Err(WriteError::Io(e))
        }
    }
}

/// `.Name.lode-PID-N.tmp`: hidden, so the scan and watchers pass it by, and in the file's own
/// folder, so the swap stays on one file system.
fn staged_file(file: &Path) -> io::Result<(PathBuf, File)> {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let name = file.file_name().unwrap_or_default().to_string_lossy();
    loop {
        let n = NEXT.fetch_add(1, Ordering::Relaxed);
        let at = file.with_file_name(format!(".{name}.lode-{}-{n}.tmp", std::process::id()));
        match File::create_new(&at) {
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

    /// An empty folder of the test's own under the workspace's `target/`: `/tmp` is memory here.
    pub(crate) fn folder(name: &str) -> PathBuf {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../target/tmp-tests")
            .join(name);
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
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
    fn a_symlink_is_never_written_through() {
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
    }
}
