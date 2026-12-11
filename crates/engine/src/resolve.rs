//! A link's target to the file it leads to, by docs/mine.md's rules.
//!
//! Case never matters, and a note may be named without `.md`. Three steps are tried in order, and
//! the first that names any file answers: a path from the root; a path from the linking note's
//! folder, when the target starts with `./` or `../`; the name of a note or an attachment, for a
//! wikilink only. One file named is where the link leads; two or more leave it ambiguous. An
//! empty target (`[[#Heading]]`) is the linking note itself.

use crate::model::{Link, LinkForm, RelPath, Resolution};
use std::collections::HashMap;

/// Files by what a link may call them, lowercased (a path or a file name, and a note's also
/// without `.md`): one file or more each, sorted by path.
type Called = HashMap<String, Vec<RelPath>>;

pub struct Resolver {
    paths: Called,
    names: Called,
}

impl Resolver {
    /// Over every file in the workspace (notes and attachments).
    pub fn new<'a>(files: impl IntoIterator<Item = &'a RelPath>) -> Self {
        let (mut paths, mut names) = (Called::new(), Called::new());
        for file in files {
            let path = file.as_str().to_lowercase();
            let note = path
                .strip_suffix(".md")
                .filter(|_| file.extension() == Some("md"));
            for path in [Some(path.as_str()), note].into_iter().flatten() {
                let name = path.rsplit('/').next().unwrap_or(path);
                paths
                    .entry(path.to_string())
                    .or_default()
                    .push(file.clone());
                names
                    .entry(name.to_string())
                    .or_default()
                    .push(file.clone());
            }
        }
        for files in paths.values_mut().chain(names.values_mut()) {
            files.sort();
        }
        Resolver { paths, names }
    }

    /// Where `link`, written in the note at `from`, leads; `None` when no file answers it.
    pub fn resolve(&self, from: &RelPath, link: &Link) -> Option<Resolution> {
        let target = link.target.trim();
        if target.is_empty() {
            return Some(Resolution::Resolved(from.clone()));
        }
        let relative = target.starts_with("./") || target.starts_with("../");
        let from_folder = relative.then(|| normalize(from.parent().unwrap_or(""), target));
        let steps = [
            (&self.paths, Some(target.to_string())),
            (&self.paths, from_folder.flatten()),
            (
                &self.names,
                (link.form == LinkForm::Wiki).then(|| target.to_string()),
            ),
        ];
        let found = steps.into_iter().find_map(|(called, key)| {
            let key = key?.to_lowercase();
            called.get(&key)
        })?;
        Some(match &found[..] {
            [file] => Resolution::Resolved(file.clone()),
            files => Resolution::Ambiguous(files.to_vec()),
        })
    }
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
    use crate::model::{RelPath, Resolution};
    use crate::workspace::Workspace;
    use std::fs;

    fn rel(path: &str) -> RelPath {
        RelPath::new(path).unwrap()
    }

    #[test]
    fn a_target_leads_by_a_root_path_a_relative_path_or_a_name_only_one_file_has() {
        let to = |path: &str| Some(Resolution::Resolved(rel(path)));
        let either = |paths: &[&str]| {
            Some(Resolution::Ambiguous(
                paths.iter().map(|p| rel(p)).collect(),
            ))
        };
        let rows = [
            (
                "[[Lode]]",
                to("Lode.md"),
                "a root path, before a note elsewhere with the name",
            ),
            (
                "[[concepts/lode.MD]]",
                to("Concepts/Lode.md"),
                "a root path in any case",
            ),
            (
                "[[Assay]]",
                either(&["Mines/Assay.md", "Notes/Assay.md"]),
                "a name two notes have leads to neither",
            ),
            (
                "[[Assay Log]]",
                to("Projects/Assay Log.md"),
                "a name one note has",
            ),
            (
                "[[MAP.PDF]]",
                to("Maps/deep/map.pdf"),
                "an attachment's name",
            ),
            ("[[map]]", None, "only a note's `.md` may be left out"),
            ("[[Sub/Plan]]", None, "the end of a path is no path"),
            (
                "[[./ticket.pdf]]",
                to("Notes/ticket.pdf"),
                "from the note's folder",
            ),
            (
                "[[../Maps/deep/map.pdf]]",
                to("Maps/deep/map.pdf"),
                "up from it",
            ),
            (
                "[[#Packing]]",
                to("Notes/Trip.md"),
                "a heading in the note itself",
            ),
            (
                "[x](My%20Note.md)",
                to("My Note.md"),
                "a Markdown link by a root path",
            ),
            ("[x](Beside.md)", None, "a Markdown link never by a name"),
        ];
        let dir = crate::write::tests::folder("resolve-table");
        let trip: Vec<&str> = rows.iter().map(|(written, ..)| *written).collect();
        let trip = trip.join("\n");
        let files = [
            (".lode.toml", "format = 1\n"),
            ("Notes/Trip.md", trip.as_str()),
            ("Lode.md", ""),
            ("Concepts/Lode.md", ""),
            ("Mines/Assay.md", ""),
            ("Notes/Assay.md", ""),
            ("Projects/Assay Log.md", ""),
            ("Maps/deep/map.pdf", ""),
            ("Work/Sub/Plan.md", ""),
            ("Notes/ticket.pdf", ""),
            ("Notes/Beside.md", ""),
            ("My Note.md", ""),
        ];
        for (path, text) in files {
            let at = dir.join(path);
            fs::create_dir_all(at.parent().unwrap()).unwrap();
            fs::write(at, text).unwrap();
        }
        let ws = Workspace::open(&dir).unwrap();
        let links = &ws.note(&rel("Notes/Trip.md")).unwrap().links;
        assert_eq!(links.len(), rows.len(), "{links:#?}");
        for ((written, want, rule), link) in rows.iter().zip(links) {
            assert_eq!(&link.resolution, want, "{written}: {rule}");
        }
    }
}
