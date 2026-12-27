//! A tag or a property changed in a note's frontmatter, every other byte of the note as it was.
//!
//! `parse` says where the frontmatter is and what a tag is. Here the lines of one entry are found
//! and rewritten, and the new text is read back before anything is written: a change that would
//! touch another entry, or lose something in the one it is about, is refused.

use crate::edit::{self, eol_of};
use crate::model::{EditError, PropChange, RelPath, Undo};
use crate::parse;
use crate::workspace::Workspace;
use serde_yaml::{Mapping, Value};
use std::ops::Range;

const TAGS: &str = "tags";

/// Makes `change` to `text`, what the note at `path` holds on disk. The undo has no files when the
/// note says so already, and nothing is written.
pub(crate) fn apply(
    ws: &mut Workspace,
    path: &RelPath,
    text: String,
    change: &PropChange,
) -> Result<Undo, EditError> {
    let Some(new) = edited(path, &text, change)? else {
        return Ok(Undo::default());
    };
    let written = edit::put(ws, path.clone(), Some(text), &new)?;
    Ok(Undo {
        files: vec![written],
    })
}

/// `text` with `change` made and read back; `None` when it says so already.
fn edited(path: &RelPath, text: &str, change: &PropChange) -> Result<Option<String>, EditError> {
    let (yaml, body) = parse::frontmatter(text);
    let was = mapping(yaml.unwrap_or_default())?;
    let tags = parse::frontmatter_tags(&parse::note(path, text).properties);
    let (key, want) = match change {
        PropChange::AddTag { tag } => {
            let tag = tag.trim().trim_start_matches('#');
            if !parse::is_tag(tag) || !tag.chars().all(parse::is_tag_char) {
                return Err(EditError::refused(format!(
                    "{tag:?} isn't a tag: one is letters, digits, `_`, `-` and `/`, and not only digits"
                )));
            }
            if tags.iter().any(|held| held == tag) {
                return Ok(None);
            }
            let mut listed = listed(was.get(TAGS))?;
            listed.push(tag.into());
            (TAGS, Some(Value::Sequence(listed)))
        }
        PropChange::RemoveTag { tag } => {
            let tag = tag.trim().trim_start_matches('#');
            if !tags.iter().any(|held| held == tag) {
                return Err(EditError::refused(format!(
                    "the note's frontmatter has no tag {tag:?}"
                )));
            }
            let mut listed = listed(was.get(TAGS))?;
            listed.retain(|held| held.as_str() != Some(tag));
            let left = (!listed.is_empty()).then_some(Value::Sequence(listed));
            (TAGS, left)
        }
        PropChange::SetProperty { key, value } => {
            let key = settable(key.trim())?;
            if value.contains(['\n', '\r']) {
                return Err(EditError::refused("a property's value is one line"));
            }
            let want = Value::from(value.as_str());
            if was.get(key) == Some(&want) {
                return Ok(None);
            }
            (key, Some(want))
        }
        PropChange::RemoveProperty { key } => {
            not_tags(key)?;
            if !was.contains_key(key) {
                return Err(EditError::refused(format!(
                    "the note has no property {key:?}"
                )));
            }
            (key.as_str(), None)
        }
    };
    let entry = match &want {
        Some(value) => Some(format!("{}: {}", scalar(key)?, written(value)?)),
        None => None,
    };
    let new = match yaml {
        Some(yaml) => {
            let has = was.contains_key(key);
            let yaml_now = replaced(yaml, key, has, entry.as_deref(), eol_of(text))?;
            fenced(text, yaml, body, &yaml_now)
        }
        None => {
            let (bom, rest) = text.split_at(body);
            let (entry, eol) = (entry.unwrap_or_default(), eol_of(text));
            format!("{bom}---{eol}{entry}{eol}---{eol}{rest}")
        }
    };
    if !reads_back(&new, &text[body..], key, was, want.as_ref()) {
        return Err(EditError::refused(format!(
            "lode can't change {key:?} without changing something else in the frontmatter; edit the note's text"
        )));
    }
    Ok(Some(new))
}

/// Whether `new` holds `body`, `want` as `key`, and every other entry as in `was`.
fn reads_back(new: &str, body: &str, key: &str, mut was: Mapping, want: Option<&Value>) -> bool {
    let (yaml, at) = parse::frontmatter(new);
    // Text that doesn't read as properties any more is what this looks for: the change is refused.
    let Ok(mut now) = mapping(yaml.unwrap_or_default()) else {
        return false;
    };
    was.remove(key);
    now.remove(key).as_ref() == want && now == was && &new[at..] == body
}

/// The properties `yaml` holds, none when it is empty or only comments.
fn mapping(yaml: &str) -> Result<Mapping, EditError> {
    // The line break stands for the opening `---`, so an error names the note's own line.
    match serde_yaml::from_str(&format!("\n{yaml}")) {
        Ok(Value::Null) => Ok(Mapping::new()),
        Ok(Value::Mapping(map)) => Ok(map),
        Ok(_) => Err(EditError::refused(
            "the note's frontmatter isn't properties, each `name: value`; edit the note's text",
        )),
        Err(e) => Err(EditError::refused(format!(
            "the note's frontmatter isn't YAML lode can read ({e}); fix it in the note's text"
        ))),
    }
}

/// What `tags` holds, one by one, a string of several names split. A number or the like is no tag,
/// but stays; anything that holds more is refused, since a list of names would lose it.
fn listed(tags: Option<&Value>) -> Result<Vec<Value>, EditError> {
    let held = match tags {
        None | Some(Value::Null) => &[],
        Some(Value::Sequence(held)) => held.as_slice(),
        Some(one) => std::slice::from_ref(one),
    };
    let mut listed = Vec::new();
    for value in held {
        match value {
            Value::String(names) => listed.extend(parse::tag_words(names).map(Value::from)),
            Value::Null | Value::Bool(_) | Value::Number(_) => listed.push(value.clone()),
            Value::Sequence(_) | Value::Mapping(_) | Value::Tagged(_) => {
                return Err(EditError::refused(
                    "the note's `tags` isn't a plain list of tags; edit the note's text",
                ));
            }
        }
    }
    Ok(listed)
}

fn not_tags(key: &str) -> Result<(), EditError> {
    if key == TAGS {
        return Err(EditError::refused(
            "`tags` is changed by adding or removing a tag",
        ));
    }
    Ok(())
}

/// `key`, when a property can be given that name.
fn settable(key: &str) -> Result<&str, EditError> {
    not_tags(key)?;
    let inside = |c: char| c.is_whitespace() || c.is_control() || matches!(c, ':' | '#');
    if key.is_empty()
        || key.contains(inside)
        || key.starts_with(|c| "-?[]{},&*!|>'\"%@`".contains(c))
    {
        return Err(EditError::refused(format!(
            "{key:?} can't be a property's name: one has no spaces, `:` or `#`, and starts with no punctuation YAML reads"
        )));
    }
    Ok(key)
}

/// A value as YAML on one line: a list between brackets, or a scalar.
fn written(value: &Value) -> Result<String, EditError> {
    let Value::Sequence(values) = value else {
        return scalar(value);
    };
    let one = |value: &Value| match value.as_str() {
        // Between brackets a comma or a bracket would end a word YAML leaves unquoted elsewhere.
        Some(name) if !name.chars().all(parse::is_tag_char) => {
            Ok(serde_json::Value::from(name).to_string())
        }
        _ => scalar(value),
    };
    let values: Result<Vec<String>, EditError> = values.iter().map(one).collect();
    Ok(format!("[{}]", values?.join(", ")))
}

/// `value` as YAML writes it, quoted when it would read as something else.
fn scalar(value: impl serde::Serialize) -> Result<String, EditError> {
    let text = serde_yaml::to_string(&value)
        .map_err(|e| EditError::refused(format!("lode can't write that as YAML: {e}")))?;
    Ok(text.trim_end_matches('\n').to_string())
}

/// `yaml` with `entry` where `key` is (`has`), or last when it isn't there; without `entry`, `key`
/// taken out. A comment at the end of the entry's first line stays on it.
fn replaced(
    yaml: &str,
    key: &str,
    has: bool,
    entry: Option<&str>,
    eol: &str,
) -> Result<String, EditError> {
    let content = |line: &&str| !line.trim().is_empty() && !line.trim_start().starts_with('#');
    if yaml
        .lines()
        .find(content)
        .is_some_and(|line| line.trim_start().starts_with('{'))
    {
        return Err(EditError::refused(
            "the note's frontmatter is one `{…}`; edit the note's text",
        ));
    }
    let at = if has {
        located(yaml, key)?
    } else {
        yaml.len()..yaml.len()
    };
    let old = &yaml[at.clone()];
    let line = match entry {
        Some(entry) if has => format!("{entry}{}{}", comment(old, key)?, eol_of(old)),
        Some(entry) => format!("{entry}{eol}"),
        None => String::new(),
    };
    Ok([&yaml[..at.start], &line, &yaml[at.end..]].concat())
}

/// The one stretch of whole lines in `yaml` that is `key` and its value.
fn located(yaml: &str, key: &str) -> Result<Range<usize>, EditError> {
    let mut entries: Vec<Range<usize>> = Vec::new();
    let mut end = 0;
    for line in yaml.split_inclusive('\n') {
        let start = end;
        end += line.len();
        // Blank lines and comments are between two entries unless more of the first follows them.
        if line.trim().is_empty() || line.starts_with('#') {
            continue;
        }
        let dash = line.strip_prefix('-');
        let goes_on = line.starts_with([' ', '\t', ']', '}'])
            || dash.is_some_and(|rest| rest.starts_with(char::is_whitespace));
        match entries.last_mut() {
            Some(entry) if goes_on => entry.end = end,
            _ => entries.push(start..end),
        }
    }
    entries.retain(|at| {
        // Lines that don't read alone as one property aren't an entry lode can rewrite.
        mapping(&yaml[at.clone()]).is_ok_and(|map| map.len() == 1 && map.contains_key(key))
    });
    match entries.as_slice() {
        [at] => Ok(at.clone()),
        _ => Err(EditError::refused(format!(
            "lode can't tell which lines of the frontmatter are {key:?}; edit the note's text"
        ))),
    }
}

/// The comment on the first line of `entry`, with the space before it. One on a later line has no
/// place in an entry written on one line, so it is refused rather than lost.
fn comment<'t>(entry: &'t str, key: &str) -> Result<&'t str, EditError> {
    let value = mapping(entry)?;
    let mut first = "";
    let mut at = 0;
    for line in entry.split_inclusive('\n') {
        let end = at + line.trim_end().len();
        let hashes = line.match_indices('#').map(|(i, _)| at + i);
        // A `#` starts a comment when the entry reads the same without the rest of its line.
        let found = hashes.filter(|&hash| {
            let before = &entry[..hash];
            let without = || mapping(&[before, &entry[end..]].concat());
            (before.is_empty() || before.ends_with(char::is_whitespace))
                // What doesn't parse without it was no comment.
                && without().is_ok_and(|same| same == value)
        });
        if let Some(hash) = found.min() {
            if at > 0 {
                return Err(EditError::refused(format!(
                    "{key:?} has a comment among its lines, which lode would lose; edit the note's text"
                )));
            }
            first = &entry[entry[..hash].trim_end().len()..end];
        }
        at += line.len();
    }
    Ok(first)
}

/// `text` with `yaml_now` as its frontmatter in place of `yaml`, and without the two `---` when
/// nothing is left between them, unless a `---` in the body would then start one.
fn fenced(text: &str, yaml: &str, body: usize, yaml_now: &str) -> String {
    let start = text.find('\n').map_or(0, |end| end + 1);
    let bom = if text.starts_with('\u{feff}') {
        "\u{feff}"
    } else {
        ""
    };
    let bare = [bom, &text[body..]].concat();
    if yaml_now.trim().is_empty() && parse::frontmatter(&bare).0.is_none() {
        return bare;
    }
    [&text[..start], yaml_now, &text[start + yaml.len()..]].concat()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Rev;
    use crate::write::tests::{rel, workspace};

    /// A change as `op word` or `op key=value`.
    fn change(said: &str) -> PropChange {
        let (op, on) = said.split_once(' ').unwrap();
        let (tag, key) = (on.to_string(), on.to_string());
        match op {
            "+tag" => PropChange::AddTag { tag },
            "-tag" => PropChange::RemoveTag { tag },
            "-prop" => PropChange::RemoveProperty { key },
            _ => {
                let (key, value) = on.split_once('=').unwrap();
                let (key, value) = (key.into(), value.into());
                PropChange::SetProperty { key, value }
            }
        }
    }

    /// Each row is a note, a change to it, and the note it leaves: `Some` of the same text writes
    /// nothing, and `None` is refused. What was written, the undo puts back byte for byte.
    #[test]
    fn a_change_rewrites_its_own_lines_only_and_undo_puts_them_back() {
        let long = "word ".repeat(60) + "end";
        let (set_long, has_long) = (format!("set k={long}"), format!("---\nk: {long}\n---\n"));
        let rows: &[(&str, &str, Option<&str>)] = &[
            // No frontmatter yet, and the last entry taking it away again.
            (
                "# A\n",
                "+tag  #trip ",
                Some("---\ntags: [trip]\n---\n# A\n"),
            ),
            (
                "\u{feff}A\r\n",
                "set k=v",
                Some("\u{feff}---\r\nk: v\r\n---\r\nA\r\n"),
            ),
            (
                "\u{feff}---\r\nk: v\r\n---\r\nA\r\n",
                "-prop k",
                Some("\u{feff}A\r\n"),
            ),
            ("---\ntags: [trip]\n---\n# A\n", "-tag trip", Some("# A\n")),
            (
                "---\n# mine\nk: v\n---\n",
                "-prop k",
                Some("---\n# mine\n---\n"),
            ),
            (
                "---\nk: v\n---\n---\nx: y\n---\n",
                "-prop k",
                Some("---\n---\n---\nx: y\n---\n"),
            ),
            ("---\n---\n", "+tag a", Some("---\ntags: [a]\n---\n")),
            ("# A\n", "-tag a", None),
            ("# A\n", "-prop k", None),
            // Everything around the entry stays, and so does the comment on its line.
            (
                "---\r\n# top\r\nb:   'x'\r\n\r\ntags:\r\n- a\r\n- b\r\n# next\r\n\"k\": |\r\n  1\r\n---\r\n#c",
                "+tag d/e",
                Some(
                    "---\r\n# top\r\nb:   'x'\r\n\r\ntags: [a, b, d/e]\r\n# next\r\n\"k\": |\r\n  1\r\n---\r\n#c",
                ),
            ),
            (
                "---\nk: \"a #b\" # why\nz: 1\n---\n",
                "set k=c",
                Some("---\nk: c # why\nz: 1\n---\n"),
            ),
            (
                "---\ntags: 'a, #b'\n---\n",
                "-tag a",
                Some("---\ntags: [b]\n---\n"),
            ),
            (
                "---\ntags: [2024, \"c++\", a]\n---\n",
                "-tag a",
                Some("---\ntags: [2024, \"c++\"]\n---\n"),
            ),
            (
                "---\nk:\n  - 1\n  - 2\nz: 1\n---\n",
                "-prop k",
                Some("---\nz: 1\n---\n"),
            ),
            (
                "---\ntags: [a]\n---\n#b\n",
                "+tag a",
                Some("---\ntags: [a]\n---\n#b\n"),
            ),
            ("---\nk: 'v'\n---\n", "set k=v", Some("---\nk: 'v'\n---\n")),
            // Written so that it reads back as the same text.
            (
                "---\n---\n",
                "set k=a: b #c",
                Some("---\nk: 'a: b #c'\n---\n"),
            ),
            ("---\nk: 4\n---\n", "set k=5", Some("---\nk: '5'\n---\n")),
            ("", "+tag true", Some("---\ntags: ['true']\n---\n")),
            ("---\n---\n", &set_long, Some(&has_long)),
            // Not a tag, a name or a value lode writes.
            ("", "+tag 42", None),
            ("", "+tag a b", None),
            ("", "set tags=a", None),
            ("", "set a b=c", None),
            ("", "set -a=c", None),
            ("", "set =c", None),
            ("", "set k=a\nb", None),
            ("---\ntags: [a]\n---\n#b\n", "-tag b", None),
            ("---\ntags: [a]\n---\n", "-prop tags", None),
            // Frontmatter lode can't change without losing something.
            ("---\nk: [\n---\n", "+tag a", None),
            ("---\nk: 1\nk: 2\n---\n", "set k=3", None),
            ("---\n- a\n---\n", "+tag b", None),
            ("---\n{k: 1}\n---\n", "set k=2", None),
            ("---\ntags:\n  - a # why\n---\n", "+tag b", None),
            ("---\ntags: [[a]]\n---\n", "+tag b", None),
            ("---\na: &x 1\nb: *x\n---\n", "-prop a", None),
            ("---\na: \"q\nk: v\n  r\"\nk: 1\n---\n", "set k=2", None),
        ];
        let mut ws = workspace("frontmatter", &[("n.md", "")]);
        let (n, file) = (rel("n.md"), ws.root().join("n.md"));
        for (before, said, want) in rows {
            std::fs::write(&file, before).unwrap();
            ws.reload(&n);
            let rev = Rev::of(before.as_bytes());
            let saved = ws.edit_frontmatter(&n, Some(&rev), &change(said));
            let now = std::fs::read_to_string(&file).unwrap();
            assert_eq!(
                now,
                want.unwrap_or(before),
                "{said} in {before:?}: {saved:?}"
            );
            let Some(want) = want else {
                assert!(
                    matches!(saved, Err(EditError::Refused { .. })),
                    "{said} in {before:?}: {saved:?}"
                );
                continue;
            };
            let undo = saved.unwrap().undo;
            assert_eq!(
                undo.files.is_empty(),
                want == before,
                "{said} in {before:?}"
            );
            edit::undo(&mut ws, &undo).unwrap();
            assert_eq!(std::fs::read_to_string(&file).unwrap(), *before);
        }
        let stale = ws.edit_frontmatter(&n, Some(&Rev::of(b"older")), &change("+tag a"));
        assert!(matches!(stale, Err(EditError::Changed { .. })), "{stale:?}");
    }
}
