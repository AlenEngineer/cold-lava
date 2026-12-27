//! A note as HTML for reading (`Rendered`).
//!
//! The note is read by `parse`'s rules, so a task or a heading carries the id `parse` gave it,
//! a link leads where the note's `Link` does, and a tag is where `parse` reads one, written as
//! `<a class="tag" data-tag="name">`. A task's fields, where `parse` reads them, are each in a
//! `<span class="task-field" data-field="name">`, so a client can show them its own way. The page, the note's own
//! HTML in it, is then cleaned to what a reader needs.

use crate::model::{Item, ItemKind, RelPath, Rendered, Resolution};
use crate::parse::{self, Lines};
use crate::resolve;
use crate::workspace::Workspace;
use pulldown_cmark::{CowStr, Event, LinkType, Tag, TagEnd, html};
use serde_json::Value;
use std::iter::Peekable;
use std::ops::Range;
use std::slice;
use std::sync::LazyLock;

/// The note at `path` as it is on disk now. `None` when there's no note there.
pub fn note(ws: &Workspace, path: &RelPath) -> Option<Rendered> {
    let text = ws.text(path)?;
    let (note, layout) = parse::read(path, &text);
    let held = |layout: &parse::Layout| {
        let fields = layout.fields.iter().filter(|f| f.held());
        fields
            .map(|f| (f.name, layout.in_note(&f.at)))
            .collect::<Vec<_>>()
    };
    let mut fields: Vec<(&str, Range<usize>)> = layout.iter().flat_map(held).collect();
    fields.sort_by_key(|(_, at)| at.start);
    let page = Page {
        ws,
        path,
        src: &text,
        lines: Lines::new(&text),
        items: note.items.iter().peekable(),
        out: Vec::new(),
        text: Vec::new(),
        verbatim: 0,
        checkbox: None,
        cut: None,
        fields: &fields,
    };
    let html = page.html();
    Some(Rendered {
        path: path.clone(),
        rev: note.rev,
        html: CLEAN.clean(&html).to_string(),
    })
}

/// The images a page shows, by extension, with their MIME types.
const IMAGES: [(&str, &str); 8] = [
    ("avif", "image/avif"),
    ("bmp", "image/bmp"),
    ("gif", "image/gif"),
    ("jpeg", "image/jpeg"),
    ("jpg", "image/jpeg"),
    ("png", "image/png"),
    ("svg", "image/svg+xml"),
    ("webp", "image/webp"),
];

/// The MIME type of the file at `path`, when a page shows it as an image.
pub fn image_type(path: &RelPath) -> Option<&'static str> {
    image_mime(path.extension()?)
}

/// The MIME type of the images with this extension, case aside.
pub(crate) fn image_mime(extension: &str) -> Option<&'static str> {
    let image = (IMAGES.iter()).find(|(e, _)| e.eq_ignore_ascii_case(extension));
    image.map(|(_, mime)| *mime)
}

/// The biggest image a page shows, in bytes, and so the biggest one lode adds to a mine: each goes
/// to the page whole, as a `data:` URL.
pub const IMAGE_LIMIT: usize = 16 << 20;

/// Why an image over `IMAGE_LIMIT` isn't added or shown.
pub fn over_limit() -> String {
    format!("the image is over {} MB", IMAGE_LIMIT >> 20)
}

/// The extension of a new image of the type `mime`, whatever follows its `;`: `name`'s when that is
/// one of the type's. `name` alone says the type when `mime` says none. `None` when a page doesn't
/// show it as an image.
pub(crate) fn image_extension(mime: &str, name: &str) -> Option<&'static str> {
    let mime = mime.split(';').next().unwrap_or_default().trim();
    let extension = name.rsplit_once('.').map_or("", |(_, e)| e.trim());
    let named = (IMAGES.iter()).find(|(e, _)| e.eq_ignore_ascii_case(extension));
    let image = if mime.is_empty() || mime.eq_ignore_ascii_case("application/octet-stream") {
        named
    } else {
        let typed = |image: &&(&str, &str)| image.1.eq_ignore_ascii_case(mime);
        (named.filter(typed)).or_else(|| IMAGES.iter().find(typed))
    };
    image.map(|(extension, _)| *extension)
}

/// The attribute of a link to no note that names the one to make there. Only the engine writes it:
/// a click on it makes a note, so `without_new_note` takes it from the note's own HTML.
const NEW_NOTE: &str = "data-new-note";

/// What a page may hold: ammonia's defaults (no scripts, styles, frames, forms or event
/// handlers, and links only to the web, mail and the like) without image maps, which link
/// where a click can't be caught, and the page's own marks.
static CLEAN: LazyLock<ammonia::Builder<'static>> = LazyLock::new(|| {
    let mut clean = ammonia::Builder::default();
    clean
        .rm_tags(["area", "map"])
        .add_tags(["input"])
        .add_tag_attributes("input", ["checked", "disabled", "data-item"])
        .set_tag_attribute_value("input", "type", "checkbox")
        .add_tag_attributes("li", ["data-item"])
        .add_tag_attributes(
            "a",
            [
                "data-path",
                "data-subpath",
                "data-tag",
                "data-ambiguous",
                NEW_NOTE,
            ],
        )
        .add_allowed_classes("a", ["external", "unresolved", "ambiguous", "tag"])
        .add_allowed_classes("span", ["task-field"])
        .add_tag_attributes("span", ["data-field"])
        .add_tag_attributes("img", ["data-path"])
        .rm_tag_attributes("img", ["src"])
        .url_relative(ammonia::UrlRelative::Deny)
        .link_rel(None);
    for heading in ["h1", "h2", "h3", "h4", "h5", "h6"] {
        clean.add_tag_attributes(heading, ["data-item"]);
    }
    clean
});

/// One walk over a note's events, making the page's.
struct Page<'t> {
    ws: &'t Workspace,
    path: &'t RelPath,
    src: &'t str,
    lines: Lines<'t>,
    /// The note's items, met in the order of their events.
    items: Peekable<slice::Iter<'t, Item>>,
    out: Vec<Event<'t>>,
    /// The text read since the last other event, each piece with where it is written: searched
    /// for tags and addresses as one, as `parse` searches it.
    text: Vec<(CowStr<'t>, Range<usize>)>,
    /// Inside a code block or a link, whose text holds no tags.
    verbatim: usize,
    /// The task whose checkbox comes before its first words.
    checkbox: Option<&'t Item>,
    /// A checkbox written as text (`[/] `), which the task's checkbox stands in for.
    cut: Option<Range<usize>>,
    /// Each task field's name and where it is written, in order.
    fields: &'t [(&'t str, Range<usize>)],
}

/// Where a link or an embed leads.
enum Leads {
    /// A file in the workspace, and the heading or block in it.
    File(RelPath, Option<String>),
    /// None of these files, which all have the name it gives.
    Ambiguous(Vec<RelPath>),
    /// Out of the workspace.
    Out(String),
    /// No file has that path or name: the name of the note to make there, when one can be
    /// (`Link::new_note`).
    Nowhere(Option<String>),
}

impl Leads {
    /// The `<a>` that a link leading here opens with.
    fn link(&self) -> String {
        match self {
            Leads::File(path, subpath) => {
                let mut a = format!("<a data-path=\"{}\"", escaped(path.as_str()));
                if let Some(subpath) = subpath {
                    a += &format!(" data-subpath=\"{}\"", escaped(subpath));
                }
                a + ">"
            }
            Leads::Ambiguous(files) => {
                let files: Value = files.iter().map(|file| file.as_str()).collect();
                let files = escaped(&files.to_string());
                format!("<a class=\"ambiguous\" data-ambiguous=\"{files}\">")
            }
            Leads::Out(url) => format!("<a class=\"external\" href=\"{}\">", escaped(url)),
            Leads::Nowhere(Some(name)) => {
                format!("<a class=\"unresolved\" {NEW_NOTE}=\"{}\">", escaped(name))
            }
            Leads::Nowhere(None) => "<a class=\"unresolved\">".into(),
        }
    }
}

/// Something that happens at a place in the text being written. Of two at one place, the one
/// listed first here comes first: what ends there closes before what starts there opens, and a
/// field holds a tag in it.
#[derive(PartialEq, Eq, PartialOrd, Ord)]
enum Mark<'t> {
    /// A tag or an address ends.
    LinkEnd,
    FieldEnd,
    CutEnd,
    /// A checkbox written as text starts.
    Cut,
    /// A task's field, by its name, starts.
    Field(&'t str),
    /// A tag, `#name`, starts.
    Tag(&'t str),
    /// A web address written bare starts.
    Address(&'t str),
}

impl<'t> Page<'t> {
    fn html(mut self) -> String {
        let mut events = parse::events(self.src);
        while let Some((event, at)) = events.next() {
            if !matches!(event, Event::Text(_)) {
                self.flush();
            }
            if let Some(task) = self.checkbox
                && !matches!(event, Event::Start(Tag::Paragraph))
            {
                self.checkbox = None;
                self.raw(checkbox(task));
                if let Event::TaskListMarker(_) = event {
                    continue;
                }
                self.cut = written_checkbox(self.src, task, at.start);
            }
            match event {
                Event::Text(text) if self.verbatim == 0 => self.read(text, at),
                Event::Start(Tag::Image {
                    link_type,
                    dest_url,
                    ..
                }) => {
                    let alt = alt(&mut events);
                    self.raw(self.image(link_type, &dest_url, &alt));
                }
                event => self.write(event, at),
            }
        }
        self.flush();
        let mut html = String::new();
        html::push_html(&mut html, self.out.into_iter());
        // pulldown-cmark aligns a table's cells with `style`, which the cleaning takes out.
        for side in ["left", "center", "right"] {
            let style = format!(" style=\"text-align: {side}\"");
            html = html.replace(&style, &format!(" align=\"{side}\""));
        }
        html
    }

    fn raw(&mut self, html: String) {
        self.out.push(Event::Html(html.into()));
    }

    /// An event other than text outside code and links.
    fn write(&mut self, event: Event<'t>, at: Range<usize>) {
        match &event {
            Event::Start(Tag::CodeBlock(_) | Tag::Link { .. }) => self.verbatim += 1,
            Event::End(TagEnd::CodeBlock | TagEnd::Link) => self.verbatim -= 1,
            Event::Html(own) | Event::InlineHtml(own) => return self.raw(without_new_note(own)),
            _ => {}
        }
        let html = match &event {
            Event::Start(Tag::Item) => {
                let item = self.item(&at, false);
                let Some(task) = item.filter(|i| i.kind == ItemKind::Task) else {
                    return self.out.push(event);
                };
                self.checkbox = Some(task);
                format!("<li data-item=\"{}\">", task.id.0)
            }
            Event::Start(Tag::Heading { level, .. }) => {
                let level = *level;
                let Some(heading) = self.item(&at, true) else {
                    return self.out.push(event);
                };
                format!("<{level} data-item=\"{}\">", heading.id.0)
            }
            Event::Start(Tag::Link {
                link_type,
                dest_url,
                ..
            }) => self.leads(*link_type, dest_url, false).link(),
            _ => return self.out.push(event),
        };
        self.raw(html);
    }

    /// The item `parse` read where an item (or a heading) starts at `at`: the next one, when it
    /// starts on that line and is of that kind.
    fn item(&mut self, at: &Range<usize>, heading: bool) -> Option<&'t Item> {
        let line = self.lines.of(at.start);
        while self.items.next_if(|item| item.line < line).is_some() {}
        let kind = |item: &&Item| (item.kind == ItemKind::Heading) == heading;
        self.items.next_if(|item| item.line == line && kind(item))
    }

    fn leads(&self, link_type: LinkType, dest: &str, embed: bool) -> Leads {
        match parse::as_link(link_type, dest, embed) {
            Some((link, _)) => match self.ws.resolve(self.path, &link) {
                Some(Resolution::Resolved(path)) => Leads::File(path, link.subpath),
                Some(Resolution::Ambiguous(files)) => Leads::Ambiguous(files),
                None => Leads::Nowhere(resolve::new_note(self.path, &link)),
            },
            None => match parse::out_of_workspace(link_type, dest) {
                Some(url) => Leads::Out(url),
                None => Leads::Nowhere(None),
            },
        }
    }

    /// An embed: an image in the workspace as `<img data-path>`, anything else as a link to it.
    fn image(&self, link_type: LinkType, dest: &str, alt: &str) -> String {
        let link = parse::as_link(link_type, dest, true);
        let to = link.as_ref().map_or(dest, |(link, _)| &link.target);
        let (alt, size) = parse::sized(to, alt);
        let shown = escaped(if alt.is_empty() { dest } else { alt });
        match self.leads(link_type, dest, true) {
            Leads::File(path, _) if image_type(&path).is_some() => {
                let size = match size {
                    Some((width, Some(height))) => {
                        format!(" width=\"{width}\" height=\"{height}\"")
                    }
                    Some((width, None)) => format!(" width=\"{width}\""),
                    None => String::new(),
                };
                let path = escaped(path.as_str());
                format!("<img data-path=\"{path}\" alt=\"{shown}\"{size}>")
            }
            leads => format!("{}{shown}</a>", leads.link()),
        }
    }

    /// Text outside code and links, kept with the text before it when it follows straight on,
    /// as `parse` keeps it.
    fn read(&mut self, text: CowStr<'t>, at: Range<usize>) {
        let follows = self
            .text
            .last()
            .is_none_or(|(_, last)| last.end == at.start);
        if !follows {
            self.flush();
        }
        self.text.push((text, at));
    }

    /// Writes the text read since the last other event: each tag in it as a link to the tag, each
    /// bare address as a link to it, and without a checkbox written as text.
    fn flush(&mut self) {
        let src = self.src;
        let (Some((_, first)), Some((_, last))) = (self.text.first(), self.text.last()) else {
            return;
        };
        let mut marks = Vec::new();
        for tag in parse::tags(src, first.start..last.end) {
            marks.push((tag.start, Mark::Tag(&src[tag.start + 1..tag.end])));
            marks.push((tag.end, Mark::LinkEnd));
        }
        for url in parse::addresses(src, first.start..last.end) {
            marks.push((url.start, Mark::Address(&src[url.clone()])));
            marks.push((url.end, Mark::LinkEnd));
        }
        if let Some(cut) = self.cut.take() {
            marks.push((cut.start, Mark::Cut));
            marks.push((cut.end, Mark::CutEnd));
        }
        // A field this text doesn't hold whole is left as written.
        let fields = self.fields;
        let whole = |(_, f): &&(&str, Range<usize>)| f.start >= first.start && f.end <= last.end;
        for (name, at) in fields.iter().filter(whole) {
            marks.push((at.start, Mark::Field(name)));
            marks.push((at.end, Mark::FieldEnd));
        }
        marks.sort();
        let mut marks = marks.into_iter().peekable();
        let mut cutting = false;
        for (text, at) in std::mem::take(&mut self.text) {
            // Only entities and escapes are read as other than written, and neither holds a
            // tag or a checkbox: no mark falls inside such a piece.
            if src.get(at.clone()) != Some(&*text) {
                if !cutting {
                    self.out.push(Event::Text(text));
                }
                continue;
            }
            let mut from = at.start;
            while let Some((to, mark)) = marks.next_if(|(to, _)| *to <= at.end) {
                if to > from && !cutting {
                    self.out.push(Event::Text(src[from..to].into()));
                }
                from = from.max(to);
                self.mark(mark, &mut cutting);
            }
            if at.end > from && !cutting {
                self.out.push(Event::Text(src[from..at.end].into()));
            }
        }
        for (_, mark) in marks {
            self.mark(mark, &mut cutting);
        }
    }

    fn mark(&mut self, mark: Mark<'_>, cutting: &mut bool) {
        match mark {
            Mark::Tag(name) => {
                let a = format!("<a class=\"tag\" data-tag=\"{}\">", escaped(name));
                self.raw(a);
            }
            Mark::Address(url) => self.raw(Leads::Out(url.to_string()).link()),
            Mark::LinkEnd => self.raw("</a>".into()),
            Mark::Field(name) => {
                let span = format!(
                    "<span class=\"task-field\" data-field=\"{}\">",
                    escaped(name)
                );
                self.raw(span);
            }
            Mark::FieldEnd => self.raw("</span>".into()),
            Mark::Cut => *cutting = true,
            Mark::CutEnd => *cutting = false,
        }
    }
}

/// A task's checkbox, ticked when the task is done.
fn checkbox(task: &Item) -> String {
    let checked = if task.done == Some(true) {
        " checked"
    } else {
        ""
    };
    format!(
        "<input type=\"checkbox\" data-item=\"{}\"{checked}>",
        task.id.0
    )
}

/// Where the task's checkbox is written as text at `at`, `[c]` and the space after it, when
/// pulldown-cmark didn't read it as one (it reads only `[ ]`, `[x]` and `[X]`).
fn written_checkbox(src: &str, task: &Item, at: usize) -> Option<Range<usize>> {
    let rest = src[at..].strip_prefix('[')?;
    let rest = rest.strip_prefix(task.status?)?.strip_prefix(']')?;
    let end = src.len() - rest.len() + usize::from(rest.starts_with([' ', '\t']));
    Some(at..end)
}

/// The note's own HTML without `NEW_NOTE` as an attribute. Its first `-` is written as an entity,
/// which reads the same in text but not in an attribute's name, so the cleaning drops that one.
fn without_new_note(own: &str) -> String {
    let mut html = String::with_capacity(own.len());
    let mut from = 0;
    for (at, _) in own.to_ascii_lowercase().match_indices(NEW_NOTE) {
        let dash = at + "data".len();
        html += &own[from..dash];
        html += "&#45;";
        from = dash + 1;
    }
    html + &own[from..]
}

/// The text inside an image, up to its end.
fn alt<'a>(events: &mut impl Iterator<Item = (Event<'a>, Range<usize>)>) -> String {
    let mut alt = String::new();
    let mut depth = 0usize;
    for (event, _) in events {
        match event {
            Event::Start(_) => depth += 1,
            Event::End(_) if depth == 0 => break,
            Event::End(_) => depth -= 1,
            Event::Text(text) | Event::Code(text) | Event::InlineMath(text) => alt.push_str(&text),
            Event::SoftBreak | Event::HardBreak => alt.push(' '),
            _ => {}
        }
    }
    alt
}

/// `s` as HTML text, or as an attribute's value in double quotes.
fn escaped(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::write::tests::{rel, workspace};

    fn page(ws: &Workspace, path: &str) -> String {
        note(ws, &RelPath::new(path).unwrap()).unwrap().html
    }

    /// The opening tags in `html` that hold `attribute`, in order.
    fn tags_with<'h>(html: &'h str, attribute: &str) -> Vec<&'h str> {
        let tag = |(at, _): (usize, &str)| {
            let start = html[..at].rfind('<').unwrap();
            &html[start..at + html[at..].find('>').unwrap() + 1]
        };
        html.match_indices(attribute).map(tag).collect()
    }

    #[test]
    fn a_task_and_a_heading_carry_the_ids_the_note_gives_them() {
        let text = concat!(
            "---\ntags: [trip]\n---\n",
            "# Packing\n",
            "- [ ] Pack the `due:2026-12-01` tent time:09:00 #trip priority:high due:2026-12-10 due:2026-12-12\n",
            "- [/] Call the ranger\n  due:2026-12-11\n",
            "  - [x] Find the number\n",
        );
        let ws = workspace("render-ids", &[("Plan.md", text)]);
        let html = page(&ws, "Plan.md");
        let items = &ws.note(&RelPath::new("Plan.md").unwrap()).unwrap().items;
        let [heading, pack, call, find] = &items[..] else {
            panic!("{items:#?}")
        };
        assert!(tags_with(&html, &format!("data-item=\"{}\"", heading.id.0))[0].starts_with("<h1"));
        for (task, checked) in [(pack, false), (call, false), (find, true)] {
            let tags = tags_with(&html, &format!("data-item=\"{}\"", task.id.0));
            let [li, input] = &tags[..] else {
                panic!("{tags:?} in {html}")
            };
            assert!(li.starts_with("<li"), "{li}");
            assert!(input.starts_with("<input") && input.contains("type=\"checkbox\""));
            assert_eq!(input.contains("checked"), checked, "{input}");
        }
        assert_eq!(tags_with(&html, "data-tag=\"trip\"").len(), 1, "{html}");
        let fields: Vec<(&str, &str)> = (html
            .split("<span class=\"task-field\" data-field=\"")
            .skip(1))
        .map(|rest| {
            rest[..rest.find("</span>").unwrap()]
                .split_once("\">")
                .unwrap()
        })
        .collect();
        assert_eq!(
            fields,
            [
                ("time", "time:09:00"),
                ("priority", "priority:high"),
                ("due", "due:2026-12-10")
            ],
            "only the fields the task holds, on its first line: {html}"
        );
        assert!(!html.contains("[/]"), "the checkbox as text: {html}");
        assert!(!html.contains("tags:"), "the frontmatter: {html}");
    }

    #[test]
    fn a_link_leads_where_the_note_says_and_an_image_shows() {
        let text = concat!(
            "See [[Gear|the gear]], [[Nowhere]], [[Tent]] and [the site](https://example.com).\n\n",
            "![[map.png|300]] ![[Gear|300]] ![The scale|300](https://x.org/a.png) https://a.org/b_c.\n",
            "![The scale|300](https://github.com/user-attachments/assets/1a2b)\n",
        );
        let ws = workspace(
            "render-links",
            &[
                ("Plan.md", text),
                ("Lists/Gear.md", "# Gear\n"),
                ("Lists/Tent.md", "# Tent\n"),
                ("Shop/Tent.md", "# Tent\n"),
                ("map.png", ""),
            ],
        );
        let html = page(&ws, "Plan.md");
        let note = ws.note(&RelPath::new("Plan.md").unwrap()).unwrap();
        let gear = note.links[0].resolved().unwrap();
        assert_eq!(gear.as_str(), "Lists/Gear.md");
        let to_gear = tags_with(&html, &format!("data-path=\"{gear}\""));
        assert!(
            to_gear.len() == 2 && to_gear.iter().all(|a| a.starts_with("<a")),
            "{html}"
        );
        assert!(
            html.contains("<a class=\"unresolved\" data-new-note=\"Nowhere\">Nowhere</a>"),
            "{html}"
        );
        let either = "[&quot;Lists/Tent.md&quot;,&quot;Shop/Tent.md&quot;]";
        assert!(
            html.contains(&format!(
                "<a class=\"ambiguous\" data-ambiguous=\"{either}\">Tent</a>"
            )),
            "a name two notes have leads to neither, and says which: {html}"
        );
        let out = tags_with(&html, "href=\"https://example.com\"");
        assert!(out[0].contains("class=\"external\""), "{html}");
        assert!(
            html.contains("href=\"https://a.org/b_c\">https://a.org/b_c</a>."),
            "an address written bare: {html}"
        );
        assert!(
            html.matches(">The scale</a>").count() == 2 && html.contains(">300</a>"),
            "a web image's size is not shown, and a note's embed has none: {html}"
        );
        let img = tags_with(&html, "data-path=\"map.png\"");
        assert!(
            img[0].starts_with("<img") && img[0].contains("width=\"300\""),
            "{html}"
        );
    }

    #[test]
    fn a_link_to_no_note_names_the_one_that_making_it_would_lead_to() {
        let rows = [
            ("[[Folder/New Note|Alias]]", Some("Folder/New Note")),
            ("[[New Note#Packing]]", Some("New Note")),
            ("![[New Note]]", Some("New Note")),
            ("[[v1.2]]", Some("v1.2")),
            ("[[./Beside]]", Some("Trips/Beside")),
            ("[[../Above]]", Some("Above")),
            ("[new](New%20Note.md)", Some("New Note.md")),
            ("![[scale.png]]", None),
            ("![[song.mp3]]", None),
            ("[[Report.PDF]]", None),
            ("[data](data.csv)", None),
            ("[[../../Outside]]", None),
            ("[[/Rooted]]", None),
            ("[words]()", None),
        ];
        for (n, (written, want)) in rows.into_iter().enumerate() {
            let name = format!("render-new-note-{n}");
            let mut ws = workspace(&name, &[("Trips/Plan.md", written)]);
            let html = page(&ws, "Trips/Plan.md");
            let new_note = want.map(|name| format!(" data-new-note=\"{name}\""));
            let a = format!("<a class=\"unresolved\"{}>", new_note.unwrap_or_default());
            assert!(html.contains(&a), "{written}: {html}");
            let plan = rel("Trips/Plan.md");
            let link = |ws: &Workspace| ws.note(&plan).unwrap().links.first().cloned();
            let said = link(&ws).and_then(|link| link.new_note);
            assert_eq!(
                said.as_deref(),
                want,
                "{written}: the note's link says the same"
            );
            if let Some(name) = want {
                let made = ws.create_note(name, "").unwrap().path;
                let link = link(&ws).unwrap();
                assert_eq!(
                    link.resolved(),
                    Some(&made),
                    "{written}: it leads to the note made"
                );
                assert_eq!(link.new_note, None, "{written}");
            }
        }
    }

    #[test]
    fn the_notes_own_html_is_cleaned() {
        let text = concat!(
            "<script>alert(1)</script>\n\n",
            "<img src=x onerror=alert(2)> <a href=\"javascript:alert(3)\">link</a>\n\n",
            "<iframe src=\"https://example.com\"></iframe>\n\n",
            "<p style=\"color: red\" onclick=\"alert(4)\" id=\"app\">kept</p>\n\n",
            "<input type=\"text\"> <a href=\"https://example.com\" class=\"external evil\">out</a>\n\n",
            "<a href=\"https://example.org/real\" data-new-note=\"#menu\">pasted</a>\n\n",
            "<p><a href=\"https://example.org/block\" DATA-NEW-NOTE=\"#menu\">data-new-note</a></p>\n",
        );
        let ws = workspace("render-clean", &[("Raw.md", text)]);
        let html = page(&ws, "Raw.md");
        let gone = [
            "<script",
            "onerror",
            "onclick",
            "javascript",
            "alert",
            "<iframe",
            "style=",
            "id=",
            "evil",
            "type=\"text\"",
        ];
        for gone in gone {
            assert!(!html.contains(gone), "{gone} in {html}");
        }
        assert!(html.contains("kept") && html.contains("out"), "{html}");
        for link in [
            "<a href=\"https://example.org/real\">pasted</a>",
            "<a href=\"https://example.org/block\">data-new-note</a>",
        ] {
            assert!(html.contains(link), "only the engine offers a note: {html}");
        }
    }
}
