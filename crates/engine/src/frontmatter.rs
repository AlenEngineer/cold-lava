//! A tag or a property changed in a note's frontmatter, every other byte of the note as it was.
//!
//! `parse` says where the frontmatter is and what a tag is. Here the lines of one entry are found
//! and rewritten, and the new text is read back before anything is written: a change that would
//! touch another entry, or lose something in the one it is about, is refused.

use crate::edit::{self, eol_of};
use crate::model::{EditError, FrontmatterSaved, PropChange, RelPath, Undo};
use crate::parse;
use crate::workspace::Workspace;
use serde_yaml::{Mapping, Value};
use std::collections::BTreeMap;
use std::ops::Range;

const TAGS: &str = "tags";
const LINE_BREAKS: [char; 2] = ['\n', '\r'];

/// Makes `change` to `text`, what the note at `path` holds on disk. The undo has no files when the
/// note says so already, and nothing is written.
pub(crate) fn apply(
    ws: &mut Workspace,
    path: &RelPath,
    text: String,
    change: &PropChange,
) -> Result<FrontmatterSaved, EditError> {
    let (name, new) = edited(path, &text, change)?;
    let files = match new {
        Some(new) => vec![edit::put(ws, path.clone(), Some(text), &new)?],
        None => Vec::new(),
    };
    Ok(FrontmatterSaved {
        path: path.clone(),
        undo: Undo { files },
        name,
    })
}

/// The tag or property `change` is about, as the note has it, and `text` with the change made and
/// read back; `None` when it says so already.
fn edited(
    path: &RelPath,
    text: &str,
    change: &PropChange,
) -> Result<(String, Option<String>), EditError> {
    let (yaml, body) = parse::frontmatter(text);
    let was = mapping(yaml.unwrap_or_default())?;
    let tags = parse::frontmatter_tags(&parse::note(path, text).properties);
    let (name, key, want) = match change {
        PropChange::AddTag { tag } => {
            let tag = tag_name(tag);
            if !parse::is_tag(tag) || !tag.chars().all(parse::is_tag_char) {
                return Err(EditError::refused(format!(
                    "{tag:?} isn't a tag: one is letters, digits, `_`, `-` and `/`, and not only digits"
                )));
            }
            if tags.iter().any(|held| held == tag) {
                return Ok((tag.to_string(), None));
            }
            let mut listed = listed(was.get(TAGS))?;
            listed.push(tag.into());
            (tag, TAGS, Some(in_brackets(listed)?))
        }
        PropChange::RemoveTag { tag } => {
            let tag = tag_name(tag);
            if !tags.iter().any(|held| held == tag) {
                return Err(EditError::refused(format!(
                    "the note's frontmatter has no tag {tag:?}"
                )));
            }
            let mut listed = listed(was.get(TAGS))?;
            listed.retain(|held| held.as_str() != Some(tag));
            let left = (!listed.is_empty()).then(|| in_brackets(listed));
            (tag, TAGS, left.transpose()?)
        }
        PropChange::AddProperty { key, value } | PropChange::SetProperty { key, value } => {
            // A name the note has is taken as it is there, whatever a new one may hold.
            let key = if was.contains_key(key) {
                key
            } else {
                key.trim()
            };
            not_tags(key)?;
            let held = was.get(key);
            match held {
                Some(_) if matches!(change, PropChange::AddProperty { .. }) => {
                    return Err(EditError::refused(format!(
                        "the note already has a property {key:?}; change its value instead"
                    )));
                }
                Some(held) => on_one_line(key, held)?,
                None => settable(key)?,
            }
            if value.contains(LINE_BREAKS) {
                return Err(EditError::refused("a property's value is one line"));
            }
            let want = typed_over(held, value)?;
            // `2.5` and `2.50` are one number written two ways, so its digits are compared too.
            let same = |held: &Value| {
                *held == want.0
                    && (!held.is_number() || number_texts(text).get(key) == Some(&want.1))
            };
            if held.is_some_and(same) {
                return Ok((key.to_string(), None));
            }
            (key, key, Some(want))
        }
        PropChange::RemoveProperty { key } => {
            not_tags(key)?;
            if !was.contains_key(key) {
                return Err(EditError::refused(format!(
                    "the note has no property {key:?}"
                )));
            }
            (key.as_str(), key.as_str(), None)
        }
    };
    let (want, entry) = match want {
        Some((value, written)) => (Some(value), Some(format!("{}: {written}", scalar(key)?))),
        None => (None, None),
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
    Ok((name.to_string(), Some(new)))
}

/// Each number among the properties in the frontmatter of `text`, as it is written there: `2.50`,
/// `+34` or `0o17`. One lode can't rewrite in place is left out: the app opens no field on it, and
/// `edited` never takes what is typed for what the note says already, so `replaced` says why not.
pub(crate) fn number_texts(text: &str) -> BTreeMap<String, String> {
    let yaml = parse::frontmatter(text).0.unwrap_or_default();
    // Frontmatter that doesn't read as properties has none that is a number.
    let held = mapping(yaml).unwrap_or_default();
    // Reading each entry alone is the slow part, and only a number needs it.
    if !held.values().any(Value::is_number) {
        return BTreeMap::new();
    }
    let mut texts = BTreeMap::new();
    for (at, read) in entries(yaml) {
        let Some(key) = read.keys().next().and_then(Value::as_str) else {
            continue;
        };
        let number = held.get(key).filter(|held| held.is_number());
        let digits = number.and_then(|held| number_text(&yaml[at], key, &read, held));
        // Two entries that read as one key are none `located` can tell apart.
        texts
            .entry(key.to_string())
            .and_modify(|digits| *digits = None)
            .or_insert(digits.map(str::to_string));
    }
    let numbers = texts
        .into_iter()
        .filter_map(|(key, digits)| Some((key, digits?)));
    numbers.collect()
}

/// The number `held` as `entry`, which reads as `read`, writes it for `key`.
fn number_text<'t>(entry: &'t str, key: &str, read: &Mapping, held: &Value) -> Option<&'t str> {
    let entry = entry.trim_end();
    // Why lode can't rewrite the entry is told when a change to it is refused.
    let said = entry.strip_suffix(comment(entry, key, read).ok()?);
    let word = said.unwrap_or(entry).split_whitespace().last()?;
    // A number a YAML tag makes of text isn't written as the number it is.
    (serde_yaml::from_str::<Value>(word).ok()? == *held).then_some(word)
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

/// A typed tag without its `#` and the spaces around it.
fn tag_name(typed: &str) -> &str {
    typed.trim().trim_start_matches('#')
}

fn not_tags(key: &str) -> Result<(), EditError> {
    if key == TAGS {
        return Err(EditError::refused(
            "`tags` is changed by adding or removing a tag",
        ));
    }
    Ok(())
}

/// Refuses a new property the name `key` when lode doesn't write it.
fn settable(key: &str) -> Result<(), EditError> {
    let inside = |c: char| c.is_whitespace() || c.is_control() || matches!(c, ':' | '#');
    if key.is_empty()
        || key.contains(inside)
        || key.starts_with(|c| "-?[]{},&*!|>'\"%@`".contains(c))
    {
        return Err(EditError::refused(format!(
            "{key:?} can't be a property's name: one has no spaces, `:` or `#`, and starts with no punctuation YAML reads"
        )));
    }
    Ok(())
}

/// Refuses to set `key` over a value that one line of text would lose something of.
fn on_one_line(key: &str, held: &Value) -> Result<(), EditError> {
    let holds = match held {
        Value::Sequence(_) => "a list",
        Value::Mapping(_) => "properties of its own",
        Value::Tagged(_) => "a value with a YAML tag",
        Value::String(text) if text.contains(LINE_BREAKS) => "more than one line",
        Value::Null | Value::Bool(_) | Value::Number(_) | Value::String(_) => return Ok(()),
    };
    Err(EditError::refused(format!(
        "{key:?} holds {holds}, which setting it would lose; edit the note's text"
    )))
}

/// What `typed` is over the value `held`, and that as YAML: a number over a number and true or
/// false over either stay one, the number with the digits typed. Anything else is text.
fn typed_over(held: Option<&Value>, typed: &str) -> Result<(Value, String), EditError> {
    let word = typed.trim();
    // Without spaces it holds no comment or YAML tag. What YAML can't read is text.
    let plain = (!word.contains(char::is_whitespace))
        .then(|| serde_yaml::from_str(word).ok())
        .flatten();
    match (held, plain) {
        (Some(Value::Bool(_)), Some(Value::Bool(on))) => Ok((on.into(), on.to_string())),
        (Some(Value::Number(_)), Some(Value::Number(n))) if n.is_finite() => {
            Ok((Value::Number(n), word.to_string()))
        }
        _ => Ok((typed.into(), scalar(typed)?)),
    }
}

/// `values` as a list, and that as YAML on one line.
fn in_brackets(values: Vec<Value>) -> Result<(Value, String), EditError> {
    let one = |value: &Value| match value.as_str() {
        // Between brackets a comma or a bracket would end a word YAML leaves unquoted elsewhere.
        Some(name) if !name.chars().all(parse::is_tag_char) => {
            Ok(serde_json::Value::from(name).to_string())
        }
        _ => scalar(value),
    };
    let written: Result<Vec<String>, EditError> = values.iter().map(one).collect();
    let written = format!("[{}]", written?.join(", "));
    Ok((Value::Sequence(values), written))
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
    let (at, read) = if has {
        located(yaml, key)?
    } else {
        (yaml.len()..yaml.len(), Mapping::new())
    };
    let old = &yaml[at.clone()];
    let line = match entry {
        Some(entry) if has => format!("{entry}{}{}", comment(old, key, &read)?, eol_of(old)),
        Some(entry) => format!("{entry}{eol}"),
        None => String::new(),
    };
    Ok([&yaml[..at.start], &line, &yaml[at.end..]].concat())
}

/// Each stretch of whole lines in `yaml` that is one property and its value, and what it reads as.
fn entries(yaml: &str) -> Vec<(Range<usize>, Mapping)> {
    let mut stretches: Vec<Range<usize>> = Vec::new();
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
        match stretches.last_mut() {
            Some(entry) if goes_on => entry.end = end,
            _ => stretches.push(start..end),
        }
    }
    let read = |at: Range<usize>| {
        // Lines that don't read alone as one property aren't an entry lode can rewrite.
        let read = mapping(&yaml[at.clone()]).ok()?;
        (read.len() == 1).then_some((at, read))
    };
    stretches.into_iter().filter_map(read).collect()
}

/// The one entry of `yaml` that is `key`, and what it reads as.
fn located(yaml: &str, key: &str) -> Result<(Range<usize>, Mapping), EditError> {
    let mut found = entries(yaml);
    found.retain(|(_, read)| read.contains_key(key));
    match (found.pop(), found.is_empty()) {
        (Some(entry), true) => Ok(entry),
        _ => Err(EditError::refused(format!(
            "lode can't tell which lines of the frontmatter are {key:?}; edit the note's text"
        ))),
    }
}

/// The comment on the first line of `entry`, which reads as `read`, with the space before it. One on
/// a later line has no place in an entry written on one line, so it is refused rather than lost.
fn comment<'t>(entry: &'t str, key: &str, read: &Mapping) -> Result<&'t str, EditError> {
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
                && without().is_ok_and(|same| same == *read)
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
    use serde_json::json;

    /// A change as `op word` or `op key=value`, read from the JSON the app sends.
    fn change(said: &str) -> PropChange {
        let (op, on) = said.split_once(' ').unwrap();
        let (key, value) = on.split_once('=').unwrap_or((on, ""));
        let sent = match op {
            "add-tag" | "remove-tag" => json!({"op": op, "tag": on}),
            "remove-property" => json!({"op": op, "key": on}),
            _ => json!({"op": op, "key": key, "value": value}),
        };
        serde_json::from_value(sent).unwrap()
    }

    /// Each row is a note, a change to it, and the note it leaves: `Some` of the same text writes
    /// nothing, and `None` is refused. What was written, the undo puts back byte for byte.
    #[test]
    fn a_change_rewrites_its_own_lines_only_and_undo_puts_them_back() {
        let long = "word ".repeat(60) + "end";
        let (set_long, has_long) = (
            format!("set-property k={long}"),
            format!("---\nk: {long}\n---\n"),
        );
        let rows: &[(&str, &str, Option<&str>)] = &[
            // No frontmatter yet, and the last entry taking it away again.
            (
                "# A\n",
                "add-tag  #trip ",
                Some("---\ntags: [trip]\n---\n# A\n"),
            ),
            (
                "\u{feff}A\r\n",
                "set-property k=v",
                Some("\u{feff}---\r\nk: v\r\n---\r\nA\r\n"),
            ),
            (
                "\u{feff}---\r\nk: v\r\n---\r\nA\r\n",
                "remove-property k",
                Some("\u{feff}A\r\n"),
            ),
            (
                "---\ntags: [trip]\n---\n# A\n",
                "remove-tag trip",
                Some("# A\n"),
            ),
            (
                "---\n# mine\nk: v\n---\n",
                "remove-property k",
                Some("---\n# mine\n---\n"),
            ),
            (
                "---\nk: v\n---\n---\nx: y\n---\n",
                "remove-property k",
                Some("---\n---\n---\nx: y\n---\n"),
            ),
            ("---\n---\n", "add-tag a", Some("---\ntags: [a]\n---\n")),
            ("# A\n", "remove-tag a", None),
            ("# A\n", "remove-property k", None),
            // Everything around the entry stays, and so does the comment on its line.
            (
                "---\r\n# top\r\nb:   'x'\r\n\r\ntags:\r\n- a\r\n- b\r\n# next\r\n\"k\": |\r\n  1\r\n---\r\n#c",
                "add-tag d/e",
                Some(
                    "---\r\n# top\r\nb:   'x'\r\n\r\ntags: [a, b, d/e]\r\n# next\r\n\"k\": |\r\n  1\r\n---\r\n#c",
                ),
            ),
            (
                "---\nk: \"a #b\" # why\nz: 1\n---\n",
                "set-property k=c",
                Some("---\nk: c # why\nz: 1\n---\n"),
            ),
            (
                "---\ntags: 'a, #b'\n---\n",
                "remove-tag a",
                Some("---\ntags: [b]\n---\n"),
            ),
            (
                "---\ntags: [2024, \"c++\", a]\n---\n",
                "remove-tag a",
                Some("---\ntags: [2024, \"c++\"]\n---\n"),
            ),
            (
                "---\nk:\n  - 1\n  - 2\nz: 1\n---\n",
                "remove-property k",
                Some("---\nz: 1\n---\n"),
            ),
            (
                "---\ntags: [a]\n---\n#b\n",
                "add-tag a",
                Some("---\ntags: [a]\n---\n#b\n"),
            ),
            (
                "---\nk: 'v'\n---\n",
                "set-property k=v",
                Some("---\nk: 'v'\n---\n"),
            ),
            // Written so that it reads back as the same text.
            (
                "---\n---\n",
                "set-property k=a: b #c",
                Some("---\nk: 'a: b #c'\n---\n"),
            ),
            // A number or true or false stays one while what is typed over it is; else it is text.
            (
                "---\nk: 4\n---\n",
                "set-property k=5",
                Some("---\nk: 5\n---\n"),
            ),
            (
                "---\nk: 4\n---\n",
                "set-property k=2.50",
                Some("---\nk: 2.50\n---\n"),
            ),
            // The same number in other digits is a change; in the same digits it is none.
            (
                "---\nk: 2.5 # usd\n---\n",
                "set-property k=2.50",
                Some("---\nk: 2.50 # usd\n---\n"),
            ),
            (
                "---\nk: 2.50 # usd\n---\n",
                "set-property k=2.50",
                Some("---\nk: 2.50 # usd\n---\n"),
            ),
            // Nor is one lode can't rewrite in place taken for the same number.
            ("---\nk: 2.50\n  # why\n---\n", "set-property k=2.5", None),
            (
                "---\nk: 4\n---\n",
                "set-property k=five",
                Some("---\nk: five\n---\n"),
            ),
            (
                "---\nk: 4\n---\n",
                "set-property k=.inf",
                Some("---\nk: '.inf'\n---\n"),
            ),
            (
                "---\nk: 4\n---\n",
                "set-property k=5 #c",
                Some("---\nk: '5 #c'\n---\n"),
            ),
            (
                "---\nk: true\n---\n",
                "set-property k=false",
                Some("---\nk: false\n---\n"),
            ),
            (
                "---\nk: v\n---\n",
                "set-property k=5",
                Some("---\nk: '5'\n---\n"),
            ),
            ("", "add-property  k =5", Some("---\nk: '5'\n---\n")),
            // A name the note has can be one lode wouldn't give.
            (
                "---\nstart date: 2026-12-01\n---\n",
                "set-property start date=2026-12-02",
                Some("---\nstart date: 2026-12-02\n---\n"),
            ),
            ("", "add-tag true", Some("---\ntags: ['true']\n---\n")),
            ("---\n---\n", &set_long, Some(&has_long)),
            // Not a tag, a name or a value lode writes.
            ("", "add-tag 42", None),
            ("", "add-tag a b", None),
            ("", "set-property tags=a", None),
            ("", "set-property a b=c", None),
            ("", "set-property -a=c", None),
            ("", "set-property =c", None),
            ("", "set-property k=a\nb", None),
            ("---\ntags: [a]\n---\n#b\n", "remove-tag b", None),
            ("---\ntags: [a]\n---\n", "remove-property tags", None),
            ("---\nk: v\n---\n", "add-property  k =w", None),
            // A value one line of text would lose something of.
            ("---\nk: [a]\n---\n", "set-property k=b", None),
            ("---\nk: {a: 1}\n---\n", "set-property k=b", None),
            ("---\nk: !x a\n---\n", "set-property k=b", None),
            ("---\nk: |\n  a\n  b\n---\n", "set-property k=b", None),
            // Frontmatter lode can't change without losing something.
            ("---\nk: [\n---\n", "add-tag a", None),
            ("---\nk: 1\nk: 2\n---\n", "set-property k=3", None),
            ("---\n- a\n---\n", "add-tag b", None),
            ("---\n{k: 1}\n---\n", "set-property k=2", None),
            ("---\ntags:\n  - a # why\n---\n", "add-tag b", None),
            ("---\ntags: [[a]]\n---\n", "add-tag b", None),
            ("---\na: &x 1\nb: *x\n---\n", "remove-property a", None),
            (
                "---\na: \"q\nk: v\n  r\"\nk: 1\n---\n",
                "set-property k=2",
                None,
            ),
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
        let stale = ws.edit_frontmatter(&n, Some(&Rev::of(b"older")), &change("add-tag a"));
        assert!(matches!(stale, Err(EditError::Changed { .. })), "{stale:?}");
    }

    /// Each row is one entry of a frontmatter, and the digits given for its `k`.
    #[test]
    fn a_number_is_given_as_the_note_writes_it() {
        for (entry, want) in [
            ("k: 2.50", Some("2.50")),
            ("k: +34600123456  ", Some("+34600123456")),
            ("\"k\":   0o17 # not 15", Some("0o17")),
            ("k: 1234567890123456789\r", Some("1234567890123456789")),
            ("k: # why\n  1.10", Some("1.10")),
            ("k: '2.50'", None),
            ("k: [2.50]", None),
            ("k: !!int '4'", None),
            ("k: 2.50\n  # a later line", None),
            ("k: 2.50\nk: 2.5", None),
            ("j: &x 1\nk: *x", None),
        ] {
            let texts = number_texts(&format!("---\na: x # 1\n{entry}\nz: 3\n---\nk: 9\n"));
            assert_eq!(texts.get("k").map(String::as_str), want, "{entry:?}");
        }
    }
}
