//! The two blocks docs/mine.md has and pulldown-cmark doesn't: `$$` math over several lines, and
//! a line that holds only `%%`. pulldown-cmark reads both as a paragraph's words, so a list item
//! above takes them in, and a `- [ ]` line inside math is a task.
//!
//! pulldown-cmark is given the note with the first line of each as an empty heading, `##`, which
//! ends a paragraph wherever it stands, and the rest of the math blank. Nothing changes length,
//! so its events are where the note has them.

use crate::parse::OPTIONS;
use pulldown_cmark::{CowStr, Event, Parser, Tag, TagEnd};
use regex::Regex;
use std::ops::Range;
use std::sync::LazyLock;

/// A line that holds only `%%`, after its indentation and a quote's `>`.
static PERCENTS: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?m)^[ \t>]*(%%)[ \t\r]*$").expect("the %% pattern"));

/// A `$$`, or a `\` escape: the `$` of `\$` is no part of one.
static DOLLARS: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"\\.|\$\$").expect("the $$ pattern"));

/// A note's body that holds one of these blocks.
pub(crate) struct Masked<'t> {
    body: &'t str,
    /// `body` as pulldown-cmark is given it.
    mask: String,
    /// Where each math block is, in order, and what is between its `$$`.
    math: Vec<(Range<usize>, CowStr<'t>)>,
}

impl<'t> Masked<'t> {
    /// `None` when `body` holds neither block: pulldown-cmark reads it as it is.
    pub fn of(body: &'t str) -> Option<Masked<'t>> {
        if !body.contains("%%") && !body.contains("$$") {
            return None;
        }
        let mut base = body.to_string();
        for percents in PERCENTS.captures_iter(body).filter_map(|line| line.get(1)) {
            base.replace_range(percents.range(), "##");
        }
        let dollars: Vec<usize> = DOLLARS
            .find_iter(body)
            .filter(|m| m.as_str() == "$$")
            .map(|m| m.start())
            .collect();
        let mut skipped = Vec::new();
        let (mask, math) = loop {
            let mut mask = base.clone();
            let mut math = Vec::new();
            // What pulldown-cmark reads in `mask`, asked only when there is a `$$`.
            let mut read: Option<Read> = None;
            // Every `$$` opens or closes a pair, in order, so one that closes never opens a block.
            let mut open = None;
            let mut stray = None;
            for &at in &dollars {
                if skipped.contains(&at) {
                    continue;
                }
                let seen = read.get_or_insert_with(|| Read::of(&mask));
                if seen.raw.iter().any(|raw| raw.contains(&at)) {
                    continue;
                }
                let Some(start) = open.take() else {
                    open = Some(at);
                    continue;
                };
                if stray.is_none()
                    && !starts_line(body, start)
                    && has_blank_line(&body[start + 2..at])
                {
                    stray = Some(start);
                }
                let Some((inside, blank)) = block(body, start, at) else {
                    continue;
                };
                let end = at + 2;
                // The closing `$$` can have been read as the start of math that runs on past it.
                let past = |at: &Range<usize>| (start..end).contains(&at.start) && at.end > end;
                let stale = seen.math.iter().any(past);
                mask.replace_range(start..end, &blank);
                math.push((start..end, inside.into()));
                if stale {
                    read = None;
                }
            }
            if open.is_some()
                && let Some(at) = stray
            {
                skipped.push(at);
                continue;
            }
            break (mask, math);
        };
        (mask != body).then_some(Masked { body, mask, math })
    }

    /// pulldown-cmark's events for the body, each of these blocks an HTML block that holds a
    /// paragraph of its own: no item's words, and shown as written.
    pub fn events(&self) -> Vec<(Event<'t>, Range<usize>)> {
        let mut events = Vec::new();
        for (event, at) in Parser::new_ext(&self.mask, OPTIONS).into_offset_iter() {
            match event {
                Event::Start(Tag::Heading { .. }) if self.masks(at.start) => {
                    let math = self.math.iter().find(|(math, _)| math.start == at.start);
                    let (block, at) = match math {
                        Some((at, inside)) => (Event::DisplayMath(inside.clone()), at.clone()),
                        None => (Event::Text("%%".into()), at.start..at.start + 2),
                    };
                    events.push((Event::Start(Tag::HtmlBlock), at.clone()));
                    events.push((Event::Html("<p>".into()), at.clone()));
                    events.push((block, at));
                }
                Event::End(TagEnd::Heading(_)) if self.masks(at.start) => {
                    events.push((Event::Html("</p>\n".into()), at.clone()));
                    events.push((Event::End(TagEnd::HtmlBlock), at));
                }
                event => events.push((self.written(event, &at), at)),
            }
        }
        events
    }

    /// Whether the heading at `at` stands for one of these blocks.
    fn masks(&self, at: usize) -> bool {
        self.mask[at..].starts_with('#') && !self.body[at..].starts_with('#')
    }

    /// `event` with its text as the note has it: code and HTML can hold a `%%` line.
    fn written(&self, event: Event<'_>, at: &Range<usize>) -> Event<'t> {
        let text = |text: CowStr<'_>| -> CowStr<'t> {
            if self.mask[at.clone()] == *text {
                CowStr::Borrowed(&self.body[at.clone()])
            } else {
                text.into_static()
            }
        };
        match event {
            Event::Text(s) => Event::Text(text(s)),
            Event::Html(s) => Event::Html(text(s)),
            Event::InlineHtml(s) => Event::InlineHtml(text(s)),
            event => event.into_static(),
        }
    }
}

/// Where pulldown-cmark reads what a `$$` can be part of.
struct Read {
    /// Code and HTML, in which `$$` opens and closes nothing.
    raw: Vec<Range<usize>>,
    /// `$$` math within a paragraph.
    math: Vec<Range<usize>>,
}

impl Read {
    fn of(text: &str) -> Read {
        let (mut raw, mut math) = (Vec::new(), Vec::new());
        for (event, at) in Parser::new_ext(text, OPTIONS).into_offset_iter() {
            match event {
                Event::Start(Tag::CodeBlock(_) | Tag::HtmlBlock)
                | Event::Code(_)
                | Event::InlineHtml(_) => raw.push(at),
                Event::DisplayMath(_) => math.push(at),
                _ => {}
            }
        }
        Read { raw, math }
    }
}

/// The math block that the pair of `$$` at `open` and `close` is: what is between them, and the
/// block as pulldown-cmark is given it. `None` when the pair is no block, and its lines are read
/// as any others: the first doesn't start its line, the second doesn't end a later one as many
/// quotes deep, a line between them is out of the quotes, or code between them holds a `$$`, so
/// that either could be a stray one.
fn block(body: &str, open: usize, close: usize) -> Option<(String, String)> {
    let line = body[..open].rfind('\n').map_or(0, |end| end + 1);
    let before = &body[line..open];
    let between = &body[open + 2..close];
    let (_, last) = between.rsplit_once('\n')?;
    let after = body[close + 2..].lines().next().unwrap_or_default();
    let quotes = depth(before);
    if !before.trim_start_matches([' ', '\t', '>']).is_empty()
        || !after.trim().is_empty()
        || depth(last) != quotes
        || between.contains("$$")
    {
        return None;
    }
    // `##`, then spaces, with the line breaks and the `>`s that keep the lines in their quotes.
    let (mut inside, mut blank) = (String::new(), String::from("##"));
    for (n, line) in between.split('\n').enumerate() {
        let mut words = line;
        if n > 0 {
            words = unquoted(line, quotes)?;
            inside.push('\n');
            blank.push('\n');
        }
        inside.push_str(words);
        blank.push_str(&line[..line.len() - words.len()]);
        blank.extend(std::iter::repeat_n(' ', words.len()));
    }
    blank.push_str("  ");
    Some((inside, blank))
}

/// Whether `at` starts its line, after spaces, tabs and any `>` quotes.
fn starts_line(body: &str, at: usize) -> bool {
    let line = body[..at].rfind('\n').map_or(0, |end| end + 1);
    body[line..at]
        .trim_start_matches([' ', '\t', '>'])
        .is_empty()
}

/// Whether `between` holds a blank line (only spaces, tabs, `>` or `\r`) between its first and
/// last lines.
fn has_blank_line(between: &str) -> bool {
    let mut lines = between.split('\n');
    lines.next();
    lines.next_back();
    lines.any(|line| line.trim_matches([' ', '\t', '>', '\r']).is_empty())
}

/// How many quotes deep `line` is: the `>`s it starts with.
fn depth(line: &str) -> usize {
    let words = line.trim_start_matches([' ', '\t', '>']);
    line[..line.len() - words.len()].matches('>').count()
}

/// `line` after the `>`s of the `quotes` quotes it is in, or `None` when it is in fewer.
fn unquoted(line: &str, quotes: usize) -> Option<&str> {
    (0..quotes).try_fold(line, |rest, _| {
        rest.trim_start_matches([' ', '\t']).strip_prefix('>')
    })
}
