//! Obsidian's link resolution: a link's target to the file it leads to.
//!
//! Case never matters, and a note may be named without `.md`. A target leads to the shallowest
//! file whose path ends with it (of several as deep, the first by path), so a path from the
//! root wins over a name. `./` and `../` lead from the linking note's folder, and `/` from the
//! root, to that path only. An empty target (`[[#Heading]]`) is the linking note itself.

use crate::model::RelPath;
use std::collections::HashMap;

pub struct Resolver {
    /// By the last part a link names (a file's name, lowercased; a note's also without `.md`):
    /// the files it may lead to, each with the path a link names it by, shallowest first, then
    /// by path.
    by_name: HashMap<String, Vec<(String, RelPath)>>,
}

impl Resolver {
    /// Over every file in the workspace (notes and attachments).
    pub fn new<'a>(files: impl IntoIterator<Item = &'a RelPath>) -> Self {
        let mut by_name: HashMap<String, Vec<(String, RelPath)>> = HashMap::new();
        for file in files {
            let path = file.as_str().to_lowercase();
            let without_md = path
                .strip_suffix(".md")
                .filter(|_| file.extension() == Some("md"));
            for named in [Some(path.as_str()), without_md].into_iter().flatten() {
                let name = named.rsplit('/').next().unwrap_or(named);
                let files = by_name.entry(name.to_string()).or_default();
                files.push((named.to_string(), file.clone()));
            }
        }
        for files in by_name.values_mut() {
            files.sort_by(|(_, a), (_, b)| depth(a).cmp(&depth(b)).then_with(|| a.cmp(b)));
        }
        Resolver { by_name }
    }

    /// The file a link written in `from` with this target (no subpath) leads to.
    pub fn resolve(&self, from: &RelPath, target: &str) -> Option<RelPath> {
        let target = target.trim();
        if target.is_empty() {
            return Some(from.clone());
        }
        let (path, exact) = if let Some(rest) = target.strip_prefix('/') {
            (normalize("", rest)?, true)
        } else if target.starts_with("./") || target.starts_with("../") {
            (normalize(from.parent().unwrap_or(""), target)?, true)
        } else {
            (target.to_string(), false)
        };
        let path = path.to_lowercase();
        let tail = format!("/{path}");
        let name = path.rsplit('/').next().unwrap_or(&path);
        let files = self.by_name.get(name)?;
        let found = files
            .iter()
            .find(|(named, _)| *named == path || (!exact && named.ends_with(&tail)));
        found.map(|(_, file)| file.clone())
    }
}

fn depth(path: &RelPath) -> usize {
    path.as_str().matches('/').count()
}

/// `rel` followed from the folder `dir`: `None` when it leaves the workspace.
fn normalize(dir: &str, rel: &str) -> Option<String> {
    let mut parts: Vec<&str> = dir.split('/').filter(|p| !p.is_empty()).collect();
    for part in rel.split('/') {
        match part {
            "" | "." => {}
            ".." => {
                parts.pop()?;
            }
            part => parts.push(part),
        }
    }
    Some(parts.join("/"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolves_like_obsidian() {
        let files = [
            "Note.md",
            "Projects/Note.md",
            "Work/Sub/Plan.md",
            "Archive/Plan.md",
            "b/Deep.md",
            "a/Deep.md",
            "x/y/Deep.md",
            "Notes/Trip.md",
            "Notes/ticket.pdf",
            "Maps/deep/map.pdf",
        ]
        .map(|f| RelPath::new(f).unwrap());
        let resolver = Resolver::new(&files);
        let trip = RelPath::new("Notes/Trip.md").unwrap();
        let cases = [
            ("Note", Some("Note.md"), "the shallowest of a name"),
            (
                "deep",
                Some("a/Deep.md"),
                "of as deep, the first by path, in any case",
            ),
            (
                "Projects/Note",
                Some("Projects/Note.md"),
                "a path from the root before a name",
            ),
            ("projects/note.md", Some("Projects/Note.md"), "with `.md`"),
            ("Sub/Plan", Some("Work/Sub/Plan.md"), "the end of a path"),
            ("Missing/Plan", None, "a folder that isn't there"),
            ("./ticket.pdf", Some("Notes/ticket.pdf"), "beside the note"),
            (
                "../Maps/deep/map.pdf",
                Some("Maps/deep/map.pdf"),
                "up from the note",
            ),
            ("./Note", None, "a relative path, never a name"),
            ("../../outside.pdf", None, "out of the workspace"),
            ("/Notes/Trip", Some("Notes/Trip.md"), "from the root"),
            (
                "MAP.PDF",
                Some("Maps/deep/map.pdf"),
                "an attachment by name",
            ),
            ("map", None, "only `.md` may be left out"),
            ("", Some("Notes/Trip.md"), "a heading in the note itself"),
        ];
        for (target, want, rule) in cases {
            let got = resolver.resolve(&trip, target);
            assert_eq!(
                got.as_ref().map(RelPath::as_str),
                want,
                "{target:?}: {rule}"
            );
        }
    }
}
