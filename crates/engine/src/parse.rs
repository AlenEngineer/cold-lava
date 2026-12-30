//! A note's text read into a `Note`: frontmatter, tags, links, items with their ids and revs.
//!
//! docs/mine.md says how each construct is written. pulldown-cmark reads them, but for the
//! frontmatter (`frontmatter`), the blocks it doesn't have (`blocks`), and tags and bare web
//! addresses (`tags`, `addresses`). One walk over its events finds where each item's lines and
//! words are, the links and the inline tags. Then each item's words are read (checkbox, block
//! id, a task's fields as `fields` names them) and the item is keyed.

use crate::blocks::Masked;
use crate::fields;
use crate::model::{
    Day, FieldProblem, Follow, Item, ItemId, ItemKind, Kept, Link, LinkForm, Mark, MarkKind, Moved,
    Note, Part, Parts, RelPath, Rev, Slot, Status,
};
use crate::render::image_mime;
use pulldown_cmark::{CowStr, Event, LinkType, Options, Parser, Tag};
use regex::Regex;
use serde_json::Value;
use std::cmp::Reverse;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::num::TryFromIntError;
use std::ops::Range;
use std::sync::{Arc, LazyLock};

/// Pure: the same path and text always give the same note. Links come back unresolved.
pub fn note(path: &RelPath, text: &str) -> Note {
    read(path, text).0
}

/// Where the note's text holds what lode reads as other than words, for an editor to mark: sorted by
/// `from`, one around another first. A field a task doesn't hold isn't marked, as in `render`.
pub fn marks(text: &str) -> Vec<Mark> {
    let lines = Lines::new(text);
    let walk = Walk::over(text, &lines, Some(Vec::new()));
    let mut marks = walk.marked.unwrap_or_default();
    if let (Some(_), body) = frontmatter(text) {
        marks.push(marked(0..body, MarkKind::Ignored));
    }
    // Only where the words are is read of an item here, so its parts have no links to name.
    let mut maker = PartsMaker::new(&[]);
    for found in walk.found.iter().filter(|found| found.level.is_none()) {
        let lines = &found.words.lines;
        let item = Reading::of(text, &found.words, true, Vec::new(), &mut maker);
        let checkbox = item.written[..item.after_checkbox].trim_end().len();
        // An item with no words has no checkbox to mark.
        marks.extend(in_note(lines, &(0..checkbox)).map(|at| marked(at, MarkKind::Marker)));
        marks.extend(held(lines, &item.words).map(|(_, at)| marked(at, MarkKind::Field)));
    }
    // A block's stretch goes on over the line breaks after it.
    for mark in &mut marks {
        mark.to = mark.from + text[mark.from..mark.to].trim_end().len();
    }
    marks.retain(|mark| mark.from < mark.to);
    marks.sort_by_key(|mark| (mark.from, Reverse(mark.to)));

    let units = utf16_units(text);
    for mark in &mut marks {
        mark.from = units[mark.from];
        mark.to = units[mark.to];
        mark.target_end = mark.target_end.map(|at| units[at]);
    }
    marks
}

/// How many UTF-16 units are before each byte a character starts at, and before the text's end.
fn utf16_units(text: &str) -> Vec<usize> {
    let mut units = vec![0; text.len() + 1];
    let mut before = 0;
    for (at, c) in text.char_indices() {
        units[at] = before;
        before += c.len_utf16();
    }
    units[text.len()] = before;
    units
}

/// Where a caret in the note's text `was` goes in `now`.
pub(crate) fn follow(path: &RelPath, was: &str, now: &str) -> Follow {
    let held = |text: &str| text.replace("\r\n", "\n").replace('\r', "\n");
    let (was, now) = (held(was), held(now));
    let (old, (new, layout)) = (note(path, &was), read(path, &now));
    // With no words, an item has nothing to tell it from another such one.
    let named = old
        .items
        .iter()
        .filter(|i| !i.text.is_empty() || i.block_id.is_some());
    let old: HashMap<&ItemId, &Item> = named.map(|item| (&item.id, item)).collect();
    let both = new
        .items
        .iter()
        .filter_map(|item| Some((*old.get(&item.id)?, item)));
    let lines = |(old, new): (&Item, &Item)| {
        let (was, now, last) = (old.line, new.line, new.end_line - 1);
        let line = move |n| Moved {
            was: was + n,
            now: last.min(now + n),
        };
        (0..old.end_line - was).map(line)
    };
    let units = utf16_units(&now);
    Follow {
        moved: both.flat_map(lines).collect(),
        ends: layout
            .iter()
            .filter_map(|l| Some(units[l.words_end(&now)?]))
            .collect(),
    }
}

/// The mark of what is at `at`, in bytes until `marks` counts it as an editor does.
fn marked(at: Range<usize>, kind: MarkKind) -> Mark {
    Mark {
        from: at.start,
        to: at.end,
        kind,
        target_end: None,
    }
}

/// Where an item is written in its note, for an edit that rewrites its words or moves its lines,
/// and for `render` to mark a task's fields.
pub(crate) struct Layout {
    /// The note's bytes from the item's first word (a task's checkbox) to the end of its last.
    pub words: Range<usize>,
    /// Where the note holds each line of `written`.
    lines: Vec<Range<usize>>,
    /// The words as written, a space for each line break between them: the first line as the
    /// note holds it from `words.start`.
    pub written: String,
    /// `written` with each byte of a link, code, math or HTML `HIDDEN`, where no rule reads.
    pub mask: String,
    /// Where the words after the checkbox start in `written`; 0 when there is none.
    pub after_checkbox: usize,
    /// A task's field words, in the order written.
    pub fields: Vec<fields::Word>,
    /// The block id in `written`, with the space before it.
    pub block_id: Option<Range<usize>>,
    /// Where a new field goes in `written`: after the first line's last word, before a block id
    /// that ends the line.
    pub line_end: usize,
    /// The line after the item and everything nested in it, blank lines at its end left out.
    pub end: u32,
}

impl Layout {
    /// Where the note's text holds `at`, a stretch of `written`: over a line break, with all that
    /// is between the two lines' words. `None` when `written` has no such stretch.
    pub fn in_note(&self, at: &Range<usize>) -> Option<Range<usize>> {
        in_note(&self.lines, at)
    }

    /// The fields the task holds, each by name with where the note's text holds it.
    pub fn held(&self) -> impl Iterator<Item = (&'static str, Range<usize>)> {
        held(&self.lines, &self.fields)
    }

    /// Where the item's words end in `text`, the note's, when its first line ends in fields it holds
    /// or a block id after them.
    fn words_end(&self, text: &str) -> Option<usize> {
        let first = self.lines.first()?;
        if !matches!(text.as_bytes().get(first.end), None | Some(b'\n')) {
            return None;
        }
        let mut end = first.len();
        let fields = self.fields.iter().rev().filter(|word| word.held());
        for at in self.block_id.iter().chain(fields.map(|word| &word.at)) {
            if at.end == end {
                end = self.written[..at.start].trim_end().len();
            }
        }
        (self.after_checkbox < end && end < first.len()).then(|| first.start + end)
    }
}

/// `Layout::in_note`, for an item whose words are at `lines` in the note.
fn in_note(lines: &[Range<usize>], at: &Range<usize>) -> Option<Range<usize>> {
    let place = |mut at: usize| {
        for line in lines {
            if at <= line.len() {
                return Some(line.start + at);
            }
            at -= line.len() + 1;
        }
        None
    };
    let (start, end) = (place(at.start)?, place(at.end)?);
    (start <= end).then_some(start..end)
}

/// `Layout::held`, for a task whose words are at `lines` in the note.
fn held(
    lines: &[Range<usize>],
    words: &[fields::Word],
) -> impl Iterator<Item = (&'static str, Range<usize>)> {
    let held = words.iter().filter(|word| word.held());
    // A field is one of the task's words, so each has its place in the note.
    held.filter_map(|word| Some((word.name, in_note(lines, &word.at)?)))
}

/// `note`, with the layout of each of its items, in the order of `Note::items`.
pub(crate) fn read(path: &RelPath, text: &str) -> (Note, Vec<Layout>) {
    let (yaml, _) = frontmatter(text);
    let properties = yaml.map(properties).unwrap_or_default();
    let lines = Lines::new(text);
    let walk = Walk::over(text, &lines, None);
    let mut tags = frontmatter_tags(&properties);
    for name in walk.tags {
        push_new(&mut tags, name);
    }
    let (items, layout) = items(path, &lines, walk.found, &walk.links);
    let note = Note {
        path: path.clone(),
        rev: Rev::of(text.as_bytes()),
        title: path.stem().to_string(),
        items,
        links: walk.links,
        properties,
        tags,
    };
    (note, layout)
}

/// How notes are read as Markdown. `render` reads them the same way, so that both find the
/// same items, links and tags.
pub(crate) const OPTIONS: Options = Options::ENABLE_WIKILINKS
    .union(Options::ENABLE_TASKLISTS)
    .union(Options::ENABLE_TABLES)
    .union(Options::ENABLE_STRIKETHROUGH)
    .union(Options::ENABLE_MATH);

/// The Markdown events of a note's body (after its frontmatter), each with where it is in the
/// whole text.
pub(crate) fn events(text: &str) -> impl Iterator<Item = (Event<'_>, Range<usize>)> {
    let (_, start) = frontmatter(text);
    let body = &text[start..];
    let masked = Masked::of(body);
    let plain = (masked.is_none()).then(|| Parser::new_ext(body, OPTIONS).into_offset_iter());
    let masked = masked.map(|masked| masked.events()).unwrap_or_default();
    let events = plain.into_iter().flatten().chain(masked);
    events.map(move |(event, at)| (event, at.start + start..at.end + start))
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
pub(crate) fn frontmatter(text: &str) -> (Option<&str>, usize) {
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

/// The tags the frontmatter's `tags` adds: a list of names, or one string of them.
pub(crate) fn frontmatter_tags(properties: &BTreeMap<String, Value>) -> Vec<String> {
    let strings: Vec<&str> = match properties.get("tags") {
        Some(Value::String(s)) => vec![s.as_str()],
        Some(Value::Array(values)) => values.iter().filter_map(Value::as_str).collect(),
        _ => Vec::new(),
    };
    let mut tags = Vec::new();
    for name in strings.into_iter().flat_map(tag_words) {
        if is_tag(name) {
            push_new(&mut tags, name.to_string());
        }
    }
    tags
}

/// The names one string in `tags` holds, split at commas and spaces, whether or not each is a tag.
pub(crate) fn tag_words(listed: &str) -> impl Iterator<Item = &str> {
    let words = listed.split(|c: char| c == ',' || c.is_whitespace());
    let names = words.map(|name| name.trim_start_matches('#'));
    names.filter(|name| !name.is_empty())
}

/// `#42` is no tag: a name needs a character that isn't a digit.
pub(crate) fn is_tag(name: &str) -> bool {
    !name.is_empty() && !name.chars().all(|c| c.is_ascii_digit())
}

pub(crate) fn is_tag_char(c: char) -> bool {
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
    found: Vec<Found<'t>>,
    links: Vec<Link>,
    tags: Vec<String>,
    frames: Vec<Frame>,
    /// The open headings, outermost first: those a new heading may be under.
    headings: Vec<usize>,
    section: Option<usize>,
    /// Text not yet searched for tags and addresses, and the item whose words it is.
    /// pulldown-cmark cuts text at `_`, `[` and entities, so each stretch of it is searched whole.
    pending: Option<(Range<usize>, Option<usize>)>,
    /// What an editor marks, in items or not, when it is asked for (`marks`).
    marked: Option<Vec<Mark>>,
}

/// An item as the walk found it, before its words are read.
struct Found<'t> {
    /// Headings only.
    level: Option<u8>,
    line: u32,
    /// Exclusive: where its first nested list starts, else where it ends.
    end_line: Option<u32>,
    /// Exclusive: where it ends, with everything nested in it.
    last: u32,
    words: Words,
    tags: Vec<String>,
    /// Where the code, tags and links among its words are written, and what each is.
    marks: Vec<(Range<usize>, PartMark<'t>)>,
    parent: Option<usize>,
    section: Option<usize>,
    /// Headings only: the heading it is under.
    up: Option<usize>,
}

/// What a stretch of an item's words the walk reads as other than words is (`Part`).
enum PartMark<'t> {
    Code(CowStr<'t>),
    Tag(&'t str),
    /// A link in the note's `links`.
    Link(usize),
    /// A link out of the workspace, and the words inside it.
    Url(String, CowStr<'t>),
    /// A link that leads nowhere: the words inside it.
    Words(CowStr<'t>),
}

/// Where an item's words are written: a stretch of the source per line, and the code, math,
/// HTML and links among them, in which nothing is read.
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
    /// A list item or a heading.
    Item(usize),
    /// A list item's first paragraph, whose words are the item's.
    FirstParagraph(usize),
    /// A link or an image: the link whose display the text inside it is, if any.
    Link(Option<usize>),
    /// A link or an image out of the workspace or to nowhere, among an item's words: the mark
    /// of the item whose words the text inside it is, and whether it is an image.
    Marked(usize, bool),
    /// Emphasis and the like: its text belongs where the frame is.
    Inline,
    Code,
    /// Any other block: its text is no item's words.
    Block,
}

impl<'t> Walk<'t> {
    fn over(src: &'t str, lines: &'t Lines<'t>, marked: Option<Vec<Mark>>) -> Self {
        let mut walk = Walk {
            src,
            lines,
            found: Vec::new(),
            links: Vec::new(),
            tags: Vec::new(),
            frames: Vec::new(),
            headings: Vec::new(),
            section: None,
            pending: None,
            marked,
        };
        for (event, at) in events(src) {
            if !matches!(event, Event::Text(_)) {
                walk.flush();
            }
            match event {
                Event::Start(tag) => walk.start(tag, at),
                Event::End(_) => walk.end(at),
                Event::Text(text) => walk.text(text, at),
                Event::Code(code) => walk.code(code, at),
                Event::InlineMath(_) | Event::DisplayMath(_) | Event::InlineHtml(_) => {
                    walk.mark(&at, MarkKind::Ignored);
                    walk.hidden(at);
                }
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
            Tag::Heading { level, .. } => {
                self.mark(&at, MarkKind::Heading);
                self.open(Some(level as u8), at.start)
            }
            Tag::Item => self.open(None, at.start),
            Tag::Paragraph => match self.frames.last() {
                Some(&Frame::Item(i)) if !self.found[i].words.done => Frame::FirstParagraph(i),
                _ => self.block(),
            },
            Tag::List(_) => {
                if let Some(&Frame::Item(i)) = self.frames.last() {
                    let line = self.lines.of(at.start);
                    self.found[i].end_line.get_or_insert(line);
                }
                self.block()
            }
            Tag::CodeBlock(_) => {
                self.mark(&at, MarkKind::Code);
                self.block();
                Frame::Code
            }
            Tag::HtmlBlock => {
                // `blocks` gives math and a `%%` line as HTML too: math has its own event, and
                // `%%` is text.
                if self.src[at.clone()].trim_start().starts_with('<') {
                    self.mark(&at, MarkKind::Ignored);
                }
                self.block()
            }
            Tag::Link {
                link_type,
                dest_url,
                ..
            } => self.link(link_type, &dest_url, false, at),
            Tag::Image {
                link_type,
                dest_url,
                ..
            } => self.link(link_type, &dest_url, true, at),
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
            Some(Frame::Item(i)) => {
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
            Some(Frame::Marked(m, embed)) => {
                if embed
                    && let Some(i) = self.owner()
                    && let PartMark::Url(url, shown) = &mut self.found[i].marks[m].1
                    && let (text, Some(_)) = sized(url, shown)
                {
                    *shown = text.to_string().into();
                }
                self.word(at.end..at.end);
            }
            Some(Frame::Inline) => self.word(at.end..at.end),
            _ => {}
        }
    }

    fn mark(&mut self, at: &Range<usize>, kind: MarkKind) {
        if let Some(marks) = &mut self.marked {
            marks.push(marked(at.clone(), kind));
        }
    }

    fn open(&mut self, level: Option<u8>, at: usize) -> Frame {
        let parent = self.frames.iter().rev().find_map(|f| match f {
            Frame::Item(i) => Some(*i),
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
            marks: Vec::new(),
            parent,
            section: self.section,
            up,
        });
        if level.is_some() {
            self.headings.push(i);
            self.section = Some(i);
        }
        Frame::Item(i)
    }

    /// A block starts: the words of the item it is in end before it.
    fn block(&mut self) -> Frame {
        if let Some(&Frame::Item(i)) = self.frames.last() {
            self.found[i].words.done = true;
        }
        Frame::Block
    }

    fn text(&mut self, text: CowStr<'t>, at: Range<usize>) {
        self.word(at.clone());
        if self.shown(text) || matches!(self.inner(), Some(Frame::Code)) {
            return;
        }
        let owner = self.owner();
        match &mut self.pending {
            Some((pending, _)) if pending.end == at.start => pending.end = at.end,
            _ => {
                self.flush();
                self.pending = Some((at, owner));
            }
        }
    }

    /// The frame the words here are in, past emphasis and the like.
    fn inner(&self) -> Option<Frame> {
        self.frames
            .iter()
            .rev()
            .find(|f| !matches!(f, Frame::Inline))
            .copied()
    }

    /// Adds `words` to what the link written here shows, as the line shows them; false when
    /// the words are in no link.
    fn shown(&mut self, words: CowStr<'t>) -> bool {
        match self.inner() {
            Some(Frame::Link(shown)) => {
                if let Some(k) = shown {
                    self.links[k]
                        .display
                        .get_or_insert_with(String::new)
                        .push_str(&words);
                }
            }
            // A link out of the workspace, or to nowhere, shows the words inside it.
            Some(Frame::Marked(m, _)) => {
                if let Some(i) = self.owner()
                    && let PartMark::Url(_, shown) | PartMark::Words(shown) =
                        &mut self.found[i].marks[m].1
                {
                    if shown.is_empty() {
                        *shown = words;
                    } else {
                        let mut all = std::mem::replace(shown, CowStr::Borrowed("")).into_string();
                        all.push_str(&words);
                        *shown = all.into();
                    }
                }
            }
            _ => return false,
        }
        true
    }

    /// The item whose words the text here belongs to, while they are still being read.
    fn owner(&self) -> Option<usize> {
        let frames = self.frames.iter().rev();
        match frames
            .copied()
            .find(|f| !matches!(f, Frame::Inline | Frame::Link(_) | Frame::Marked(..)))?
        {
            Frame::Item(i) | Frame::FirstParagraph(i) if !self.found[i].words.done => Some(i),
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

    /// Inline code: a word in which nothing is read, and a part of the item's words.
    fn code(&mut self, code: CowStr<'t>, at: Range<usize>) {
        self.mark(&at, MarkKind::Code);
        if let Some(i) = self.owner() {
            self.found[i].marks.push((at.clone(), PartMark::Code(code)));
        }
        self.hidden(at);
    }

    /// Code, math or HTML: a word in which nothing is read. In a link it shows as the line
    /// has it, backticks, dollars and tags all.
    fn hidden(&mut self, at: Range<usize>) {
        let src = self.src;
        self.shown(CowStr::Borrowed(&src[at.clone()]));
        if let Some(i) = self.owner() {
            self.found[i].words.hidden.push(at.clone());
        }
        self.word(at);
    }

    /// A link or an image starts: it is among the item's words, and no field is read in it.
    fn linked(&mut self, link_type: LinkType, dest: &str, embed: bool, at: &Range<usize>) {
        if let Some(marks) = &mut self.marked {
            let opened = at.start + if embed { "![[" } else { "[[" }.len();
            marks.push(Mark {
                target_end: wikilink_target_end(self.src, at, opened, link_type, dest),
                ..marked(at.clone(), MarkKind::Link)
            });
        }
        if let Some(i) = self.owner() {
            self.found[i].words.hidden.push(at.clone());
        }
        self.word(at.start..at.start);
    }

    /// A line break: one space in the words a link shows, as in the item's text.
    fn line_break(&mut self) {
        self.shown(CowStr::Borrowed(" "));
        if let Some(i) = self.owner() {
            self.found[i].words.broken = true;
        }
    }

    /// A link or an image written at `at`: recorded unless it leads out of the workspace or
    /// nowhere, and a part of the words of the item it is in. Returns its frame.
    fn link(&mut self, link_type: LinkType, dest: &str, embed: bool, at: Range<usize>) -> Frame {
        self.linked(link_type, dest, embed, &at);
        let owner = self.owner();
        if let Some((link, display)) = as_link(link_type, dest, embed) {
            self.links.push(Link {
                line: self.lines.of(at.start),
                ..link
            });
            let k = self.links.len() - 1;
            if let Some(i) = owner {
                self.found[i].marks.push((at, PartMark::Link(k)));
            }
            return Frame::Link(display.then_some(k));
        }
        let Some(i) = owner else {
            return Frame::Link(None);
        };
        let mark = match out_of_workspace(link_type, dest) {
            Some(url) => PartMark::Url(url, CowStr::Borrowed("")),
            None => PartMark::Words(CowStr::Borrowed("")),
        };
        let marks = &mut self.found[i].marks;
        marks.push((at, mark));
        Frame::Marked(marks.len() - 1, embed)
    }

    /// Reads the tags and the bare addresses in the pending text.
    fn flush(&mut self) {
        let Some((at, owner)) = self.pending.take() else {
            return;
        };
        let src = self.src;
        if owner.is_some() || self.marked.is_some() {
            for url in addresses(src, at.clone()) {
                self.mark(&url, MarkKind::Link);
                let Some(owner) = owner else { continue };
                let mark = PartMark::Url(src[url.clone()].to_string(), CowStr::Borrowed(""));
                self.found[owner].marks.push((url, mark));
            }
        }
        for tag in tags(src, at) {
            self.mark(&tag, MarkKind::Tag);
            let name = &src[tag.start + 1..tag.end];
            if let Some(owner) = owner {
                let found = &mut self.found[owner];
                push_new(&mut found.tags, name.to_string());
                found.marks.push((tag, PartMark::Tag(name)));
            }
            self.tags.push(name.to_string());
        }
    }
}

/// Takes an embedded image's size out of its display.
fn unsize(link: &mut Link) {
    if link.embed
        && let Some(display) = &link.display
        && let (text, Some(_)) = sized(&link.target, display)
    {
        link.display = (!text.is_empty()).then(|| text.to_string());
    }
}

/// What a link or an image to `dest` has before its first `#`, and after it when it has one.
fn split_dest(link_type: LinkType, dest: &str) -> (&str, Option<&str>) {
    let dest = match link_type {
        // In a table `|` is written `\|`, and pulldown-cmark leaves the `\` on the target.
        LinkType::WikiLink { .. } => dest.strip_suffix('\\').unwrap_or(dest),
        _ => dest,
    };
    dest.split_once('#')
        .map_or((dest, None), |(t, s)| (t, Some(s)))
}

/// Where the target of the wikilink at `at` ends, its words starting at `opened`. A `[[` left open
/// reaches a `]]` further on, so `None` when what is between them is prose rather than a link's
/// words: it has a line break, a bracket in the target, or brackets after it that don't pair up,
/// whose `]]` closes one of those.
fn wikilink_target_end(
    src: &str,
    at: &Range<usize>,
    opened: usize,
    link_type: LinkType,
    dest: &str,
) -> Option<usize> {
    if !matches!(link_type, LinkType::WikiLink { .. }) {
        return None;
    }
    let closing = at.end.checked_sub("]]".len())?;
    let end = opened + split_dest(link_type, dest).0.len();
    let (target, tail) = (src.get(opened..end)?, src.get(end..closing)?);
    if src.get(opened..closing)?.contains(['\n', '\r']) || target.contains(['[', ']']) {
        return None;
    }
    let mut depth: isize = 0;
    for c in tail.chars() {
        match c {
            '[' => depth += 1,
            ']' => depth -= 1,
            _ => {}
        }
        if depth < 0 {
            return None;
        }
    }
    (depth == 0).then_some(end)
}

/// A link or an image to `dest` as a `Link` (on line 0, unresolved, with no display yet), and
/// whether the text inside it is its display. `None` when it leads out of the workspace or
/// nowhere.
pub(crate) fn as_link(link_type: LinkType, dest: &str, embed: bool) -> Option<(Link, bool)> {
    let (form, shown) = match link_type {
        LinkType::WikiLink { has_pothole } => (LinkForm::Wiki, has_pothole),
        LinkType::Autolink | LinkType::Email => return None,
        _ if has_scheme(dest) => return None,
        _ => (LinkForm::Markdown, true),
    };
    let read = |part: &str| match form {
        LinkForm::Wiki => part.to_string(),
        LinkForm::Markdown => percent_decoded(part),
    };
    let (target, subpath) = split_dest(link_type, dest);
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
        resolution: None,
        new_note: None,
    };
    Some((link, shown))
}

/// Where a link or an image to `dest` that `as_link` doesn't record leads: out of the workspace,
/// to its URL (`mailto:` for an email address), or nowhere (`None`), as `[words]()` does.
pub(crate) fn out_of_workspace(link_type: LinkType, dest: &str) -> Option<String> {
    if dest.trim_start_matches('#').is_empty() {
        return None;
    }
    Some(match link_type {
        LinkType::Email => format!("mailto:{dest}"),
        _ => dest.to_string(),
    })
}

/// An embed's size in pixels, as written: its width, and its height when it has one.
type Size<'a> = (&'a str, Option<&'a str>);

/// The text of an embed of `dest`, and its size when that is an image: a web address, whatever it
/// ends in, or a file with an image's extension.
pub(crate) fn sized<'a>(dest: &str, alt: &'a str) -> (&'a str, Option<Size<'a>>) {
    let web = ADDRESS.find(dest).is_some_and(|url| url.start() == 0);
    let extension = dest.rsplit_once('.').map(|(_, extension)| extension);
    if web || extension.and_then(image_mime).is_some() {
        split_size(alt)
    } else {
        (alt, None)
    }
}

/// An image's text and its size, written after the last `|`: `300` wide or `300x200`.
fn split_size(alt: &str) -> (&str, Option<Size<'_>>) {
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

/// Where the tags in `src[at]` are written: each `#name`, not after a word character or a `\`,
/// and not in a URL.
pub(crate) fn tags(src: &str, at: Range<usize>) -> impl Iterator<Item = Range<usize>> {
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

/// Where the web addresses written bare in `src[at]` are: `http://` or `https://`, case aside,
/// not after a letter or a digit, up to a space or a `<`, without the punctuation at the end.
pub(crate) fn addresses(src: &str, at: Range<usize>) -> impl Iterator<Item = Range<usize>> {
    ADDRESS
        .find_iter(&src[at.clone()])
        .filter_map(move |found| {
            let start = at.start + found.start();
            let before = src[..start].chars().next_back();
            if before.is_some_and(char::is_alphanumeric) {
                return None;
            }
            let mut url = found.as_str();
            // A `)` or a `]` is the address's own when it closes one opened in it.
            let closes = |url: &str, open: char, close: char| {
                url.ends_with(close) && url.matches(close).count() > url.matches(open).count()
            };
            while url.ends_with(['.', ',', ':', ';', '!', '?', '\'', '"', '*', '_', '~'])
                || closes(url, '(', ')')
                || closes(url, '[', ']')
            {
                url = &url[..url.len() - 1];
            }
            Some(start..start + url.len())
        })
}

static ADDRESS: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)https?://[\p{L}\p{N}][^\s<]*").expect("the web address pattern")
});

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
    links: &[Link],
) -> (Vec<Item>, Vec<Layout>) {
    let mut items: Vec<Item> = Vec::with_capacity(found.len());
    let mut layout: Vec<Layout> = Vec::with_capacity(found.len());
    let mut keys: Vec<String> = Vec::with_capacity(found.len());
    // A heading's path: the texts of the headings it is under, then its own.
    let mut paths: Vec<String> = Vec::with_capacity(found.len());
    let mut repeats: HashMap<(ItemKind, String), u32> = HashMap::new();
    let mut taken: HashSet<ItemId> = HashSet::new();
    // The note's items keep their parts together, each item where its own are.
    let mut maker = PartsMaker::new(links);
    let mut parted = Vec::new();
    for f in found {
        let list_item = f.level.is_none();
        let parts = Reading::of(lines.text, &f.words, list_item, f.marks, &mut maker);
        if !parts.parts.is_empty() {
            parted.push((items.len(), parts.parts.clone()));
        }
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
            lines: f.words.lines,
            written: parts.written,
            mask: parts.mask,
            after_checkbox: parts.after_checkbox,
            fields: parts.words,
            block_id: parts.block_at,
            line_end: parts.line_end,
            end: last,
        });
        let parent = f.parent.map(|p| items[p].id.clone());
        let section = f.section.map(|s| items[s].id.clone());
        let (times, slot) = times(
            parts.fields.get(fields::TIME),
            parts.fields.get(fields::NEXT),
        );
        let state = (parts.task).map(|c| Status::of(c).unwrap_or(Status::Todo));
        items.push(Item {
            id,
            rev: Rev::of(lines.text(f.line..end_line).as_bytes()),
            kind,
            path: path.clone(),
            line: f.line,
            end_line,
            text: parts.text,
            parts: Parts::default(),
            level: f.level,
            status: parts.task,
            done: state.map(Status::done),
            state,
            tick: None,
            day: parts.task.and(
                (parts.fields.get(fields::SCHEDULED))
                    .or(parts.fields.get(fields::DUE))
                    // Always a day: `Kind::read` holds nothing else in a day field.
                    .and_then(|day| Day::parse(day).ok()),
            ),
            times,
            slot,
            when: None,
            fields: parts.fields,
            problems: parts.problems,
            tags: f.tags,
            block_id: parts.block_id,
            parent,
            section,
        });
        if let Some(item) = items.last_mut() {
            item.when = crate::when::When::of(item);
            item.tick = crate::edit::tick(item);
        }
        keys.push(key);
        paths.push(heading_path);
    }
    // No note's parts reach the 4 GB `Kept::new` refuses, since its text is far under it. If they
    // did, its items would show as their text.
    if !parted.is_empty()
        && let Ok(kept) = maker.made()
    {
        for (i, at) in parted {
            items[i].parts = Parts::of(&kept, at);
        }
    }
    (items, layout)
}

/// The times a `time:` field holds, none without one, and the one the item is at: the one its
/// `next:` names, else the first.
fn times(time: Option<&String>, next: Option<&String>) -> (Vec<Slot>, Option<Slot>) {
    let times = time.and_then(|v| Slot::list(v)).unwrap_or_default();
    let slot = match next.and_then(|v| Slot::list(v)).as_deref() {
        Some([next]) if times.contains(next) => Some(next.clone()),
        _ => times.first().cloned(),
    };
    (times, slot)
}

/// What an item's words hold: the checkbox, the block id and a task's field words taken out, the
/// rest its text.
struct Reading {
    /// A list item's checkbox, when the item is a task.
    task: Option<char>,
    block_id: Option<String>,
    fields: BTreeMap<String, String>,
    problems: Vec<FieldProblem>,
    /// The words without the checkbox, every field word, read or not, and the block id: what
    /// keys the item, so that fixing a field doesn't change its id.
    text: String,
    /// Where `text` in parts is among its note's, empty when it is words alone (`Item::parts`).
    parts: Range<usize>,
    written: String,
    mask: String,
    after_checkbox: usize,
    words: Vec<fields::Word>,
    block_at: Option<Range<usize>>,
    line_end: usize,
}

impl Reading {
    /// The item's words, and its marks among them made into parts.
    fn of(
        src: &str,
        words: &Words,
        list_item: bool,
        marks: Vec<(Range<usize>, PartMark)>,
        maker: &mut PartsMaker,
    ) -> Reading {
        let (written, mask) = words.written(src);
        let mut task = None;
        let mut from = 0;
        if list_item && let Some(checkbox) = CHECKBOX.captures(&mask) {
            from = checkbox[0].len();
            task = checkbox[1].chars().next();
        }
        let mut to = mask.len();
        let mut block_id = None;
        let mut block_at = None;
        if let Some(id) = BLOCK_ID.captures(&mask[from..]) {
            to = from + id.get(0).map_or(0, |m| m.start());
            block_id = Some(id[1].to_string());
            block_at = Some(to..mask.len());
        }
        let first = words.lines.first().map_or(0, |line| line.len()).min(to);
        let (fields, found) = match task {
            Some(_) => {
                let at = from.min(first);
                fields::words(&mask[at..first], at)
            }
            None => Default::default(),
        };
        let mut cuts: Vec<Range<usize>> = (found.iter().map(|f| f.at.clone()))
            .chain(block_at.clone())
            .collect();
        if from > 0 {
            cuts.push(0..from);
        }
        let marks = (marks.into_iter())
            .map(|(at, mark)| (words.in_written(at.start)..words.in_written(at.end), mark))
            .collect();
        let (text, parts) = text_and_parts(&written, &mut cuts, marks, maker);
        let problems = (found.iter())
            .filter_map(|f| f.problem(&written, &fields))
            .collect();
        Reading {
            task,
            block_id,
            fields,
            problems,
            text,
            parts,
            line_end: mask[..first].trim_end().len().max(from.min(first)),
            written,
            mask,
            after_checkbox: from,
            words: found,
            block_at,
        }
    }
}

/// What `Words::written` puts for each byte of code, math, HTML and links, which no rule reads.
pub(crate) const HIDDEN: char = '\u{1}';

impl Words {
    /// The words as written, a space between lines, and the same with every byte of code,
    /// math, HTML and links `HIDDEN`. Byte offsets in the two agree.
    fn written(&self, src: &str) -> (String, String) {
        let mut hidden = self.hidden.clone();
        hidden.sort_by_key(|h| h.start);
        let (mut written, mut mask) = (String::new(), String::new());
        for (n, line) in self.lines.iter().enumerate() {
            if n > 0 {
                written.push(' ');
                mask.push(' ');
            }
            written.push_str(&src[line.clone()]);
            // A link or code can go on over a line break, and one can be inside another.
            let mut at = line.start;
            for h in &hidden {
                let (start, end) = (h.start.max(at), h.end.min(line.end));
                if start < end {
                    mask.push_str(&src[at..start]);
                    mask.extend(std::iter::repeat_n(HIDDEN, end - start));
                    at = end;
                }
            }
            mask.push_str(&src[at..line.end]);
        }
        (written, mask)
    }

    /// Where the note's byte `at`, among the words, is in `written`.
    fn in_written(&self, at: usize) -> usize {
        let mut start = 0;
        for line in &self.lines {
            if at <= line.end {
                return start + at.saturating_sub(line.start);
            }
            start += line.len() + 1;
        }
        start.saturating_sub(1)
    }
}

/// `[c]` opening a list item's words, then a space or nothing.
static CHECKBOX: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^\[([^\]])\](?:\s|$)").expect("the checkbox pattern"));

/// `^id` ending the words, after a space or alone.
static BLOCK_ID: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?:^|\s)\^([A-Za-z0-9-]+)\s*$").expect("the block id pattern"));

/// An item's text: `written` with `cuts` taken out, and each run of whitespace, a cut being one,
/// one space, none at the ends. With it, the text in parts: the words between `marks`, and the
/// part each mark is. A mark in a cut, or in another mark, is left out; no parts when none is left.
fn text_and_parts(
    written: &str,
    cuts: &mut [Range<usize>],
    mut marks: Vec<(Range<usize>, PartMark)>,
    parts: &mut PartsMaker,
) -> (String, Range<usize>) {
    cuts.sort_unstable_by_key(|cut| cut.start);
    marks.retain(|(at, _)| !cuts.iter().any(|c| c.start < at.end && at.start < c.end));
    marks.sort_unstable_by_key(|(at, _)| at.start);
    let kept = !marks.is_empty();
    // About as long as what the cuts leave: a run of whitespace in it makes it shorter.
    let cut: usize = cuts.iter().map(|cut| cut.len()).sum();
    let mut text = Spaced::new(written.len().saturating_sub(cut));
    // Where the words not yet read start in `written`, and those not yet in a part in the text.
    let (mut at, mut words) = (0, 0);
    let mut marks = marks.into_iter().peekable();
    // Each cut after the marks before it, then the marks after the last.
    for cut in cuts.iter().map(Some).chain([None]) {
        let before =
            |(mark, _): &(Range<usize>, PartMark)| cut.is_none_or(|cut| mark.start < cut.start);
        while let Some((mark, what)) = marks.next_if(before) {
            if mark.start < at {
                continue;
            }
            text.push(&written[at..mark.start]);
            text.space_out();
            parts.text(&text.out[words..]);
            parts.mark(&what);
            text.push(&written[mark.clone()]);
            words = text.out.len();
            at = mark.end;
        }
        if let Some(cut) = cut {
            if cut.start >= at {
                text.push(&written[at..cut.start]);
            }
            text.space = true;
            at = at.max(cut.end);
        }
    }
    text.push(&written[at..]);
    if kept {
        parts.text(&text.out[words..]);
    }
    (text.out, parts.item())
}

/// The parts of a note's items being made, one item's after another's (`Kept`).
struct PartsMaker<'l> {
    /// The note's links, which `PartMark::Link` names.
    links: &'l [Link],
    words: String,
    /// Each part, its words as where they are in `words`.
    parts: Vec<Part<Range<usize>>>,
    /// Where the parts of the item being made start.
    start: usize,
}

impl<'l> PartsMaker<'l> {
    fn new(links: &'l [Link]) -> PartsMaker<'l> {
        PartsMaker {
            links,
            words: String::new(),
            parts: Vec::new(),
            start: 0,
        }
    }

    /// Adds words to the item's parts: words next to words are one part, and no words are none.
    fn text(&mut self, text: &str) {
        if text.is_empty() {
            return;
        }
        if self.parts.len() > self.start
            && let Some(Part::Text { text: last }) = self.parts.last_mut()
            && last.end == self.words.len()
        {
            self.words.push_str(text);
            last.end = self.words.len();
            return;
        }
        let text = self.add(text);
        self.parts.push(Part::Text { text });
    }

    /// Adds the part a mark is.
    fn mark(&mut self, mark: &PartMark) {
        let part = match mark {
            PartMark::Code(code) => Part::Code {
                code: self.add(code),
            },
            PartMark::Tag(tag) => Part::Tag { tag: self.add(tag) },
            PartMark::Link(k) => self.link(&self.links[*k]),
            PartMark::Url(url, shown) => {
                let url = self.add(url);
                let shown = match shown.is_empty() {
                    true => url.clone(),
                    false => self.add(shown),
                };
                Part::Url { url, shown }
            }
            PartMark::Words(words) => return self.text(words),
        };
        self.parts.push(part);
    }

    /// A link in the mine, and the words it shows: its display, else its target and the heading
    /// or block it names (`Note › Heading`), a target shown with its heading kept once.
    fn link(&mut self, link: &Link) -> Part<Range<usize>> {
        let target = self.add(&link.target);
        let shown = match (link.display.as_deref(), &link.subpath) {
            (Some(display), _) if !display.is_empty() => self.add(display),
            (_, Some(sub)) if link.target.is_empty() => self.add(sub),
            (_, Some(sub)) => {
                self.words.push_str(" › ");
                self.words.push_str(sub);
                target.start..self.words.len()
            }
            (_, None) => target.clone(),
        };
        Part::Link {
            link: target,
            shown,
        }
    }

    /// `s` added to the words: where it is.
    fn add(&mut self, s: &str) -> Range<usize> {
        let start = self.words.len();
        self.words.push_str(s);
        start..self.words.len()
    }

    /// Ends the item's parts: where they are, for `Parts::of`.
    fn item(&mut self) -> Range<usize> {
        let start = self.start;
        self.start = self.parts.len();
        start..self.start
    }

    fn made(self) -> Result<Arc<Kept>, TryFromIntError> {
        Kept::new(self.words, self.parts)
    }
}

/// Text written with each run of whitespace one space, none at the ends.
struct Spaced {
    out: String,
    /// Whitespace since the last word, owed as one space before the next.
    space: bool,
}

impl Spaced {
    fn new(capacity: usize) -> Spaced {
        Spaced {
            out: String::with_capacity(capacity),
            space: false,
        }
    }

    fn push(&mut self, s: &str) {
        if s.starts_with(char::is_whitespace) {
            self.space = true;
        }
        let mut words = s.split_whitespace();
        if let Some(first) = words.next() {
            self.space_out();
            self.out.push_str(first);
            for word in words {
                self.out.push(' ');
                self.out.push_str(word);
            }
            self.space = s.ends_with(char::is_whitespace);
        }
    }

    /// The space owed, unless nothing is written yet.
    fn space_out(&mut self) {
        if std::mem::take(&mut self.space) && !self.out.is_empty() {
            self.out.push(' ');
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    fn read(text: &str) -> Note {
        note(&RelPath::new("Folder/Note.md").unwrap(), text)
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
            "- [x] Pay rent due:2026-05-01 priority:high #home done:2026-04-30 ^rent\n",
            "- [/] Call the landlord every:week-on-tuesday,friday\n",
            "- Plain item due:2026-05-01\n",
        ));
        let [rent, call, plain] = &note.items[..] else {
            panic!("{:#?}", note.items)
        };
        assert_eq!(rent.kind, ItemKind::Task);
        assert_eq!(rent.text, "Pay rent #home");
        let rent_fields = [
            ("due", "2026-05-01"),
            ("priority", "high"),
            ("done", "2026-04-30"),
        ];
        assert_eq!(rent.fields, fields(&rent_fields));
        assert_eq!(rent.tags, ["home"]);
        assert_eq!(rent.block_id.as_deref(), Some("rent"));
        assert_eq!(
            call.fields,
            fields(&[("every", "every week on tuesday, friday")]),
            "a rule held as lode repeat takes it"
        );
        assert_eq!(
            (plain.kind, plain.status, plain.state, plain.done),
            (ItemKind::ListItem, None, None, None)
        );
        assert_eq!(
            (plain.text.as_str(), plain.fields.len()),
            ("Plain item due:2026-05-01", 0),
            "only a task has fields"
        );

        let boxes = read("- [ ] a\n- [/] b\n- [x] c\n- [X] d\n- [-] e\n- [?] f\n");
        let statuses: Vec<_> = (boxes.items.iter())
            .map(|i| (i.kind, i.status, i.state, i.done))
            .collect();
        let task = |c, state, done| (ItemKind::Task, Some(c), Some(state), Some(done));
        assert_eq!(
            statuses,
            [
                task(' ', Status::Todo, false),
                task('/', Status::Doing, false),
                task('x', Status::Done, true),
                task('X', Status::Done, true),
                task('-', Status::Cancelled, true),
                task('?', Status::Todo, false),
            ],
            "every checkbox is a task, and a symbol that stands for no status is todo"
        );
    }

    #[test]
    fn a_field_is_a_word_of_a_tasks_first_line_that_lode_reads() {
        let note = read(concat!(
            "- [ ] due:2026-12-01 Pay early Note: call Bob https://example.com\n",
            "- [ ] Water due:friday due:2026-01-02 due:2026-01-03 Due:2026-01-04 priority:urgent\n",
            "- [ ] Read [[Guide|by due:2026-01-02 latest]]\tscheduled:2026-01-05\n",
            "- [ ] Two lines\n  due:2026-01-02\n",
        ));
        let read: Vec<_> = (note.items.iter())
            .map(|i| (i.text.as_str(), i.fields.clone()))
            .collect();
        assert_eq!(
            read,
            [
                (
                    "Pay early Note: call Bob https://example.com",
                    fields(&[("due", "2026-12-01")])
                ),
                ("Water Due:2026-01-04", fields(&[("due", "2026-01-02")])),
                (
                    "Read [[Guide|by due:2026-01-02 latest]]",
                    fields(&[("scheduled", "2026-01-05")])
                ),
                ("Two lines due:2026-01-02", fields(&[])),
            ],
            "a capital, a link and a second line are text, and no field word is"
        );
        let problems: Vec<_> = (note.items.iter())
            .flat_map(|i| &i.problems)
            .map(|p| (p.field.as_str(), p.word.as_str(), p.why.as_str()))
            .collect();
        assert_eq!(
            problems,
            [
                (
                    "due",
                    "due:friday",
                    "due is a day, YYYY-MM-DD, and \"friday\" isn't one"
                ),
                ("due", "due:2026-01-03", "due is written more than once"),
                (
                    "priority",
                    "priority:urgent",
                    "priority is highest, high, medium, low or lowest"
                ),
            ],
            "a value lode can't read and a name written again are the task's problems"
        );
    }

    #[test]
    fn times_of_day_are_read_from_the_time_field() {
        let note = read(concat!(
            "- [ ] Pills time:9:00,21:00 next:21:00 every:day\n",
            "- [ ] Meeting due:2026-12-10 time:14:00-15:30\n",
            "- [ ] Typo time:25:00\n",
            "- [ ] Moved time:09:00 next:21:00\n",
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
        let typo = &note.items[2];
        assert_eq!(
            (typo.text.as_str(), typo.problems[0].word.as_str()),
            ("Typo", "time:25:00"),
            "a time lode can't read is a problem, not text"
        );
    }

    #[test]
    fn ids_hold_across_a_tick_a_field_fixed_and_lines_added_above() {
        let before = read("# Home\n- [ ] Pay rent due:may\n  - [ ] Find the IBAN\n");
        let after = read(concat!(
            "Pushed down.\n\n",
            "# Home\n- [x] Pay rent due:2026-05-03 done:2026-05-02\n  - [ ] Find the IBAN\n",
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

    /// Each row: a note, its items as `text start-end` lines, and its links, tags and addresses.
    #[test]
    fn each_construct_reads_as_docs_mine_says() {
        let cases: [(&str, &[&str], &[&str]); 33] = [
            (
                "```\n- [ ] x [[x]] #x\n```\n`[[x]] #x` $[[x]] #x$ <!-- [[x]] #x -->\n",
                &[],
                &[],
            ),
            (
                "- [ ] a `due:2026-12-12 #x`\n",
                &["a `due:2026-12-12 #x` 0-1"],
                &[],
            ),
            // `$$` math: a block of its own, in a list item, in a quote, in code, never closed.
            ("$$\n- [ ] x\n$$\n- [ ] a\n", &["a 3-4"], &[]),
            (
                "- [ ] a\n  $$\n  - [ ] [[x]]\n\n  y\n  $$\n- [ ] b\n",
                &["a 0-6", "b 6-7"],
                &[],
            ),
            (
                "- [ ] a\n  $$ x\n\n- [ ] [[x]]\n  $$\n- [ ] b\n",
                &["a $$ x 0-2", "[[x]] $$ 3-5", "b 5-6"],
                &["x"],
            ),
            (
                "> > $$\n> > - [ ] x\n> > $$\n> > - [ ] a\n",
                &["a 3-4"],
                &[],
            ),
            (
                "> $$\n> - [ ] x\n\n- [ ] a\n\n$$\n",
                &["x 1-2", "a 3-4"],
                &[],
            ),
            (
                "```\n$$\n```\n- [ ] a $$x$$\n\n$$\n- [ ] x\n$$\n",
                &["a $$x$$ 3-4"],
                &[],
            ),
            ("$$ x\n- [ ] a\n", &["a 1-2"], &[]),
            // Any space can follow the `$$` that ends a block, and a block after it is still one.
            (
                "$$\na\n- [ ] x\n$$\u{a0}\n\n- [ ] a\n\n$$\nb\n- [ ] y\n$$\n",
                &["a 5-6"],
                &[],
            ),
            // A `$$` line that ends math among words, or a stray one, hides no task below it.
            (
                "- [ ] solve $$\n  x\n  $$\n- [ ] call the bank\n- [ ] solve again $$\n  y\n  $$\n",
                &[
                    "solve $$ x $$ 0-3",
                    "call the bank 3-4",
                    "solve again $$ y $$ 4-7",
                ],
                &[],
            ),
            (
                "The area is $$\nx = 1\n$$\n\n- [ ] pay\n\n$$\ny = 2\n$$\n",
                &["pay 4-5"],
                &[],
            ),
            (
                "$$\n- [ ] a\n\n`echo $$`\n\n$$\n- [ ] b\n\n```\n$$\n```\n\n$$\n- [ ] c\n\n$$5\n",
                &["a 1-2", "b 6-7", "c 13-14"],
                &[],
            ),
            (
                "- [ ] b\n$$x$$\n\n- [ ] a\n\n$$y$$\n",
                &["b $$x$$ 0-2", "a 3-4"],
                &[],
            ),
            // The `$$` that closes a pair opens no block, whatever is between or after the two.
            (
                "- [ ] solve $$\n  a\n  - b\n  $$\n- [ ] call the bank\n- [ ] solve again $$\n  y\n  $$\n- [ ] b\n",
                &[
                    "solve $$ a 0-2",
                    "b $$ 2-4",
                    "call the bank 4-5",
                    "solve again $$ y $$ 5-8",
                    "b 8-9",
                ],
                &[],
            ),
            (
                "- [ ] solve $$\n\n  a\n\n  $$\n- [ ] call the bank\n- [ ] solve again $$\n  y\n  $$\n- [ ] b\n",
                &[
                    "solve $$ 0-5",
                    "call the bank 5-6",
                    "solve again $$ y $$ 6-9",
                    "b 9-10",
                ],
                &[],
            ),
            (
                "$$\na\n+ b\n$$.\n\n- [ ] keep\n\n$$\ny = 2\n$$\n",
                &["b $$. 2-4", "keep 5-6"],
                &[],
            ),
            // One in a quote closes no block outside it, and `\$$` is none.
            ("$$\n- [ ] a\n> $$\n", &["a 1-2"], &[]),
            (
                "- [ ] dinner \\$$\n$$\n- [ ] x\n$$\n- [ ] a\n",
                &["dinner \\$$ 0-1", "a 4-5"],
                &[],
            ),
            // After a pair with a `$$` that can be a stray one, no block hides a task.
            (
                "- [ ] dinner $$\n\n$$\n- [ ] x\n$$\n\n- [ ] pay\n\n$$\n- [ ] y\n$$\n",
                &["dinner $$ 0-1", "x $$ 3-5", "pay 6-7", "y $$ 9-11"],
                &[],
            ),
            (
                "- [ ] solve $$\n\n  a\n\n  $$\n- [ ] call the bank\n\n$$\ny = 2\n",
                &["solve $$ 0-5", "call the bank 5-6"],
                &[],
            ),
            (
                "- [ ] dinner $$\n\n$$\nx\n$$\n\n- [ ] pay\n- [ ] lunch $$\n",
                &["dinner $$ 0-1", "pay 6-7", "lunch $$ 7-8"],
                &[],
            ),
            (
                "# Evening\n- [ ] dinner $$\n# Maths\n$$\ny = 2\n$$\n- [ ] call the bank\n$$\nz = 3\n$$\n",
                &[
                    "Evening 0-1",
                    "dinner $$ 1-2",
                    "Maths 2-3",
                    "call the bank $$ z = 3 $$ 6-10",
                ],
                &[],
            ),
            (
                "- [ ] dinner $$\n$$\ny\n$$\n- [ ] call\n\n$$\nz\n$$\n",
                &["dinner $$ $$ y $$ 0-4", "call 4-5"],
                &[],
            ),
            (
                "- [ ] solve\n  $$\n- [ ] call\n\n$$\ny\n$$\n\n- [ ] pay\n\n$$\nz\n$$\n",
                &["solve $$ 0-2", "call 2-3", "pay 8-9"],
                &[],
            ),
            (
                "- [ ] dinner $$ tip\n$$\ny\n$$\n- [ ] call\n\n$$\nz\n$$\n",
                &["dinner $$ tip $$ y $$ 0-4", "call 4-5"],
                &[],
            ),
            (
                "- [ ] dinner\n$$\n$$\ny\n$$\n- [ ] call\n\n$$\nz\n$$\n",
                &["dinner $$ $$ y $$ 0-5", "call 5-6"],
                &[],
            ),
            // An unclosed `$$` under a task isn't closed by one under a later or a nested task.
            (
                "- [ ] solve\n  $$\n  x = 1\n- [ ] call the bank\n- [ ] solve again\n  $$\n  y = 2\n  $$\n- [ ] pay\n",
                &[
                    "solve $$ x = 1 0-3",
                    "call the bank 3-4",
                    "solve again $$ y = 2 $$ 4-8",
                    "pay 8-9",
                ],
                &[],
            ),
            (
                "- [ ] solve\n  $$\n  x = 1\n  - [ ] sub\n    $$\n    y = 2\n    $$\n",
                &["solve $$ x = 1 0-3", "sub $$ y = 2 $$ 3-7"],
                &[],
            ),
            // `%%` is text, and on a line of its own no item's words.
            (
                "%%\n- [ ] a [[b]] #c\n%%\n",
                &["a [[b]] #c 1-2"],
                &["b", "#c"],
            ),
            (
                "- [ ] a\n  %%\n- [ ] b\n  c %%\n",
                &["a 0-2", "b c %% 2-4"],
                &[],
            ),
            (
                "- [ ] a https://x.org/a_b(c)#d. (HTTP://y.org)\n",
                &["a https://x.org/a_b(c)#d. (HTTP://y.org) 0-1"],
                &["https://x.org/a_b(c)#d", "HTTP://y.org"],
            ),
            (
                "- [ ] a xhttps://x.org https://\n",
                &["a xhttps://x.org https:// 0-1"],
                &[],
            ),
        ];
        for (text, items, found) in cases {
            let note = read(text);
            let line = |i: &Item| format!("{} {}-{}", i.text, i.line, i.end_line);
            let read: Vec<String> = note.items.iter().map(line).collect();
            assert_eq!(read, items, "{text}");
            let links = note.links.iter().map(|l| l.target.clone());
            let tags = note.tags.iter().map(|t| format!("#{t}"));
            let parts = note.items.iter().flat_map(|i| i.parts.iter());
            let urls = parts.filter_map(|part| match part {
                Part::Url { url, .. } => Some(url.to_string()),
                _ => None,
            });
            let read: Vec<String> = links.chain(tags).chain(urls).collect();
            assert_eq!(read, found, "{text}");
        }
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
    }

    #[test]
    fn an_items_parts_are_its_words_code_tags_and_links_in_and_out_of_the_mine() {
        let note = read(concat!(
            "- [ ] Read  [docs](https://example.com) and [[Tromsø]] #trip `[[not]]` due:2026-01-02 ^b1\n",
            "- [ ] Plain words due:2026-01-02 #42\n",
            "- [ ] ![[pic.png|300]] [[Note#Head]] [[#Local]] <https://x.org> <me@x.org> [gone]()\n",
            "- [ ] $[[m]]$ https://y.org/#frag [md](My%20Note.md#Sec)\n",
            "- [ ] [`c` x](https://x.org) [[Target|`c` x]]\n",
            "- [ ] [one\n  two](https://x.org) [[Target|one\n  two]]\n",
            "- [ ] [a $x$ b](https://x.org) [[Target|a $x$ b]]\n",
            "- [ ] ![The scale|300](https://example.com/scale) [The scale|300](https://x.org)\n",
            "# A [[Note|heading]] #h\n",
        ));
        let text = |text| Part::Text { text };
        let code = |code| Part::Code { code };
        let tag = |tag| Part::Tag { tag };
        let link = |link, shown| Part::Link { link, shown };
        let url = |url, shown| Part::Url { url, shown };
        let parts: Vec<Vec<_>> = note
            .items
            .iter()
            .map(|i| i.parts.iter().collect())
            .collect();
        assert_eq!(
            parts,
            [
                vec![
                    text("Read "),
                    url("https://example.com", "docs"),
                    text(" and "),
                    link("Tromsø", "Tromsø"),
                    text(" "),
                    tag("trip"),
                    text(" "),
                    code("[[not]]"),
                ],
                vec![],
                vec![
                    link("pic.png", "pic.png"),
                    text(" "),
                    link("Note", "Note › Head"),
                    text(" "),
                    link("", "Local"),
                    text(" "),
                    url("https://x.org", "https://x.org"),
                    text(" "),
                    url("mailto:me@x.org", "me@x.org"),
                    text(" gone"),
                ],
                vec![
                    text("$[[m]]$ "),
                    url("https://y.org/#frag", "https://y.org/#frag"),
                    text(" "),
                    link("My Note.md", "md"),
                ],
                vec![
                    url("https://x.org", "`c` x"),
                    text(" "),
                    link("Target", "`c` x")
                ],
                vec![
                    url("https://x.org", "one two"),
                    text(" "),
                    link("Target", "one two")
                ],
                vec![
                    url("https://x.org", "a $x$ b"),
                    text(" "),
                    link("Target", "a $x$ b")
                ],
                vec![
                    url("https://example.com/scale", "The scale"),
                    text(" "),
                    url("https://x.org", "The scale|300")
                ],
                vec![text("A "), link("Note", "heading"), text(" "), tag("h")],
            ],
            "code and math hold no link or tag, a URL's # is no tag, an image's size is not shown, and the words read as `text` has them"
        );
    }

    #[test]
    fn an_embedded_images_size_is_not_its_display() {
        let note = read(concat!(
            "![[scale.png|360]] ![[map.jpg|Map|360x200]] ![Chart|120](chart.svg)\n",
            "![[Other note|360]] [[scale.png|360]] ![[photo.png|Big]] ![[../Maps/map.png|300]]\n",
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
                Some("Big"),
                None
            ]
        );
    }

    /// Each mark as the editor finds it, by UTF-16 units, with its kind.
    #[test]
    fn marks_say_where_an_editor_finds_what_lode_reads() {
        use MarkKind::{Code, Field, Heading, Ignored, Link, Marker, Tag};
        let cases: &[(&str, &[(&str, MarkKind)])] = &[
            (
                "\u{feff}---\ntags: [a]\n---\n🌋 Hawaiʻi #ʻaʻā 🌋 [[Kīlauea|🌋]] end\n",
                &[
                    ("\u{feff}---\ntags: [a]\n---", Ignored),
                    ("#ʻaʻā", Tag),
                    ("[[Kīlauea|🌋]]", Link),
                ],
            ),
            (
                "# Day #trip\r\n\r\nLater `x`\r\n=====\r\nEnd\r\n",
                &[
                    ("# Day #trip", Heading),
                    ("#trip", Tag),
                    ("Later `x`\r\n=====", Heading),
                    ("`x`", Code),
                ],
            ),
            (
                "![[m.png|300]] [`a`](b.md) <https://x.org> https://y.org/#z.\n",
                &[
                    ("![[m.png|300]]", Link),
                    ("[`a`](b.md)", Link),
                    ("`a`", Code),
                    ("<https://x.org>", Link),
                    ("https://y.org/#z", Link),
                ],
            ),
            (
                "- [ ] 🌋 due:2026-12-28 priority:high due:friday #a\n\t- [x] b done:2026-12-28 ^id\n",
                &[
                    ("[ ]", Marker),
                    ("due:2026-12-28", Field),
                    ("priority:high", Field),
                    ("#a", Tag),
                    ("[x]", Marker),
                    ("done:2026-12-28", Field),
                ],
            ),
            (
                "- [ ]\n- due:2026-12-28\n\ndue:2026-12-28\n",
                &[("[ ]", Marker)],
            ),
            (
                "- [ ] `#a [[b]] due:2026-12-28`\n\n```md\n# c #d [[e]]\n- [ ] f\n```\n\n    #g\n",
                &[
                    ("[ ]", Marker),
                    ("`#a [[b]] due:2026-12-28`", Code),
                    ("```md\n# c #d [[e]]\n- [ ] f\n```", Code),
                    ("#g", Code),
                ],
            ),
            (
                "$$\n#a [[b]]\n$$\n\n$#c$ <!-- #d --> \\#e #42\n\n%%\n\n<!--\n\n[[f]]\n-->\n",
                &[
                    ("$$\n#a [[b]]\n$$", Ignored),
                    ("$#c$", Ignored),
                    ("<!-- #d -->", Ignored),
                    ("<!--\n\n[[f]]\n-->", Ignored),
                ],
            ),
            // Frontmatter and math never closed hide nothing.
            ("---\n[[a]]\n\n$$\n#b\n", &[("[[a]]", Link), ("#b", Tag)]),
        ];
        for (text, want) in cases {
            let units: Vec<u16> = text.encode_utf16().collect();
            let found = marks(text);
            let read: Vec<_> = (found.iter())
                .map(|m| (String::from_utf16(&units[m.from..m.to]).unwrap(), m.kind))
                .collect();
            let want: Vec<_> = want.iter().map(|(s, k)| (s.to_string(), *k)).collect();
            assert_eq!(read, want, "{text:?}");
            assert!(found.is_sorted_by_key(|m| m.from), "{text:?}");
        }
    }

    #[test]
    fn a_wikilinks_mark_says_where_its_target_ends() {
        let text = "🌋 [[a]] ![[b.png|300]] [[c#d|e]] [[f|g [h] i]] [[#j]] [klmn] https://n.org\n\n\
                    [klmn]: r\n\n| [[o\\|p]] | q |\n| --- | --- |\n";
        let units: Vec<u16> = text.encode_utf16().collect();
        let to_target = |m: Mark| String::from_utf16(&units[m.from..m.target_end?]).ok();
        let found: Vec<_> = marks(text).into_iter().filter_map(to_target).collect();
        assert_eq!(found, ["[[a", "![[b.png", "[[c", "[[f", "[[", "[[o"]);
        // Read as a link, but one that runs over a line break or to another bracket's `]]`.
        let prose = [
            "[[a\nb]]",
            "[[a | b\nc]]",
            "[[a [b]]]",
            "[[a #b [c]]]",
            "[[a | b [c [0]]]",
            "[[a | b] [c]]",
        ];
        for text in prose {
            let found: Vec<_> = marks(text).iter().map(|m| (m.kind, m.target_end)).collect();
            assert_eq!(found, [(MarkKind::Link, None)], "{text:?}");
        }
    }

    /// Each line that moved, and what is before each place an item's words end on its line.
    #[test]
    fn a_caret_follows_its_item_and_stays_out_of_the_fields_that_end_its_line() {
        type Case<'a> = (&'a str, &'a str, &'a [(u32, u32)], &'a [&'a str]);
        let cases: &[Case] = &[
            // A task ticked, moved up and one written after it, whichever ending each text has.
            (
                "- [x] Read 3 done:2026-12-28\r\n- [ ] Read 4\r\n",
                "- [x] Read 4 done:2026-12-28\n- [ ] Read 5\n",
                &[(1, 0)],
                &["- [x] Read 4"],
            ),
            // The second line goes with its task, and onto its last when there is no second any more.
            (
                "# Trip\n- [ ] Pack\n  the car\n",
                "# Trip\n\n- [ ] Boots\n- [x] Pack\n  the car\n",
                &[(0, 0), (1, 3), (2, 4)],
                &[],
            ),
            (
                "- [ ] Pack\n  the car",
                "- [ ] Pack the car",
                &[(0, 0), (1, 0)],
                &[],
            ),
            // A task with no words yet is not the next one with none.
            ("- [ ] \n", "- [ ] Milk\n- [ ] \n", &[], &[]),
            // Every field that ends the line, and a block id, counted as an editor counts them.
            (
                "",
                "🌋\r\n\r\n- [ ] 🌋 due:2026-12-30\tevery:week ^a\r\n- Plain ^b\r\n",
                &[],
                &["- [ ] 🌋", "- Plain"],
            ),
            // No words before the field, words or a space after it, and one the task doesn't hold.
            (
                "",
                "- [ ] due:2026-12-30\n- [ ] due:2026-12-30 Go\n- [ ] Go due:2026-12-30 \n- [ ] Go due:soon\n",
                &[],
                &[],
            ),
        ];
        for (was, now, moved, ends) in cases {
            let found = follow(&RelPath::new("n.md").unwrap(), was, now);
            let lines: Vec<_> = found.moved.iter().map(|m| (m.was, m.now)).collect();
            assert_eq!(lines, *moved, "{now:?}");
            let units: Vec<u16> = now.replace("\r\n", "\n").encode_utf16().collect();
            let before = |&end: &usize| String::from_utf16(&units[..end]).unwrap();
            let read: Vec<_> = found.ends.iter().map(before).collect();
            let read: Vec<_> = read.iter().filter_map(|text| text.lines().last()).collect();
            assert_eq!(read, *ends, "{now:?}");
        }
    }

    /// `blocks` blanks math byte for byte, so what pulldown-cmark reads has the note's length but
    /// not its characters' boundaries.
    #[test]
    fn a_note_of_math_and_wide_characters_reads_without_a_panic() {
        let check = |text: &str| {
            let path = RelPath::new("n.md").unwrap();
            let reads = std::panic::catch_unwind(|| (marks(text), follow(&path, text, text)));
            assert!(reads.is_ok(), "{text:?}");
        };
        // Text read from inside a blanked character, and a Unicode space after a block (#769).
        check("$$\nx$$\n\t$$\n\t🌋$$\n\tx");
        check("$$\n∑∫$$\u{a0}");
        let pieces = [
            "$$", "$$", "\n", "\n", "∑∫", "é", "🌋", "\u{a0}", "\u{2028}", "\u{3000}", " ", "    ",
            "\t", "> ", "- [ ] ", "<!--", "-->", "%%", "`", "#x",
        ];
        // The same notes each run.
        let mut seed = 783_u32;
        let mut below = |n: usize| {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            (seed >> 16) as usize % n
        };
        for _ in 0..20_000 {
            let len = 4 + below(12);
            let text: String = (0..len).map(|_| pieces[below(pieces.len())]).collect();
            check(&text);
        }
    }

    #[test]
    fn frontmatter_gives_properties_and_tags() {
        let note = read(concat!(
            "---\ntags: [project, \"#work/q3\"]\nrating: 5\n---\n",
            "# Plan #draft #project\n",
        ));
        assert_eq!(note.tags, ["project", "work/q3", "draft"]);
        assert_eq!(note.properties["rating"], 5);
        assert_eq!((note.title.as_str(), note.items[0].line), ("Note", 4));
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
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../example-mine");
        let mut notes = BTreeMap::new();
        for entry in walkdir::WalkDir::new(&root) {
            let entry = entry.unwrap();
            let Some(path) = RelPath::from_fs(&root, entry.path()) else {
                continue;
            };
            if path.extension() == Some("md") {
                let text = std::fs::read_to_string(entry.path()).unwrap();
                notes.insert(path.to_string(), note(&path, &text));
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
                    fields(&[("every", "every week"), ("scheduled", "2026-11-09")])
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
