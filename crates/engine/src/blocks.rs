//! The two blocks docs/mine.md has and pulldown-cmark doesn't: `$$` math over several lines, and
//! a line that holds only `%%`. pulldown-cmark reads both as a paragraph's words, so a list item
//! above takes them in, and a `- [ ]` line inside math is a task.
//!
//! pulldown-cmark is given the note with the first line of each as an empty heading, `##`, which
//! ends a paragraph wherever it stands, and the rest of the math blank. Nothing changes length,
//! so its events are where the note has them, but blanked words lose their characters'
//! boundaries: a range of the one text can start or end inside a character of the other.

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
        let mut mask = body.to_string();
        for percents in PERCENTS.captures_iter(body).filter_map(|line| line.get(1)) {
            mask.replace_range(percents.range(), "##");
        }
        let mut math = Vec::new();
        // What pulldown-cmark reads in `mask`, asked only when there is a `$$`.
        let mut read: Option<Read> = None;
        // Every `$$` opens or closes a pair, in order, so one that closes never opens a block.
        let mut open = None;
        let dollars = DOLLARS.find_iter(body).filter(|m| m.as_str() == "$$");
        for at in dollars.map(|m| m.start()) {
            let seen = read.get_or_insert_with(|| Read::of(&mask));
            if seen.raw.iter().any(|raw| raw.contains(&at)) {
                continue;
            }
            let Some(start) = open.take() else {
                open = Some(at);
                continue;
            };
            let end = at + 2;
            if let Some((inside, blank)) = block(body, start, at) {
                // The closing `$$` can have been read as the start of math that runs on past it.
                let past = |at: &Range<usize>| (start..end).contains(&at.start) && at.end > end;
                let stale = seen.math.iter().any(past);
                let block = start..start + blank.len();
                mask.replace_range(block.clone(), &blank);
                math.push((block, inside.into()));
                if stale {
                    read = None;
                }
            } else if !(one_line(&body[start + 2..at]) && seen.math.contains(&(start..end))) {
                // Neither a block nor math on one line: one of the two can be a stray `$$`, so
                // which of those after it open and which close is a guess, and a wrong one hides
                // the tasks between two blocks.
                break;
            }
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
        let hash = |text: &str| text.as_bytes().get(at) == Some(&b'#');
        hash(&self.mask) && !hash(self.body)
    }

    /// `event` with its text as the note has it: code and HTML can hold a `%%` line.
    fn written(&self, event: Event<'_>, at: &Range<usize>) -> Event<'t> {
        let text = |text: CowStr<'_>| -> CowStr<'t> {
            match self.body.get(at.clone()) {
                Some(written) if self.mask[at.clone()] == *text => CowStr::Borrowed(written),
                _ => text.into_static(),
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
/// block as pulldown-cmark is given it. `None` when the pair is no block: the first doesn't start
/// its line, the second doesn't end a later one as many quotes deep and exactly as far in, a line
/// between them is out of the quotes or less far in, only blank lines are between them, or code
/// between them holds a `$$`. The space after the second is in the block: Markdown reads a Unicode
/// one as a word.
fn block(body: &str, open: usize, close: usize) -> Option<(String, String)> {
    let line = body[..open].rfind('\n').map_or(0, |end| end + 1);
    let before = &body[line..open];
    let between = &body[open + 2..close];
    let (_, last) = between.rsplit_once('\n')?;
    let after = body[close + 2..].lines().next().unwrap_or_default();
    let (quotes, indent) = lead(before);
    if !before.trim_start_matches([' ', '\t', '>']).is_empty()
        || !after.trim().is_empty()
        || lead(last) != (quotes, indent)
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
            // A `>` past the block's quotes is one of the line's words, not its indentation.
            let space = words.len() - words.trim_start_matches([' ', '\t']).len();
            if !words.trim().is_empty() && lead(&words[..space]).1 < indent {
                return None;
            }
            inside.push('\n');
            blank.push('\n');
        }
        inside.push_str(words);
        blank.push_str(&line[..line.len() - words.len()]);
        blank.extend(std::iter::repeat_n(' ', words.len()));
    }
    blank.extend(std::iter::repeat_n(' ', "$$".len() + after.len()));
    (!inside.trim().is_empty()).then_some((inside, blank))
}

/// Whether `between`, what a pair of `$$` holds, is on one line and not blank.
fn one_line(between: &str) -> bool {
    !between.contains('\n') && !between.trim().is_empty()
}

/// How many quotes deep `line` is, the `>`s it starts with, and how many columns in from the last
/// of them its words are, a tab going on to the next multiple of four.
fn lead(line: &str) -> (usize, usize) {
    let words = line.trim_start_matches([' ', '\t', '>']);
    let lead = line[..line.len() - words.len()].chars();
    lead.fold((0, 0), |(quotes, indent), c| match c {
        '>' => (quotes + 1, 0),
        '\t' => (quotes, indent / 4 * 4 + 4),
        _ => (quotes, indent + 1),
    })
}

/// `line` after the `>`s of the `quotes` quotes it is in, or `None` when it is in fewer.
fn unquoted(line: &str, quotes: usize) -> Option<&str> {
    (0..quotes).try_fold(line, |rest, _| {
        rest.trim_start_matches([' ', '\t']).strip_prefix('>')
    })
}
