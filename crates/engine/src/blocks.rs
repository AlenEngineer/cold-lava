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

/// A line that starts with `$$`, after its indentation and a quote's `>`.
static DOLLARS: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?m)^[ \t>]*\$\$.*$").expect("the $$ pattern"));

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
        let mut mask = body.to_string();
        for percents in PERCENTS.captures_iter(body).filter_map(|line| line.get(1)) {
            mask.replace_range(percents.range(), "##");
        }
        let mut math = Vec::new();
        let mut raw = verbatim(&mask);
        let mut from = 0;
        while let Some(line) = DOLLARS.find_at(body, from) {
            from = line.end();
            let block = line.as_str().trim_start_matches([' ', '\t', '>']);
            let start = line.end() - block.len();
            let quoted = body[line.start()..start].contains('>');
            // `$$x$$` on one line is math among words, which pulldown-cmark reads.
            if block[2..].contains("$$") || raw.iter().any(|at| at.contains(&start)) {
                continue;
            }
            let Some(end) = closed(body, line.end(), quoted) else {
                continue;
            };
            mask.replace_range(start..end, &blank(&body[start..end], quoted));
            let inside = &body[start + 2..end];
            let inside = inside.strip_suffix("$$").unwrap_or(inside);
            let inside: CowStr<'t> = match quoted {
                true => inside.replace("\n>", "\n").into(),
                false => inside.into(),
            };
            math.push((start..end, inside));
            // Code that seemed to start inside the math may have run on past it.
            if raw.iter().any(|at| (start..end).contains(&at.start)) {
                raw = verbatim(&mask);
            }
            from = end;
        }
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

/// Where pulldown-cmark reads code blocks and HTML in `text`, in which `$$` starts no math.
fn verbatim(text: &str) -> Vec<Range<usize>> {
    let events = Parser::new_ext(text, OPTIONS).into_offset_iter();
    let raw = events.filter(|(event, _)| {
        matches!(
            event,
            Event::Start(Tag::CodeBlock(_) | Tag::HtmlBlock) | Event::InlineHtml(_)
        )
    });
    raw.map(|(_, at)| at).collect()
}

/// The end of the math block whose first line ends at `first`: that of the next line that holds
/// `$$`. `None` when no line does, or the quote the block is in ends before it.
fn closed(body: &str, first: usize, quoted: bool) -> Option<usize> {
    let mut lines = body[first..].split_inclusive('\n');
    let mut at = first + lines.next()?.len();
    for line in lines {
        if quoted && !line.trim_start().starts_with('>') {
            return None;
        }
        if line.contains("$$") {
            return Some(at + line.trim_end().len());
        }
        at += line.len();
    }
    None
}

/// A math block as pulldown-cmark is given it: `##`, then spaces, with its line breaks and the
/// `>`s that keep its lines in a quote.
fn blank(block: &str, quoted: bool) -> String {
    let mut out = String::with_capacity(block.len());
    out.push_str("##");
    let mut quote = false;
    for c in block.chars().skip(2) {
        match c {
            '\n' => {
                quote = quoted;
                out.push(c);
            }
            '>' if quote => out.push(c),
            _ => {
                quote &= c.is_whitespace();
                out.extend(std::iter::repeat_n(' ', c.len_utf8()));
            }
        }
    }
    out
}
