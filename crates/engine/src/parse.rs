//! A note's text read into a `Note`: frontmatter, tags, links, items with their ids and revs.
//!
//! One walk over pulldown-cmark's events finds where each item's lines and words are, the
//! links and the inline tags. Then each item's words are read (checkbox, block id, fields)
//! and the item is keyed.

use crate::fields;
use crate::model::{Item, ItemId, ItemKind, Link, LinkForm, Note, RelPath, Rev, Settings, Slot};
use crate::render::image_type;
use pulldown_cmark::{Event, LinkType, Options, Parser, Tag};
use regex::Regex;
use serde_json::Value;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::ops::Range;
use std::sync::LazyLock;

/// Pure: the same path, text and settings always give the same note. Links come back
/// unresolved.
pub fn note(path: &RelPath, text: &str, settings: &Settings) -> Note {
    read(path, text, settings).0
}

/// Where an item is written in its note, for an edit that rewrites its words or moves its lines,
/// and for `render` to mark a task's fields.
pub(crate) struct Layout {
    /// The note's bytes from the item's first word (a task's checkbox) to the end of its last.
    pub words: Range<usize>,
    /// The words as written, a space for each line break between them.
    pub written: String,
    /// Where the words after the checkbox start in `written`; 0 when there is none.
    pub after_checkbox: usize,
    /// Each field and the block id in `written`, in the order written.
    pub kept: Vec<Range<usize>>,
    /// Each field's name and where the note's text holds it, in the order written; one written
    /// across a line break is left out.
    pub fields: Vec<Placed>,
    /// The line after the item and everything nested in it, blank lines at its end left out.
    pub end: u32,
}

/// A field's name and where it is written.
pub(crate) type Placed = (String, Range<usize>);

/// `note`, with the layout of each of its items, in the order of `Note::items`.
pub(crate) fn read(path: &RelPath, text: &str, settings: &Settings) -> (Note, Vec<Layout>) {
    let (yaml, _) = frontmatter(text);
    let properties = yaml.map(properties).unwrap_or_default();
    let lines = Lines::new(text);
    let walk = Walk::over(text, &lines);
    // Frontmatter `tags` is a list of names or one string of them, split at commas and spaces.
    let listed = strings(properties.get("tags")).into_iter();
    let listed = listed.flat_map(|s| s.split(|c: char| c == ',' || c.is_whitespace()));
    let mut tags = Vec::new();
    for name in listed.map(|name| name.trim_start_matches('#')) {
        if is_tag(name) {
            push_new(&mut tags, name.to_string());
        }
    }
    for name in walk.tags {
        push_new(&mut tags, name);
    }
    let aliases = strings(properties.get("aliases"))
        .into_iter()
        .map(str::trim);
    let aliases = aliases
        .filter(|a| !a.is_empty())
        .map(String::from)
        .collect();
    let (items, layout) = items(path, &lines, walk.found, settings);
    let note = Note {
        path: path.clone(),
        rev: Rev::of(text.as_bytes()),
        title: path.stem().to_string(),
        items,
        links: walk.links,
        properties,
        tags,
        aliases,
    };
    (note, layout)
}

/// How notes are read as Markdown. `render` reads them the same way, so that both find the
/// same items, links and tags.
const OPTIONS: Options = Options::ENABLE_WIKILINKS
    .union(Options::ENABLE_TASKLISTS)
    .union(Options::ENABLE_TABLES)
    .union(Options::ENABLE_STRIKETHROUGH)
    .union(Options::ENABLE_MATH);

/// The Markdown events of a note's body (after its frontmatter), each with where it is in the
/// whole text.
pub(crate) fn events(text: &str) -> impl Iterator<Item = (Event<'_>, Range<usize>)> {
    let (_, body) = frontmatter(text);
    let parser = Parser::new_ext(&text[body..], OPTIONS).into_offset_iter();
    parser.map(move |(event, at)| (event, at.start + body..at.end + body))
}

/// Where each line starts, so that a byte offset gives its 0-based line. A line ends at `\n`;
/// a `\r` before it is part of the ending.
pub(crate) struct Lines<'t> {
    text: &'t str,
    starts: Vec<usize>,
}

impl<'t> Lines<'t> {
    pub(crate) fn new(text: &'t str) -> Self {
        let ends = text.match_indices('\n').map(|(i, _)| i + 1);
        Lines {
            text,
            starts: std::iter::once(0).chain(ends).collect(),
        }
    }

    pub(crate) fn of(&self, at: usize) -> u32 {
        (self.starts.partition_point(|&start| start <= at) - 1) as u32
    }

    /// The lines as written, without the last one's ending.
    fn text(&self, lines: Range<u32>) -> &'t str {
        let start = self.starts[lines.start as usize];
        let end = (self.starts.get(lines.end as usize)).map_or(self.text.len(), |next| next - 1);
        let text = &self.text[start..end.max(start)];
        text.strip_suffix('\r').unwrap_or(text)
    }

    /// Nothing but whitespace and a quote's `>`.
    fn blank(&self, line: u32) -> bool {
        self.text(line..line + 1)
            .chars()
            .all(|c| c.is_whitespace() || c == '>')
    }
}

/// The YAML between a first line `---` and the next line `---`, and where the body starts.
/// pulldown-cmark's metadata blocks would also take a `---` pair further down, which in a
/// note is two rules around a section.
fn frontmatter(text: &str) -> (Option<&str>, usize) {
    let start = if text.starts_with('\u{feff}') {
        '\u{feff}'.len_utf8()
    } else {
        0
    };
    let mut lines = text[start..].split_inclusive('\n');
    let Some(first) = lines.next().filter(|line| line.trim_end() == "---") else {
        return (None, start);
    };
    let yaml = start + first.len();
    let mut at = yaml;
    for line in lines {
        if line.trim_end() == "---" {
            return (Some(&text[yaml..at]), at + line.len());
        }
        at += line.len();
    }
    (None, start)
}

/// The frontmatter's entries that have a string key and a value JSON can hold.
fn properties(yaml: &str) -> BTreeMap<String, Value> {
    let Ok(serde_yaml::Value::Mapping(map)) = serde_yaml::from_str::<serde_yaml::Value>(yaml)
    else {
        return BTreeMap::new();
    };
    let entry = |(key, value): (serde_yaml::Value, serde_yaml::Value)| {
        Some((key.as_str()?.to_string(), serde_json::to_value(value).ok()?))
    };
    map.into_iter().filter_map(entry).collect()
}

fn strings(value: Option<&Value>) -> Vec<&str> {
    match value {
        Some(Value::String(s)) => vec![s.as_str()],
        Some(Value::Array(values)) => values.iter().filter_map(Value::as_str).collect(),
        _ => Vec::new(),
    }
}

/// `#42` is no tag: a name needs a character that isn't a digit.
fn is_tag(name: &str) -> bool {
    !name.is_empty() && !name.chars().all(|c| c.is_ascii_digit())
}

fn is_tag_char(c: char) -> bool {
    c.is_alphanumeric() || matches!(c, '_' | '-' | '/')
}

fn push_new(list: &mut Vec<String>, s: String) {
    if !list.contains(&s) {
        list.push(s);
    }
}

/// One pass over pulldown-cmark's events: where each item's lines and words are, the links,
/// and the inline tags.
struct Walk<'t> {
    src: &'t str,
    lines: &'t Lines<'t>,
    found: Vec<Found>,
    links: Vec<Link>,
    tags: Vec<String>,
    frames: Vec<Frame>,
    /// The open headings, outermost first: those a new heading may be under.
    headings: Vec<usize>,
    section: Option<usize>,
    /// Inside `%% … %%`.
    comment: bool,
    /// Text not yet searched for tags and `%%`, and the item whose words it is. pulldown-cmark
    /// cuts text at `_`, `[` and entities, so each stretch of it is searched whole.
    pending: Option<(Range<usize>, Option<usize>)>,
}

/// An item as the walk found it, before its words are read.
struct Found {
    /// Headings only.
    level: Option<u8>,
    line: u32,
    /// Exclusive: where its first nested list starts, else where it ends.
    end_line: Option<u32>,
    /// Exclusive: where it ends, with everything nested in it.
    last: u32,
    words: Words,
    tags: Vec<String>,
    parent: Option<usize>,
    section: Option<usize>,
    /// Headings only: the heading it is under.
    up: Option<usize>,
}

/// Where an item's words are written: a stretch of the source per line, and the code, math
/// and HTML among them, in which nothing is read.
#[derive(Default)]
struct Words {
    lines: Vec<Range<usize>>,
    hidden: Vec<Range<usize>>,
    /// A line break was read: the next word starts a line.
    broken: bool,
    /// The item's first paragraph ended, or a block started in it.
    done: bool,
}

#[derive(Clone, Copy)]
enum Frame {
    /// A list item or a heading; `None` when it starts in a comment, and then all in it is out.
    Item(Option<usize>),
    /// A list item's first paragraph, whose words are the item's.
    FirstParagraph(usize),
    /// A link or an image, with the link whose display its text is.
    Link(Option<usize>),
    /// Emphasis and the like: its text belongs where the frame is.
    Inline,
    Code,
    /// Any other block: its text is no item's words.
    Block,
}

impl<'t> Walk<'t> {
    fn over(src: &'t str, lines: &'t Lines<'t>) -> Self {
        let mut walk = Walk {
            src,
            lines,
            found: Vec::new(),
            links: Vec::new(),
            tags: Vec::new(),
            frames: Vec::new(),
            headings: Vec::new(),
            section: None,
            comment: false,
            pending: None,
        };
        for (event, at) in events(src) {
            if !matches!(event, Event::Text(_)) {
                walk.flush();
            }
            match event {
                Event::Start(tag) => walk.start(tag, at),
                Event::End(_) => walk.end(at),
                Event::Text(text) => walk.text(&text, at),
                Event::Code(_) | Event::InlineMath(_) | Event::DisplayMath(_) => walk.hidden(at),
                Event::InlineHtml(_) => walk.hidden(at),
                Event::TaskListMarker(_) | Event::FootnoteReference(_) => walk.word(at),
                Event::SoftBreak | Event::HardBreak => walk.line_break(),
                Event::Html(_) | Event::Rule => {}
            }
        }
        walk.flush();
        walk
    }

    fn start(&mut self, tag: Tag, at: Range<usize>) {
        // pulldown-cmark starts a list or a list item indented with a tab at the line break
        // before it.
        let at = match tag {
            Tag::Item | Tag::List(_) if self.src[at.start..].starts_with('\n') => {
                at.start + 1..at.end
            }
            _ => at,
        };
        let frame = match tag {
            Tag::Heading { level, .. } => self.open(Some(level as u8), at.start),
            Tag::Item => self.open(None, at.start),
            Tag::Paragraph => match self.frames.last() {
                Some(&Frame::Item(Some(i))) if !self.found[i].words.done => {
                    Frame::FirstParagraph(i)
                }
                _ => self.block(),
            },
            Tag::List(_) => {
                if let Some(&Frame::Item(Some(i))) = self.frames.last() {
                    let line = self.lines.of(at.start);
                    self.found[i].end_line.get_or_insert(line);
                }
                self.block()
            }
            Tag::CodeBlock(_) => {
                self.block();
                Frame::Code
            }
            Tag::Link {
                link_type,
                dest_url,
                ..
            } => {
                self.word(at.start..at.start);
                Frame::Link(self.link(link_type, &dest_url, false, at.start))
            }
            Tag::Image {
                link_type,
                dest_url,
                ..
            } => {
                self.word(at.start..at.start);
                Frame::Link(self.link(link_type, &dest_url, true, at.start))
            }
            Tag::Emphasis
            | Tag::Strong
            | Tag::Strikethrough
            | Tag::Superscript
            | Tag::Subscript => {
                self.word(at.start..at.start);
                Frame::Inline
            }
            _ => self.block(),
        };
        self.frames.push(frame);
    }

    fn end(&mut self, at: Range<usize>) {
        match self.frames.pop() {
            Some(Frame::Item(Some(i))) => {
                let line = self.lines.of(at.end.saturating_sub(1).max(at.start)) + 1;
                let found = &mut self.found[i];
                found.words.done = true;
                found.end_line.get_or_insert(line);
                found.last = line;
            }
            Some(Frame::FirstParagraph(i)) => self.found[i].words.done = true,
            Some(Frame::Link(shown)) => {
                if let Some(k) = shown {
                    unsize(&mut self.links[k]);
                }
                self.word(at.end..at.end);
            }
            Some(Frame::Inline) => self.word(at.end..at.end),
            _ => {}
        }
    }

    fn open(&mut self, level: Option<u8>, at: usize) -> Frame {
        if self.comment || self.frames.iter().any(|f| matches!(f, Frame::Item(None))) {
            return Frame::Item(None);
        }
        let parent = self.frames.iter().rev().find_map(|f| match f {
            Frame::Item(i) => *i,
            _ => None,
        });
        let mut up = None;
        if let Some(level) = level {
            while let Some(&h) = self.headings.last()
                && self.found[h].level >= Some(level)
            {
                self.headings.pop();
            }
            up = self.headings.last().copied();
        }
        let i = self.found.len();
        self.found.push(Found {
            level,
            line: self.lines.of(at),
            end_line: None,
            last: 0,
            words: Words::default(),
            tags: Vec::new(),
            parent,
            section: self.section,
            up,
        });
        if level.is_some() {
            self.headings.push(i);
            self.section = Some(i);
        }
        Frame::Item(Some(i))
    }

    /// A block starts: the words of the item it is in end before it.
    fn block(&mut self) -> Frame {
        if let Some(&Frame::Item(Some(i))) = self.frames.last() {
            self.found[i].words.done = true;
        }
        Frame::Block
    }

    fn text(&mut self, text: &str, at: Range<usize>) {
        self.word(at.clone());
        match self
            .frames
            .iter()
            .rev()
            .find(|f| !matches!(f, Frame::Inline))
            .copied()
        {
            Some(Frame::Code) => {}
            Some(Frame::Link(shown)) => {
                if let Some(k) = shown {
                    self.links[k]
                        .display
                        .get_or_insert_with(String::new)
                        .push_str(text);
                }
            }
            _ => {
                let owner = self.owner();
                match &mut self.pending {
                    Some((pending, _)) if pending.end == at.start => pending.end = at.end,
                    _ => {
                        self.flush();
                        self.pending = Some((at, owner));
                    }
                }
            }
        }
    }

    /// The item whose words the text here belongs to, while they are still being read.
    fn owner(&self) -> Option<usize> {
        let frames = self.frames.iter().rev();
        match frames
            .copied()
            .find(|f| !matches!(f, Frame::Inline | Frame::Link(_)))?
        {
            Frame::Item(Some(i)) | Frame::FirstParagraph(i) if !self.found[i].words.done => Some(i),
            _ => None,
        }
    }

    fn word(&mut self, at: Range<usize>) {
        if let Some(i) = self.owner() {
            let words = &mut self.found[i].words;
            match words.lines.last_mut() {
                Some(line) if !words.broken => line.end = line.end.max(at.end),
                _ => words.lines.push(at),
            }
            words.broken = false;
        }
    }

    /// Code, math or HTML: a word in which nothing is read.
    fn hidden(&mut self, at: Range<usize>) {
        if let Some(i) = self.owner() {
            self.found[i].words.hidden.push(at.clone());
        }
        self.word(at);
    }

    fn line_break(&mut self) {
        if let Some(i) = self.owner() {
            self.found[i].words.broken = true;
        }
    }

    /// Records a link or an image starting at `at`, unless it is in a comment or leads out of
    /// the workspace. Returns the link whose display is the text inside it.
    fn link(&mut self, link_type: LinkType, dest: &str, embed: bool, at: usize) -> Option<usize> {
        if self.comment {
            return None;
        }
        let (link, shown) = as_link(link_type, dest, embed)?;
        self.links.push(Link {
            line: self.lines.of(at),
            ..link
        });
        shown.then_some(self.links.len() - 1)
    }

    /// Reads the tags in the pending text.
    fn flush(&mut self) {
        let Some((at, owner)) = self.pending.take() else {
            return;
        };
        for tag in tags(self.src, at, &mut self.comment) {
            let name = self.src[tag.start + 1..tag.end].to_string();
            if let Some(owner) = owner {
                push_new(&mut self.found[owner].tags, name.clone());
            }
            self.tags.push(name);
        }
    }
}

/// An embedded image's text after its last `|`, when it is a number or `NxM`, is its size, not
/// its display.
fn unsize(link: &mut Link) {
    let image = RelPath::new(link.target.as_str()).is_ok_and(|path| image_type(&path).is_some());
    if !link.embed || !image {
        return;
    }
    if let Some(display) = &link.display
        && let (text, Some(_)) = sized(display)
    {
        link.display = (!text.is_empty()).then(|| text.to_string());
    }
}

/// A link or an image to `dest` as a `Link` (on line 0, unresolved, with no display yet), and
/// whether the text inside it is its display. `None` when it leads out of the workspace or
/// nowhere.
pub(crate) fn as_link(link_type: LinkType, dest: &str, embed: bool) -> Option<(Link, bool)> {
    let (form, dest, shown) = match link_type {
        // In a table `|` is written `\|`, and pulldown-cmark leaves the `\` on the target.
        LinkType::WikiLink { has_pothole } => (
            LinkForm::Wiki,
            dest.strip_suffix('\\').unwrap_or(dest),
            has_pothole,
        ),
        LinkType::Autolink | LinkType::Email => return None,
        _ if has_scheme(dest) => return None,
        _ => (LinkForm::Markdown, dest, true),
    };
    let read = |part: &str| match form {
        LinkForm::Wiki => part.to_string(),
        LinkForm::Markdown => percent_decoded(part),
    };
    let (target, subpath) = dest
        .split_once('#')
        .map_or((dest, None), |(t, s)| (t, Some(s)));
    let subpath = subpath.filter(|s| !s.is_empty()).map(read);
    if target.is_empty() && subpath.is_none() {
        return None;
    }
    let link = Link {
        target: read(target),
        subpath,
        display: None,
        embed,
        form,
        line: 0,
        resolved: None,
    };
    Some((link, shown))
}

/// An image's text and Obsidian's size for it, written after its last `|`: `300` wide or
/// `300x200`.
pub(crate) fn sized(alt: &str) -> (&str, Option<(&str, Option<&str>)>) {
    let (text, size) = alt.rsplit_once('|').unwrap_or(("", alt));
    let (width, height) = size
        .split_once('x')
        .map_or((size, None), |(w, h)| (w, Some(h)));
    let number = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit());
    if number(width) && height.is_none_or(number) {
        (text, Some((width, height)))
    } else {
        (alt, None)
    }
}

/// Where the tags in `src[at]` are written, each `#name`, outside `%%` comments. `comment` says
/// whether a comment is open where `at` starts, and is left saying whether one is where it
/// ends.
pub(crate) fn tags(src: &str, at: Range<usize>, comment: &mut bool) -> Vec<Range<usize>> {
    let mut found = Vec::new();
    let mut from = at.start;
    for (i, _) in src[at.clone()].match_indices("%%") {
        if !*comment {
            found.extend(tags_in(src, from..at.start + i));
        }
        *comment = !*comment;
        from = at.start + i + 2;
    }
    if !*comment {
        found.extend(tags_in(src, from..at.end));
    }
    found
}

/// `#name`, not after a word character or a `\`, and not in a URL.
fn tags_in(src: &str, at: Range<usize>) -> impl Iterator<Item = Range<usize>> {
    let text = &src[at.clone()];
    let urls: Vec<Range<usize>> = URL.find_iter(text).map(|m| m.range()).collect();
    text.match_indices('#').filter_map(move |(i, _)| {
        let before = src[..at.start + i].chars().next_back();
        let joined = before.is_some_and(|c| c.is_alphanumeric() || c == '_' || c == '\\');
        if joined || urls.iter().any(|url| url.contains(&i)) {
            return None;
        }
        let name = &text[i + 1..];
        let name = &name[..name.find(|c: char| !is_tag_char(c)).unwrap_or(name.len())];
        let start = at.start + i;
        is_tag(name).then(|| start..start + 1 + name.len())
    })
}

static URL: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"[A-Za-z][A-Za-z0-9+.-]*://\S*").expect("the URL pattern"));

/// `https:`, `mailto:`: a link out of the workspace.
fn has_scheme(dest: &str) -> bool {
    let Some((scheme, _)) = dest.split_once(':') else {
        return false;
    };
    let mut chars = scheme.chars();
    chars.next().is_some_and(|c| c.is_ascii_alphabetic())
        && chars.all(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '.' | '-'))
}

fn percent_decoded(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        let hex = bytes
            .get(i + 1..i + 3)
            .filter(|h| h.iter().all(u8::is_ascii_hexdigit));
        match hex.filter(|_| bytes[i] == b'%') {
            Some(hex) => {
                let digit = |b: u8| (b as char).to_digit(16).unwrap_or(0) as u8;
                out.push(digit(hex[0]) * 16 + digit(hex[1]));
                i += 3;
            }
            None => {
                out.push(bytes[i]);
                i += 1;
            }
        }
    }
    String::from_utf8(out).unwrap_or_else(|_| s.to_string())
}

/// Each found item read, keyed, and given its id and rev, with where it is written.
fn items(
    path: &RelPath,
    lines: &Lines,
    found: Vec<Found>,
    settings: &Settings,
) -> (Vec<Item>, Vec<Layout>) {
    let mut items: Vec<Item> = Vec::with_capacity(found.len());
    let mut layout: Vec<Layout> = Vec::with_capacity(found.len());
    let mut keys: Vec<String> = Vec::with_capacity(found.len());
    // A heading's path: the texts of the headings it is under, then its own.
    let mut paths: Vec<String> = Vec::with_capacity(found.len());
    let mut repeats: HashMap<(ItemKind, String), u32> = HashMap::new();
    let mut taken: HashSet<ItemId> = HashSet::new();
    let filter = settings.global_filter.as_deref();
    for f in found {
        let parts = Parts::of(lines.text, &f.words, f.level.is_none(), filter);
        let kind = match (f.level, parts.task) {
            (Some(_), _) => ItemKind::Heading,
            (None, Some(_)) => ItemKind::Task,
            (None, None) => ItemKind::ListItem,
        };
        let heading_path = match (f.level, f.up) {
            (Some(_), Some(up)) => format!("{}\n{}", paths[up], parts.text),
            (Some(_), None) => parts.text.clone(),
            (None, _) => String::new(),
        };
        let base = match (&parts.block_id, f.level, f.parent) {
            (Some(id), _, _) => format!("^{id}"),
            (None, Some(_), _) => heading_path.clone(),
            (None, None, Some(parent)) => format!("{}\n{}", keys[parent], parts.text),
            (None, None, None) => parts.text.clone(),
        };
        // Items with one key are numbered in file order: the first gets `key`, the next ones
        // `key.1`, `key.2` and so on. A number whose id an item above already has is skipped,
        // so no two items of a note share an id.
        let n = repeats.entry((kind, base.clone())).or_insert(0);
        let (key, id) = loop {
            let key = if *n == 0 {
                base.clone()
            } else {
                format!("{base}.{n}")
            };
            *n += 1;
            let id = ItemId::of(path, kind, &key);
            if taken.insert(id.clone()) {
                break (key, id);
            }
        };
        let mut end_line = f.end_line.unwrap_or(0).max(f.line + 1);
        while end_line > f.line + 1 && lines.blank(end_line - 1) {
            end_line -= 1;
        }
        let mut last = f.last.max(end_line);
        while last > end_line && lines.blank(last - 1) {
            last -= 1;
        }
        let words = match (f.words.lines.first(), f.words.lines.last()) {
            (Some(first), Some(end)) => first.start..end.end,
            _ => {
                let start = lines.starts[f.line as usize];
                let end = start + lines.text(f.line..f.line + 1).len();
                end..end
            }
        };
        layout.push(Layout {
            words,
            written: parts.written,
            after_checkbox: parts.after_checkbox,
            kept: parts.kept,
            fields: (parts.fields_at.into_iter())
                .filter_map(|(name, at)| Some((name, in_text(&f.words.lines, &at)?)))
                .collect(),
            end: last,
        });
        let parent = f.parent.map(|p| items[p].id.clone());
        let section = f.section.map(|s| items[s].id.clone());
        let (times, slot) = times(
            parts.fields.get(fields::TIME),
            parts.fields.get(fields::NEXT),
        );
        items.push(Item {
            id,
            rev: Rev::of(lines.text(f.line..end_line).as_bytes()),
            kind,
            path: path.clone(),
            line: f.line,
            end_line,
            text: parts.text,
            level: f.level,
            status: parts.task,
            done: parts
                .task
                .map(|c| settings.status(c).is_some_and(|s| s.done)),
            state: (parts.task).map(|c| {
                let unknown = crate::model::StatusKind::Todo;
                settings.status(c).map_or(unknown, |s| s.kind)
            }),
            day: parts.task.and(
                (parts.fields.get("scheduled"))
                    .or(parts.fields.get("due"))
                    .cloned(),
            ),
            times,
            slot,
            when: None,
            blocked: false,
            fields: parts.fields,
            tags: f.tags,
            block_id: parts.block_id,
            parent,
            section,
        });
        if let Some(item) = items.last_mut() {
            item.when = crate::when::When::of(item);
        }
        keys.push(key);
        paths.push(heading_path);
    }
    (items, layout)
}

/// The times a `[time:: …]` value writes, none when it doesn't hold times of day, and the one
/// the item is at: the one its `[next:: …]` names, else the first.
fn times(time: Option<&String>, next: Option<&String>) -> (Vec<Slot>, Option<Slot>) {
    let times = time.and_then(|v| Slot::list(v)).unwrap_or_default();
    let slot = match next.and_then(|v| Slot::list(v)).as_deref() {
        Some([next]) if times.contains(next) => Some(next.clone()),
        _ => times.first().cloned(),
    };
    (times, slot)
}

/// What an item's words hold: the checkbox, the block id and the fields taken out, the rest
/// its text.
struct Parts {
    /// A list item's checkbox, when the item is a task.
    task: Option<char>,
    block_id: Option<String>,
    fields: BTreeMap<String, String>,
    text: String,
    written: String,
    after_checkbox: usize,
    /// The fields and the block id in `written`, in order.
    kept: Vec<Range<usize>>,
    /// Each field's name and where it is in `written`, in order.
    fields_at: Vec<Placed>,
}

impl Parts {
    fn of(src: &str, words: &Words, list_item: bool, filter: Option<&str>) -> Parts {
        let (written, mask) = words.written(src);
        let mut task = None;
        let mut from = 0;
        if list_item && let Some(checkbox) = CHECKBOX.captures(&mask) {
            from = checkbox[0].len();
            if filter.is_none_or(|filter| written[from..].contains(filter)) {
                task = checkbox[1].chars().next();
            }
        }
        let mut to = mask.len();
        let mut block_id = None;
        let mut kept = Vec::new();
        if let Some(id) = BLOCK_ID.captures(&mask[from..]) {
            to = from + id.get(0).map_or(0, |m| m.start());
            block_id = Some(id[1].to_string());
            kept.push(to..mask.len());
        }
        // The Tasks plugin reads a task's first line, and only after a space as a block id.
        let mut tail = words.lines.first().map_or(mask.len(), |line| line.len());
        if mask[to..].starts_with(' ') {
            tail = tail.min(to);
        }
        let (fields, fields_at) = fields(&written, &mask, from..to, tail.max(from));
        kept.extend(fields_at.iter().map(|(_, at)| at.clone()));
        kept.sort_by_key(|k| k.start);
        let mut cuts = kept.clone();
        if from > 0 {
            cuts.push(0..from);
        }
        let text = without(&written, &mut cuts);
        Parts {
            task,
            block_id,
            fields,
            text: text.split_whitespace().collect::<Vec<_>>().join(" "),
            written,
            after_checkbox: from,
            kept,
            fields_at,
        }
    }
}

/// Where `at`, a stretch of the words as `Words::written` writes them, is in the note's text;
/// `None` when it crosses a line break, which `written` writes as one space.
fn in_text(lines: &[Range<usize>], at: &Range<usize>) -> Option<Range<usize>> {
    let mut from = 0;
    for line in lines {
        let to = from + line.len();
        if at.start >= from && at.end <= to {
            return Some(line.start + at.start - from..line.start + at.end - from);
        }
        from = to + 1;
    }
    None
}

impl Words {
    /// The words as written, a space between lines, and the same with every byte of code,
    /// math and HTML a `\u{1}`, which no rule reads. Byte offsets in the two agree.
    fn written(&self, src: &str) -> (String, String) {
        let (mut written, mut mask) = (String::new(), String::new());
        for (n, line) in self.lines.iter().enumerate() {
            if n > 0 {
                written.push(' ');
                mask.push(' ');
            }
            written.push_str(&src[line.clone()]);
            let mut at = line.start;
            for hidden in self
                .hidden
                .iter()
                .filter(|h| h.start >= line.start && h.end <= line.end)
            {
                mask.push_str(&src[at..hidden.start]);
                mask.extend(std::iter::repeat_n('\u{1}', hidden.len()));
                at = hidden.end;
            }
            mask.push_str(&src[at..line.end]);
        }
        (written, mask)
    }
}

/// `[c]` opening a list item's words, then a space or nothing.
static CHECKBOX: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^\[([^\]])\](?:\s|$)").expect("the checkbox pattern"));

/// `^id` ending the words, after a space or alone.
static BLOCK_ID: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?:^|\s)\^([A-Za-z0-9-]+)\s*$").expect("the block id pattern"));

/// A Tasks emoji field: a date, a rule or a priority.
pub(crate) static EMOJI: LazyLock<Regex> = LazyLock::new(|| {
    let dated = fields::DATES
        .iter()
        .flat_map(|(_, emoji)| emoji.iter().copied());
    let priority = fields::PRIORITIES.iter().map(|(_, emoji)| *emoji);
    let pattern = format!(
        r"(?<dated>{})\x{{FE0F}}?\s*(?<date>[0-9]{{4}}-[0-9]{{2}}-[0-9]{{2}})|{}\x{{FE0F}}?\s*(?<every>[a-zA-Z0-9, !]*[a-zA-Z0-9,!])|(?<priority>{})\x{{FE0F}}?",
        fields::any(dated),
        regex::escape(fields::RECURRENCE),
        fields::any(priority),
    );
    let ids = fields::IDS
        .iter()
        .enumerate()
        .map(|(n, (_, emoji, value))| {
            format!(r"|{}\x{{FE0F}}?\s*(?<id{n}>{value})", regex::escape(emoji))
        });
    let pattern = pattern + &ids.collect::<String>();
    Regex::new(&pattern).expect("the Tasks emoji pattern")
});

struct Field {
    at: Range<usize>,
    name: String,
    value: String,
}

/// Each of `fields::TRAILING` with its pattern, which matches only at the end of the text.
static TRAILING: LazyLock<Vec<(&str, Regex)>> = LazyLock::new(|| {
    let date = "([0-9]{4}-[0-9]{2}-[0-9]{2})";
    let pattern = |name: &str| match name {
        "#" => r#"(?:^|\s)#[^ !@#$%^&*(),.?":{}|<>]+$"#.to_string(),
        "priority" => {
            let emoji = fields::PRIORITIES.iter().map(|(_, emoji)| *emoji);
            format!(r"({})\x{{FE0F}}?$", fields::any(emoji))
        }
        "recurrence" => format!(
            r"{}\x{{FE0F}}? *([a-zA-Z0-9, !]+)$",
            regex::escape(fields::RECURRENCE)
        ),
        _ => match fields::IDS.iter().find(|(n, ..)| *n == name) {
            Some((_, emoji, value)) => format!(r"{}\x{{FE0F}}? *({value})$", regex::escape(emoji)),
            // Every other name in `fields::TRAILING` is a date's.
            None => {
                let (_, emoji) = fields::DATES
                    .iter()
                    .find(|(n, _)| *n == name)
                    .expect("a date");
                format!(
                    r"(?:{})\x{{FE0F}}? *{date}$",
                    fields::any(emoji.iter().copied())
                )
            }
        },
    };
    (fields::TRAILING.iter())
        .map(|&name| {
            (
                name,
                Regex::new(&pattern(name)).expect("a trailing field's pattern"),
            )
        })
        .collect()
});

/// The Dataview fields in `range` of the words and the Tasks emoji fields ending its first
/// `tail` bytes, and each one's name and place, in order. The emoji count only where the Tasks
/// plugin reads them: it takes fields and steps over tags from the end of the line, trying each
/// kind in turn, until a pass takes nothing. Of two with one name, the first written counts.
fn fields(
    written: &str,
    mask: &str,
    range: Range<usize>,
    tail: usize,
) -> (BTreeMap<String, String>, Vec<Placed>) {
    let mut found = dataview(written, mask, range.clone());
    found.extend(trailing(mask, range.start, tail));
    found.sort_by_key(|f| f.at.start);
    let mut fields = BTreeMap::new();
    let mut at = Vec::new();
    for f in found {
        fields.entry(f.name.clone()).or_insert(f.value);
        at.push((f.name, f.at));
    }
    (fields, at)
}

/// Where the Tasks emoji fields the Tasks plugin reads are in `line`, the first line of a task
/// as written, so that an edit changes only those, and a field written mid-line stays words.
pub(crate) fn read_emoji(line: &str) -> Vec<Range<usize>> {
    let id = BLOCK_ID.find(line).map(|m| m.start());
    let tail = id.filter(|&at| line[at..].starts_with(' '));
    let found = trailing(line, 0, tail.unwrap_or(line.len()));
    found.into_iter().map(|f| f.at).collect()
}

/// The Tasks emoji fields ending `mask[start..tail]`, read from the end as the Tasks plugin
/// reads them.
fn trailing(mask: &str, start: usize, tail: usize) -> Vec<Field> {
    let range = start..tail;
    let mut found = Vec::new();
    let mut end = tail;
    // The Tasks plugin gives up after 21 passes.
    for _ in 0..21 {
        let mut matched = false;
        for (name, pattern) in TRAILING.iter() {
            let head = mask[range.start..end].trim_end();
            let Some(c) = pattern.captures(head) else {
                continue;
            };
            let whole = c.get(0).expect("a match");
            end = range.start + whole.start();
            matched = true;
            let value = c.get(1).map_or("", |v| v.as_str().trim());
            let value = match *name {
                "#" => continue,
                "priority" => (fields::PRIORITIES.iter())
                    .find(|(_, emoji)| *emoji == value)
                    .map_or("", |(value, _)| value),
                _ => value,
            };
            found.push(Field {
                at: range.start + whole.start()..range.start + whole.end(),
                name: name.to_string(),
                value: value.to_string(),
            });
        }
        if !matched {
            break;
        }
    }
    found
}

/// `[name:: value]` and `(name:: value)` in `range`, found in the mask so that brackets in
/// code don't count, and read from the words as written.
fn dataview(written: &str, mask: &str, range: Range<usize>) -> Vec<Field> {
    let bytes = mask.as_bytes();
    let mut fields = Vec::new();
    let mut i = range.start;
    while i < range.end {
        let (open, close) = match bytes[i] {
            b'[' => (b'[', b']'),
            b'(' => (b'(', b')'),
            _ => {
                i += 1;
                continue;
            }
        };
        let mut depth = 0usize;
        let end = (i..range.end).find(|&j| {
            if bytes[j] == open {
                depth += 1;
            } else if bytes[j] == close {
                depth -= 1;
            }
            depth == 0
        });
        match end.and_then(|end| field(written, mask, i..end + 1)) {
            Some(field) => {
                i = field.at.end;
                fields.push(field);
            }
            None => i += 1,
        }
    }
    fields
}

/// The field a bracketed stretch is, when a name comes before `::`.
fn field(written: &str, mask: &str, at: Range<usize>) -> Option<Field> {
    let inside = at.start + 1..at.end - 1;
    let colons = inside.start + mask[inside.clone()].find("::")?;
    let name = written.get(trimmed(mask, inside.start..colons))?;
    let value = written.get(trimmed(mask, colons + 2..inside.end))?;
    if name.is_empty() || name.contains(['[', ']', '(', ')', ':']) {
        return None;
    }
    Some(Field {
        at,
        name: name.to_string(),
        value: value.to_string(),
    })
}

fn trimmed(s: &str, at: Range<usize>) -> Range<usize> {
    let text = &s[at.clone()];
    let start = at.start + text.len() - text.trim_start().len();
    start..(at.start + text.trim_end().len()).max(start)
}

/// `s` with `cuts` taken out, a space for each.
fn without(s: &str, cuts: &mut [Range<usize>]) -> String {
    cuts.sort_by_key(|cut| cut.start);
    let mut out = String::with_capacity(s.len());
    let mut at = 0;
    for cut in cuts.iter() {
        if cut.start >= at {
            out.push_str(&s[at..cut.start]);
            out.push(' ');
        }
        at = at.max(cut.end);
    }
    out.push_str(&s[at..]);
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    fn read(text: &str) -> Note {
        note(
            &RelPath::new("Folder/Note.md").unwrap(),
            text,
            &Settings::default(),
        )
    }

    fn fields(pairs: &[(&str, &str)]) -> BTreeMap<String, String> {
        pairs
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect()
    }

    #[test]
    fn a_task_reads_its_status_fields_tags_and_block_id() {
        let note = read(concat!(
            "- [x] Pay rent [owner:: me] 📅 2026-05-01 ⏫ #home ✅ 2026-04-30 ^rent\n",
            "- [/] Call the landlord 🔁 every month\n",
            "- [?] Unknown status\n",
            "- Plain item\n",
        ));
        let [rent, call, unknown, plain] = &note.items[..] else {
            panic!("{:#?}", note.items)
        };
        assert_eq!(rent.kind, ItemKind::Task);
        assert_eq!(rent.text, "Pay rent #home");
        assert_eq!((rent.status, rent.done), (Some('x'), Some(true)));
        let rent_fields = [
            ("owner", "me"),
            ("due", "2026-05-01"),
            ("priority", "high"),
            ("done", "2026-04-30"),
        ];
        assert_eq!(rent.fields, fields(&rent_fields));
        assert_eq!(rent.tags, ["home"]);
        assert_eq!(rent.block_id.as_deref(), Some("rent"));
        assert_eq!((call.status, call.done), (Some('/'), Some(false)));
        assert_eq!(call.fields, fields(&[("recurrence", "every month")]));
        assert_eq!(
            (unknown.status, unknown.done, unknown.state),
            (Some('?'), Some(false), Some(crate::model::StatusKind::Todo))
        );
        assert_eq!(
            (plain.kind, plain.status, plain.done),
            (ItemKind::ListItem, None, None)
        );

        let filtered = Settings {
            global_filter: Some("#task".into()),
            ..Settings::default()
        };
        let path = RelPath::new("Note.md").unwrap();
        let note = super::note(&path, "- [ ] Counts #task\n- [ ] Doesn't\n", &filtered);
        let kinds: Vec<_> = note
            .items
            .iter()
            .map(|i| (i.kind, i.status, i.text.as_str()))
            .collect();
        assert_eq!(
            kinds,
            [
                (ItemKind::Task, Some(' '), "Counts #task"),
                (ItemKind::ListItem, None, "Doesn't")
            ]
        );
    }

    #[test]
    fn tasks_emoji_count_only_where_the_tasks_plugin_reads_them() {
        let note = read(concat!(
            "- [ ] Pay 📅 2025-12-01 early ⏫\n",
            "- [ ] Water 📅 2026-01-02 #home 🏁 delete\n",
            "- [ ] Tabbed 📅\t2026-01-02 #home\n",
            "- [ ] Before a tabbed block id 📅 2026-01-02\t^ref\n",
        ));
        let read: Vec<_> = (note.items.iter())
            .map(|i| (i.text.as_str(), i.fields.clone()))
            .collect();
        assert_eq!(
            read,
            [
                ("Pay 📅 2025-12-01 early", fields(&[("priority", "high")])),
                (
                    "Water #home",
                    fields(&[("due", "2026-01-02"), ("onCompletion", "delete")])
                ),
                ("Tabbed 📅 2026-01-02 #home", fields(&[])),
                ("Before a tabbed block id 📅 2026-01-02", fields(&[])),
            ]
        );
    }

    #[test]
    fn times_of_day_are_read_from_the_time_field() {
        let note = read(concat!(
            "- [ ] Pills [time:: 9:00, 21:00] [next:: 21:00] 🔁 every day\n",
            "- [ ] Meeting 📅 2026-12-10 [time:: 14:00 - 15:30]\n",
            "- [ ] Typo [time:: 25:00]\n",
            "- [ ] Moved [time:: 09:00] [next:: 21:00]\n",
        ));
        let read: Vec<_> = (note.items.iter())
            .map(|i| {
                let times: Vec<String> = i.times.iter().map(Slot::to_string).collect();
                (times, i.slot.as_ref().map(Slot::to_string))
            })
            .collect();
        let slots = |times: &[&str], slot: Option<&str>| {
            let times = times.iter().map(|t| t.to_string()).collect();
            (times, slot.map(String::from))
        };
        assert_eq!(
            read,
            [
                slots(&["09:00", "21:00"], Some("21:00")),
                slots(&["14:00-15:30"], Some("14:00-15:30")),
                slots(&[], None),
                slots(&["09:00"], Some("09:00")),
            ]
        );
        assert_eq!(note.items[2].fields["time"], "25:00", "kept as written");
    }

    #[test]
    fn ids_hold_across_a_tick_a_field_change_and_lines_added_above() {
        let before = read("# Home\n- [ ] Pay rent 📅 2026-05-01\n  - [ ] Find the IBAN\n");
        let after = read(concat!(
            "Pushed down.\n\n",
            "# Home\n- [x] Pay rent 📅 2026-05-03 ✅ 2026-05-02\n  - [ ] Find the IBAN\n",
        ));
        let ids = |n: &Note| n.items.iter().map(|i| i.id.clone()).collect::<Vec<_>>();
        assert_eq!(ids(&before), ids(&after));
        assert_ne!(before.items[1].rev, after.items[1].rev);
        assert_eq!(before.items[2].rev, after.items[2].rev);
    }

    #[test]
    fn twins_get_ids_of_their_own() {
        let note = read(concat!(
            "- [ ] Water the plants\n",
            "- [ ] Water the plants\n  - [ ] Fern\n",
            "- [ ] Water the plants\n  - [ ] Fern\n",
            "- [ ] Water the plants.1\n",
        ));
        let ids: HashSet<&ItemId> = note.items.iter().map(|i| &i.id).collect();
        assert_eq!((note.items.len(), ids.len()), (6, 6));
    }

    #[test]
    fn code_math_and_comments_hold_no_links_tags_or_tasks() {
        let note = read(concat!(
            "```\n- [ ] fenced [[Fenced]] #fenced\n```\n\n",
            "`[[Inline]] #inline` $[[Math]] #math$ <!-- [[Html]] #html -->\n\n",
            "%%\n- [ ] commented [[Commented]] #commented\n%%\n\n",
            "Said %% [[Aside]] #aside %% aloud [[Real]] #real\n\n",
            "- [ ] Real task `[due:: never]`\n",
        ));
        let texts: Vec<&str> = note.items.iter().map(|i| i.text.as_str()).collect();
        assert_eq!(texts, ["Real task `[due:: never]`"]);
        assert!(note.items[0].fields.is_empty());
        let targets: Vec<&str> = note.links.iter().map(|l| l.target.as_str()).collect();
        assert_eq!(targets, ["Real"]);
        assert_eq!(note.tags, ["real"]);
    }

    #[test]
    fn links_in_wiki_and_markdown_form() {
        let note = read(concat!(
            "[[Note#Head|shown]] ![[photo.png]] [[#Local]] [md](My%20Note.md#Sec%201) ![](pic.png)\n",
            "[web](https://example.com/a#b) <https://example.com> [mail](mailto:a@b.c)\n\n",
            "| cell | [[Table\\|piped]] |\n|---|---|\n",
        ));
        let links: Vec<_> = (note.links.iter())
            .map(|l| {
                let (subpath, display) = (l.subpath.as_deref(), l.display.as_deref());
                (l.target.as_str(), subpath, display, l.embed, l.form, l.line)
            })
            .collect();
        assert_eq!(
            links,
            [
                (
                    "Note",
                    Some("Head"),
                    Some("shown"),
                    false,
                    LinkForm::Wiki,
                    0
                ),
                ("photo.png", None, None, true, LinkForm::Wiki, 0),
                ("", Some("Local"), None, false, LinkForm::Wiki, 0),
                (
                    "My Note.md",
                    Some("Sec 1"),
                    Some("md"),
                    false,
                    LinkForm::Markdown,
                    0
                ),
                ("pic.png", None, None, true, LinkForm::Markdown, 0),
                ("Table", None, Some("piped"), false, LinkForm::Wiki, 3),
            ]
        );
        assert!(note.links.iter().all(|l| l.resolved.is_none()));
    }

    #[test]
    fn an_embedded_images_size_is_not_its_display() {
        let note = read(concat!(
            "![[scale.png|360]] ![[map.jpg|Map|360x200]] ![Chart|120](chart.svg)\n",
            "![[Other note|360]] [[scale.png|360]] ![[photo.png|Big]]\n",
        ));
        let displays: Vec<_> = note.links.iter().map(|l| l.display.as_deref()).collect();
        assert_eq!(
            displays,
            [
                None,
                Some("Map"),
                Some("Chart"),
                Some("360"),
                Some("360"),
                Some("Big")
            ]
        );
    }

    #[test]
    fn frontmatter_gives_properties_tags_and_aliases() {
        let note = read(concat!(
            "---\ntags: [project, \"#work/q3\"]\naliases: Big Plan\nrating: 5\n---\n",
            "# Plan #draft #project\n",
        ));
        assert_eq!(note.tags, ["project", "work/q3", "draft"]);
        assert_eq!(note.aliases, ["Big Plan"]);
        assert_eq!(note.properties["rating"], 5);
        assert_eq!((note.title.as_str(), note.items[0].line), ("Note", 5));
        assert_eq!(read("---\ntags: a, b c\n---\n").tags, ["a", "b", "c"]);

        let bad = read("---\ntags: [unclosed\n---\n#inline\n");
        assert!(bad.properties.is_empty());
        assert_eq!(bad.tags, ["inline"]);

        let rules = read("Intro\n\n---\n- [ ] Between two rules\n---\n");
        assert!(rules.properties.is_empty());
        assert_eq!(rules.items[0].text, "Between two rules");
    }

    #[test]
    fn crlf_reads_like_lf() {
        let lf = concat!(
            "---\ntags: [trip]\n---\n",
            "# Day\n- [ ] Plan the trip\n  with the kids\n  - [ ] Book seats\n\n## Later\n- Note\n",
        );
        let mut ids = Vec::new();
        let tabbed = lf.replace("  - [ ] Book", "\t- [ ] Book");
        for text in [lf.to_string(), lf.replace('\n', "\r\n"), tabbed] {
            let note = read(&text);
            assert_eq!(note.tags, ["trip"]);
            let [day, plan, book, later, item] = &note.items[..] else {
                panic!("{:#?}", note.items)
            };
            assert_eq!((plan.line, plan.end_line), (4, 6));
            assert_eq!(plan.text, "Plan the trip with the kids");
            assert_eq!(
                (book.line, book.end_line, book.parent.as_ref()),
                (6, 7, Some(&plan.id))
            );
            assert_eq!(plan.section.as_ref(), Some(&day.id));
            assert_eq!((later.level, later.text.as_str()), (Some(2), "Later"));
            assert_eq!(item.section.as_ref(), Some(&later.id));
            ids.push(note.items.iter().map(|i| i.id.clone()).collect::<Vec<_>>());
        }
        assert_eq!(ids[0], ids[1]);
    }

    #[test]
    fn every_example_note_reads() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../example-workspace");
        let mut notes = BTreeMap::new();
        for entry in walkdir::WalkDir::new(&root) {
            let entry = entry.unwrap();
            let Some(path) = RelPath::from_fs(&root, entry.path()) else {
                continue;
            };
            if path.extension() == Some("md") {
                let text = std::fs::read_to_string(entry.path()).unwrap();
                notes.insert(path.to_string(), note(&path, &text, &Settings::default()));
            }
        }
        assert!(notes.len() > 20, "{} notes", notes.len());

        let journal = &notes["Journal/2026-11-05.md"];
        let tasks: Vec<_> = (journal.items.iter())
            .map(|i| (i.kind, i.done, i.fields.clone()))
            .collect();
        assert_eq!(
            tasks,
            [
                (ItemKind::Task, Some(false), fields(&[])),
                (
                    ItemKind::Task,
                    Some(true),
                    fields(&[("done", "2026-11-05")])
                ),
                (
                    ItemKind::Task,
                    Some(false),
                    fields(&[("due", "2026-11-12")])
                ),
                (
                    ItemKind::Task,
                    Some(false),
                    fields(&[("recurrence", "every week"), ("scheduled", "2026-11-09")])
                ),
            ]
        );
        assert_eq!(
            journal.items[0].text,
            "Write a note on lahars ([[Lahar]] is still unresolved)"
        );
        assert_eq!(journal.links.len(), 5);

        let board = &notes["Inbox/Field Season.md"];
        assert_eq!(board.properties["kanban-plugin"], "basic");
        let kinds: Vec<ItemKind> = board.items.iter().map(|i| i.kind).collect();
        use ItemKind::{Heading as H, Task as T};
        assert_eq!(kinds, [H, T, T, H, T, H, T]);
    }
}
