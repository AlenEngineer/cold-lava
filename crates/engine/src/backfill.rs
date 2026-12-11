//! What the workspace's git history says happened to its notes: `Source::Git` moments in
//! `.lode/history/git.jsonl`, made again whole from the history on every run, so the same
//! history always gives the same file. Work not yet committed is left to the live log.

use crate::model::{
    Happened, ItemId, ItemKind, Moment, NoteKey, RelPath, Settings, Source, StatusKind, fnv,
};
use crate::workspace::skipped;
use crate::{parse, settings, write};
use serde::Serialize;
use std::collections::HashMap;
use std::fs;
use std::io::{self, BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};

/// Where the moments go, under the workspace root.
pub const FILE: &str = ".lode/history/git.jsonl";

/// What a run did, as `lode history --backfill` prints it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Backfilled {
    pub commits: usize,
    pub moments: usize,
    /// False when the file already held exactly this.
    pub written: bool,
}

/// Reads the git history of the repository `root` is in and writes what it says happened to
/// the notes under `root` to `FILE`.
pub fn run(root: &Path) -> io::Result<Backfilled> {
    let root = root.canonicalize()?;
    let prefix = prefix(&root)?;
    let commits = log(&root)?;
    let settings = settings::load(&root);
    let mut blobs = Blobs::open(&root)?;
    let mut keys: HashMap<RelPath, NoteKey> = HashMap::new();
    let mut moments = Vec::new();
    for commit in &commits {
        for change in &commit.changes {
            let note = |path: &[u8]| note_path(&prefix, path);
            let before = match change.status {
                b'A' => None,
                b'R' => change.from.as_deref().and_then(note),
                _ => note(&change.to),
            };
            let after = match change.status {
                b'D' => None,
                _ => note(&change.to),
            };
            let (key, happened) = match (before, after) {
                (None, None) => continue,
                (Some(path), None) => {
                    let key = keys
                        .remove(&path)
                        .unwrap_or_else(|| mint(&commit.sha, &path));
                    (key, vec![Happened::Removed { path }])
                }
                (before, Some(to)) => {
                    let known = before.and_then(|from| keys.remove(&from).map(|key| (from, key)));
                    let edited = change.old != change.new;
                    let (key, old, mut happened) = match known {
                        Some((from, key)) => {
                            let mut happened = Vec::new();
                            if from != to {
                                happened.push(Happened::Renamed {
                                    from,
                                    to: to.clone(),
                                });
                            }
                            if edited {
                                happened.push(Happened::Changed { path: to.clone() });
                            }
                            let old = if edited {
                                blobs.text(&change.old)?
                            } else {
                                String::new()
                            };
                            (key, Some(old), happened)
                        }
                        None => (
                            mint(&commit.sha, &to),
                            None,
                            vec![Happened::Created { path: to.clone() }],
                        ),
                    };
                    if edited || old.is_none() {
                        let new = blobs.text(&change.new)?;
                        let old = old.unwrap_or_default();
                        happened.extend(tasks(&to, &old, &new, &settings));
                    }
                    keys.insert(to, key.clone());
                    (key, happened)
                }
            };
            moments.extend(happened.into_iter().map(|what| Moment {
                at: commit.at.clone(),
                note: key.clone(),
                source: Source::Git,
                file: None,
                what,
            }));
        }
    }
    let mut text = String::new();
    for moment in &moments {
        text.push_str(&serde_json::to_string(moment).map_err(io::Error::other)?);
        text.push('\n');
    }
    let written = match fs::read(root.join(FILE)) {
        Ok(old) if old == text.as_bytes() => false,
        Ok(old) => store(write::replace_own(&root, FILE, &old, text.as_bytes()))?,
        Err(e) if e.kind() == io::ErrorKind::NotFound => {
            store(write::create_own(&root, FILE, text.as_bytes()))?
        }
        Err(e) => return Err(e),
    };
    Ok(Backfilled {
        commits: commits.len(),
        moments: moments.len(),
        written,
    })
}

fn store(written: Result<(), write::WriteError>) -> io::Result<bool> {
    match written {
        Ok(()) => Ok(true),
        Err(write::WriteError::Changed) => Err(io::Error::other(format!(
            "{FILE} changed while it was written; run again"
        ))),
        Err(e) => Err(io::Error::other(format!("can't write {FILE}: {e:?}"))),
    }
}

/// A note's key from where and when it first appeared, so every run mints the same one.
fn mint(sha: &str, path: &RelPath) -> NoteKey {
    let bytes = [sha, path.as_str()].join("\0");
    NoteKey(format!("{:016x}", fnv(bytes.as_bytes())))
}

/// The tasks written new in `new`, and those ticked done in it, by item id: a task whose
/// words changed reads as a new one, as it does in a diff.
fn tasks(path: &RelPath, old: &str, new: &str, settings: &Settings) -> Vec<Happened> {
    let done = |state: Option<StatusKind>| state == Some(StatusKind::Done);
    let before: HashMap<ItemId, bool> = parse::note(path, old, settings)
        .items
        .into_iter()
        .filter(|item| item.kind == ItemKind::Task)
        .map(|item| (item.id, done(item.state)))
        .collect();
    let mut happened = Vec::new();
    for item in parse::note(path, new, settings).items {
        if item.kind != ItemKind::Task {
            continue;
        }
        let was = before.get(&item.id);
        if was.is_none() {
            happened.push(Happened::TaskAdded {
                path: path.clone(),
                text: item.text.clone(),
            });
        }
        if done(item.state) && was != Some(&true) {
            happened.push(Happened::TaskDone {
                path: path.clone(),
                text: item.text,
            });
        }
    }
    happened
}

/// The workspace path of a repository path, when it is a note under the root.
fn note_path(prefix: &str, path: &[u8]) -> Option<RelPath> {
    let path = std::str::from_utf8(path).ok()?.strip_prefix(prefix)?;
    let path = RelPath::new(path).ok()?;
    let note = path.extension() == Some("md") && !path.as_str().split('/').any(skipped);
    note.then_some(path)
}

fn git(root: &Path) -> Command {
    let mut git = Command::new("git");
    git.arg("-C")
        .arg(root)
        .args(["-c", "log.showSignature=false"]);
    git
}

fn output(command: &mut Command) -> io::Result<Option<Vec<u8>>> {
    let out = command
        .stderr(Stdio::null())
        .output()
        .map_err(|e| io::Error::other(format!("can't run git: {e}")))?;
    Ok(out.status.success().then_some(out.stdout))
}

/// Whether `run` has commits to read: `root` is in a git repository whose history touches it.
pub fn in_repo(root: &Path) -> bool {
    let last = output(git(root).args(["log", "-1", "--format=%H", "--", "."]));
    matches!(last, Ok(Some(sha)) if !sha.is_empty())
}

/// The root's path in its repository, `""` at the top or `Folder/` below it.
fn prefix(root: &Path) -> io::Result<String> {
    let top = output(git(root).args(["rev-parse", "--show-toplevel"]))?.ok_or_else(|| {
        io::Error::other(format!("{} is not in a git repository", root.display()))
    })?;
    let top = String::from_utf8(top).map_err(io::Error::other)?;
    let top = PathBuf::from(top.trim_end_matches('\n')).canonicalize()?;
    let below = root.strip_prefix(&top).map_err(io::Error::other)?;
    let parts: Option<Vec<&str>> = below.iter().map(|part| part.to_str()).collect();
    let parts = parts.ok_or_else(|| io::Error::other("the workspace's path isn't UTF-8"))?;
    Ok(parts.iter().map(|part| format!("{part}/")).collect())
}

struct Commit {
    sha: String,
    /// The author's time, RFC 3339.
    at: String,
    changes: Vec<FileChange>,
}

struct FileChange {
    /// `A`, `M`, `D`, `R` or `T`, as git writes it.
    status: u8,
    old: String,
    new: String,
    /// Renames only: the path it had.
    from: Option<Vec<u8>>,
    to: Vec<u8>,
}

/// Every commit that touched the root, oldest first, along the first parent: a merge counts as
/// one commit with everything it brought in, so every change applies to the notes as they were
/// after the one before it.
fn log(root: &Path) -> io::Result<Vec<Commit>> {
    if output(git(root).args(["rev-parse", "--verify", "--quiet", "HEAD"]))?.is_none() {
        return Ok(Vec::new());
    }
    let out = output(git(root).args([
        "log",
        "--first-parent",
        "--diff-merges=first-parent",
        "--reverse",
        "--raw",
        "-M",
        "--no-abbrev",
        "-z",
        "--format=commit %H %aI",
        "--",
        ".",
    ]))?
    .ok_or_else(|| io::Error::other("git log failed"))?;
    let mut commits: Vec<Commit> = Vec::new();
    let mut fields = out
        .split(|b| *b == 0)
        .map(|field| field.strip_prefix(b"\n").unwrap_or(field));
    while let Some(field) = fields.next() {
        if let Some(head) = field.strip_prefix(b"commit ") {
            let head = String::from_utf8_lossy(head);
            let (sha, at) = head.split_once(' ').unwrap_or((&head, ""));
            commits.push(Commit {
                sha: sha.to_string(),
                at: at.to_string(),
                changes: Vec::new(),
            });
        } else if let Some(raw) = field.strip_prefix(b":") {
            let raw = String::from_utf8_lossy(raw);
            let parts: Vec<&str> = raw.split(' ').collect();
            let [_, _, old, new, status] = parts[..] else {
                continue;
            };
            let status = status.as_bytes()[0];
            let first = fields.next().unwrap_or_default().to_vec();
            let (from, to) = match status {
                b'R' | b'C' => (Some(first), fields.next().unwrap_or_default().to_vec()),
                _ => (None, first),
            };
            if let Some(commit) = commits.last_mut() {
                commit.changes.push(FileChange {
                    status,
                    old: old.to_string(),
                    new: new.to_string(),
                    from,
                    to,
                });
            }
        }
    }
    Ok(commits)
}

/// File contents by blob id, from one `git cat-file --batch` for the whole run.
struct Blobs {
    child: Child,
    input: ChildStdin,
    output: BufReader<ChildStdout>,
}

impl Blobs {
    fn open(root: &Path) -> io::Result<Self> {
        let mut child = git(root)
            .args(["cat-file", "--batch"])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|e| io::Error::other(format!("can't run git: {e}")))?;
        // Both are piped just above, so both are there.
        let input = child.stdin.take().expect("piped");
        let output = BufReader::new(child.stdout.take().expect("piped"));
        Ok(Blobs {
            child,
            input,
            output,
        })
    }

    /// The blob's text; empty when it is missing or not UTF-8, which no note is.
    fn text(&mut self, id: &str) -> io::Result<String> {
        writeln!(self.input, "{id}")?;
        self.input.flush()?;
        let mut head = String::new();
        self.output.read_line(&mut head)?;
        let size = match head.trim_end().split(' ').collect::<Vec<_>>()[..] {
            [_, "blob", size] => size.parse::<usize>().map_err(io::Error::other)?,
            _ => return Ok(String::new()),
        };
        let mut bytes = vec![0; size + 1];
        self.output.read_exact(&mut bytes)?;
        bytes.pop();
        Ok(String::from_utf8(bytes).unwrap_or_default())
    }
}

impl Drop for Blobs {
    fn drop(&mut self) {
        // git may have ended already, and a drop has no one to tell: nothing is left to do.
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::write::tests::folder;

    fn git_in(repo: &Path, args: &[&str], day: u32) {
        let date = format!("2026-01-{day:02}T09:00:00-05:00");
        let out = Command::new("git")
            .arg("-C")
            .arg(repo)
            .args(args)
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("GIT_AUTHOR_NAME", "a")
            .env("GIT_AUTHOR_EMAIL", "a@example.com")
            .env("GIT_COMMITTER_NAME", "a")
            .env("GIT_COMMITTER_EMAIL", "a@example.com")
            .env("GIT_AUTHOR_DATE", &date)
            .env("GIT_COMMITTER_DATE", &date)
            .output()
            .unwrap();
        assert!(out.status.success(), "git {args:?}: {out:?}");
    }

    fn commit(repo: &Path, day: u32) {
        git_in(repo, &["add", "-A"], day);
        git_in(repo, &["commit", "-qm", "c"], day);
    }

    fn put(repo: &Path, path: &str, text: &str) {
        let file = repo.join(path);
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(file, text).unwrap();
    }

    fn read(root: &Path) -> (Vec<u8>, Vec<Moment>) {
        let bytes = fs::read(root.join(FILE)).unwrap();
        let moments = String::from_utf8(bytes.clone())
            .unwrap()
            .lines()
            .map(|line| serde_json::from_str(line).unwrap())
            .collect();
        (bytes, moments)
    }

    fn rel(s: &str) -> RelPath {
        RelPath::new(s).unwrap()
    }

    #[test]
    fn a_vault_folders_git_history_reads_as_moments_that_follow_a_note_across_a_rename() {
        let repo = folder("backfill");
        let root = repo.join("vault");
        let body = "# Ideas\n\nA line about the garden that stays.\nAnother that stays.\n\
                    And one more that stays the same through the rename.\n";
        git_in(&repo, &["init", "-q"], 1);
        put(&repo, "outside.md", "- [ ] not in the vault\n");
        put(&repo, "vault/.obsidian/app.json", "{}");
        put(&repo, "vault/pic.png", "png");
        put(&repo, "vault/Old.md", "old\n");
        put(
            &repo,
            "vault/Ideas.md",
            &format!("{body}- [ ] water plants\n"),
        );
        commit(&repo, 1);
        fs::remove_file(repo.join("vault/Ideas.md")).unwrap();
        put(
            &repo,
            "vault/Garden.md",
            &format!("{body}- [x] water plants ✅ 2026-01-02\n- [ ] buy seeds\n"),
        );
        commit(&repo, 2);
        fs::remove_file(repo.join("vault/Old.md")).unwrap();
        commit(&repo, 3);
        put(&repo, "vault/Draft.md", "not committed yet\n");

        let first = run(&root).unwrap();
        let summary = Backfilled {
            commits: 3,
            moments: 8,
            written: true,
        };
        assert_eq!(first, summary);
        let (bytes, moments) = read(&root);
        let garden = moments[0].note.clone();
        let old = moments[2].note.clone();
        assert_ne!(garden, old);
        assert!(moments.iter().all(|m| m.source == Source::Git));
        let seen: Vec<(String, NoteKey, Happened)> = moments
            .into_iter()
            .map(|m| (m.at, m.note, m.what))
            .collect();
        let day = |d: u32| format!("2026-01-{d:02}T09:00:00-05:00");
        let water = || "water plants".to_string();
        let expected = [
            (
                day(1),
                &garden,
                Happened::Created {
                    path: rel("Ideas.md"),
                },
            ),
            (
                day(1),
                &garden,
                Happened::TaskAdded {
                    path: rel("Ideas.md"),
                    text: water(),
                },
            ),
            (
                day(1),
                &old,
                Happened::Created {
                    path: rel("Old.md"),
                },
            ),
            (
                day(2),
                &garden,
                Happened::Renamed {
                    from: rel("Ideas.md"),
                    to: rel("Garden.md"),
                },
            ),
            (
                day(2),
                &garden,
                Happened::Changed {
                    path: rel("Garden.md"),
                },
            ),
            (
                day(2),
                &garden,
                Happened::TaskDone {
                    path: rel("Garden.md"),
                    text: water(),
                },
            ),
            (
                day(2),
                &garden,
                Happened::TaskAdded {
                    path: rel("Garden.md"),
                    text: "buy seeds".to_string(),
                },
            ),
            (
                day(3),
                &old,
                Happened::Removed {
                    path: rel("Old.md"),
                },
            ),
        ];
        let expected: Vec<(String, NoteKey, Happened)> = expected
            .into_iter()
            .map(|(at, key, what)| (at, key.clone(), what))
            .collect();
        assert_eq!(seen, expected);

        let again = run(&root).unwrap();
        assert!(!again.written, "the same history writes nothing");
        assert_eq!(read(&root).0, bytes, "and leaves the file as it was");

        put(
            &repo,
            "vault/Garden.md",
            &format!("{body}- [x] water plants\n"),
        );
        commit(&repo, 4);
        assert_eq!(run(&root).unwrap().commits, 4);
        let (longer, moments) = read(&root);
        assert!(longer.starts_with(&bytes), "a new commit extends the file");
        assert_eq!(moments.last().unwrap().note, garden);
    }
}
