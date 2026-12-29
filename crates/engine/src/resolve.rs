//! A link's target to the file it leads to, by docs/mine.md's rules.
//!
//! Case never matters, and a note may be named without `.md`. Three steps are tried in order, and
//! the first that names any file answers: a path from the root; a path from the linking note's
//! folder, when the target starts with `./` or `../`; the name of a note or an attachment, for a
//! wikilink only. One file named is where the link leads; two or more leave it ambiguous. An
//! empty target (`[[#Heading]]`) is the linking note itself.

use crate::model::{Link, LinkForm, RelPath, Resolution, names_a_note};
use crate::{parse, render};
use std::collections::HashMap;
use std::sync::OnceLock;

/// Files by what a link may call them, lowercased (a path or a file name, and a note's also
/// without `.md`): one file or more each, sorted by path.
type Called = HashMap<String, Vec<RelPath>>;

pub struct Resolver {
    paths: Called,
    names: Called,
    /// What `link_to` gives for each note, worked out when the first is asked for.
    links: OnceLock<HashMap<RelPath, Option<String>>>,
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
        Resolver {
            paths,
            names,
            links: OnceLock::new(),
        }
    }

    /// Where `link`, written in the note at `from`, leads; `None` when no file answers it.
    pub fn resolve(&self, from: &RelPath, link: &Link) -> Option<Resolution> {
        let target = link.target.trim();
        if target.is_empty() {
            return Some(Resolution::Resolved(from.clone()));
        }
        Some(match self.called(from, target, link.form)? {
            [file] => Resolution::Resolved(file.clone()),
            files => Resolution::Ambiguous(files.to_vec()),
        })
    }

    /// The files `target`, not empty and with no space around it, names in a link of `form` in the
    /// note at `from`.
    fn called(&self, from: &RelPath, target: &str, form: LinkForm) -> Option<&[RelPath]> {
        let key = target.to_lowercase();
        let from_folder = || {
            let path = is_relative(&key).then(|| normalize(from.parent().unwrap_or(""), target));
            self.paths.get(&path.flatten()?.to_lowercase())
        };
        let by_name = || self.names.get(&key).filter(|_| form == LinkForm::Wiki);
        let found = self.paths.get(&key).or_else(from_folder).or_else(by_name)?;
        Some(found)
    }

    /// The shortest target that leads to `note` from a wikilink in any note: its name, else its
    /// path, each without `.md` where that is enough. `None` when it can't be written in one, as a
    /// name with a `#` or a `]` can't, or when another file answers to every one.
    pub fn link_to(&self, note: &RelPath) -> Option<String> {
        let links = self.links.get_or_init(|| {
            // Only by its whole path: a note is in `paths` without its `.md` too.
            let whole = self.paths.iter().filter(|(path, _)| path.ends_with(".md"));
            let notes = whole.flat_map(|(_, notes)| notes);
            let link = |note: &RelPath| (note.clone(), self.shortest(note));
            notes.map(link).collect()
        });
        links.get(note).cloned().flatten()
    }

    /// `link_to`, worked out.
    fn shortest(&self, note: &RelPath) -> Option<String> {
        let leads = |target: &&str| {
            let named = self.called(note, target.trim(), LinkForm::Wiki);
            named == Some(std::slice::from_ref(note)) && reads_back(note, target)
        };
        [note.file_name(), note.as_str()]
            .into_iter()
            .flat_map(|name| [name.strip_suffix(".md").unwrap_or(name), name])
            .find(leads)
            .map(str::to_owned)
    }

    /// Whether a file in any folder is called `name`, case aside, as a wikilink could say it. When
    /// none is, no path that ends in `name` is taken either.
    pub fn has_name(&self, name: &str) -> bool {
        self.names.contains_key(&name.to_lowercase())
    }

    /// Fills in where `link`, written in the note at `from`, leads: whether that is elsewhere than
    /// before.
    pub fn lead(&self, from: &RelPath, link: &mut Link) -> bool {
        let to = self.resolve(from, link);
        link.new_note = to.is_none().then(|| new_note(from, link)).flatten();
        let moved = link.resolution != to;
        link.resolution = to;
        moved
    }
}

/// Whether `[[target]]` in the note at `from` is read as one link to `target` as it stands. Reading
/// it costs far more than looking a name up, so a target of only letters, digits and characters
/// Markdown takes as they are isn't read.
fn reads_back(from: &RelPath, target: &str) -> bool {
    let as_is = |c: char| !c.is_ascii() || c.is_ascii_alphanumeric() || " -_.,'()&/".contains(c);
    if !target.is_empty() && target.trim() == target && target.chars().all(as_is) {
        return true;
    }
    let links = parse::note(from, &format!("[[{target}]]")).links;
    matches!(&links[..], [link] if link.target == target)
}

/// What a link's target is called when it is another kind of file than a note: any name with an
/// extension in an embed or a Markdown link, which give a file's whole name. In a wikilink, where
/// `[[v1.2]]` is a note's name, only an image's or a PDF's.
fn names_a_file(link: &Link, target: &str) -> bool {
    let name = target.rsplit('/').next().unwrap_or(target);
    let Some((_, extension)) = name.rsplit_once('.') else {
        return false;
    };
    if extension.is_empty() || !extension.chars().all(|c| c.is_ascii_alphanumeric()) {
        return false;
    }
    if link.embed || link.form == LinkForm::Markdown {
        return !extension.eq_ignore_ascii_case("md");
    }
    extension.eq_ignore_ascii_case("pdf") || render::image_mime(extension).is_some()
}

/// The name of the note that `link`, written in the note at `from` and leading nowhere, would lead
/// to once made (`Link::new_note`): its target, from the mine's root.
pub(crate) fn new_note(from: &RelPath, link: &Link) -> Option<String> {
    let target = link.target.trim();
    if names_a_file(link, target) {
        return None;
    }
    let from_folder = if is_relative(target) {
        Some(normalize(from.parent().unwrap_or(""), target)?)
    } else {
        None
    };
    // No note can have a path that is refused, so there is none to offer.
    names_a_note(from_folder.as_deref().unwrap_or(target))
        .then(|| from_folder.unwrap_or_else(|| target.to_string()))
}

/// Whether `target` is a path from the linking note's folder.
fn is_relative(target: &str) -> bool {
    target.starts_with("./") || target.starts_with("../")
}

/// `rel` followed from the folder `dir`: `None` when it leaves the workspace.
pub(crate) fn normalize(dir: &str, rel: &str) -> Option<String> {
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
    use crate::model::Resolution;
    use crate::write::tests::{rel, workspace};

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
        let trip: Vec<&str> = rows.iter().map(|(written, ..)| *written).collect();
        let trip = trip.join("\n");
        let ws = workspace(
            "resolve-table",
            &[
                ("Notes/Trip.md", &trip),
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
            ],
        );
        let links = &ws.note(&rel("Notes/Trip.md")).unwrap().links;
        assert_eq!(links.len(), rows.len(), "{links:#?}");
        for ((written, want, rule), link) in rows.iter().zip(links) {
            assert_eq!(&link.resolution, want, "{written}: {rule}");
        }
    }

    #[test]
    fn a_row_gives_the_shortest_wikilink_that_leads_to_its_note() {
        let rows = [
            ("Projects/Assay Log.md", Some("Assay Log")),
            ("Lode.md", Some("Lode")),
            ("Concepts/Lode.md", Some("Concepts/Lode")),
            ("Mines/Assay.md", Some("Mines/Assay")),
            ("Notes/Assay.md", Some("Notes/Assay")),
            ("LICENSE.md", Some("LICENSE.md")),
            ("Notes/C#.md", None),
            ("Notes/a|b.md", None),
            ("Notes/x]] y.md", None),
        ];
        let mut files: Vec<(&str, &str)> = rows.iter().map(|(path, _)| (*path, "")).collect();
        files.push(("LICENSE", ""));
        let written = rows.map(|(_, link)| link.map(|to| format!("[[{to}]]\n")));
        let written: String = written.into_iter().flatten().collect();
        files.push(("Trips/From.md", &written));
        let ws = workspace("resolve-link-to", &files);
        let listed = ws.note_rows("");
        for (path, want) in rows {
            let row = listed.iter().find(|row| row.path == rel(path)).unwrap();
            assert_eq!(row.link.as_deref(), want, "{path}");
        }
        let links = ws.note(&rel("Trips/From.md")).unwrap().links.iter();
        let led: Vec<&str> = links.map(|l| l.resolved().unwrap().as_str()).collect();
        let linked = rows.iter().filter(|(_, link)| link.is_some());
        assert_eq!(led, linked.map(|(path, _)| *path).collect::<Vec<_>>());
    }
}
