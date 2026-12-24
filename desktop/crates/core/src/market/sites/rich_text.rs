//! The text of a post as a small tree a page draws itself. Site markup never gets further
//! than this module: what is not listed here is dropped, its text kept.

use std::collections::HashSet;

use scraper::{ElementRef, Html, Node};
use url::Url;

use super::post::{PostImage, PostLink};
use crate::prelude::*;

/// Nothing after this many characters is kept.
const MAX_TEXT: usize = 200_000;
/// Elements nested deeper than this are not read.
const MAX_DEPTH: usize = 160;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct RichText {
    pub blocks: Vec<Block>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum Block {
    Paragraph { text: Vec<Inline> },
    /// `level` is 1 to 6.
    Heading { level: u8, text: Vec<Inline> },
    List { ordered: bool, items: Vec<RichText> },
    Quote { content: RichText },
    Code { text: String },
    /// `link` is where the picture leads when it is one.
    Image { url: String, name: String, link: Option<String> },
    /// `url` is a file to play, or with `file` false the page of an embedded video.
    Video { url: String, poster: String, file: bool },
    Rule,
}

/// A run of text in one style. Line breaks are `\n`.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Inline {
    pub text: String,
    pub bold: bool,
    pub italic: bool,
    pub strike: bool,
    pub code: bool,
    pub link: Option<String>,
}

impl Inline {
    fn same_style(&self, other: &Self) -> bool {
        (self.bold, self.italic, self.strike, self.code, &self.link)
            == (other.bold, other.italic, other.strike, other.code, &other.link)
    }
}

impl RichText {
    /// Reads markup. Addresses are resolved against `base`; links may be `https` or `http`.
    pub fn from_html(html: &str, base: &str) -> Self {
        read_html(html, &Reader { base: Url::parse(base).ok(), ..Default::default() }).content
    }

    /// Text without markup, a paragraph per line.
    pub fn from_text(text: &str) -> Self {
        let reader = Reader::default();
        let mut builder = Builder::new(&reader);
        for line in text.lines() {
            builder.text(line, &Inline::default(), false);
            builder.end_paragraph();
        }
        builder.finish().content
    }

    pub fn is_empty(&self) -> bool {
        self.blocks.is_empty()
    }

    /// The text alone, a line per paragraph.
    pub fn plain_text(&self) -> String {
        fn write(content: &RichText, output: &mut String) {
            for block in &content.blocks {
                if !output.is_empty() && !output.ends_with('\n') {
                    output.push('\n');
                }
                match block {
                    Block::Paragraph { text } | Block::Heading { text, .. } => {
                        output.extend(text.iter().map(|run| run.text.as_str()));
                    }
                    Block::List { items, .. } => items.iter().for_each(|item| {
                        if !output.is_empty() && !output.ends_with('\n') {
                            output.push('\n');
                        }
                        write(item, output);
                    }),
                    Block::Quote { content } => write(content, output),
                    Block::Code { text } => output.push_str(text),
                    Block::Image { .. } | Block::Video { .. } | Block::Rule => {}
                }
            }
        }
        let mut output = String::new();
        write(self, &mut output);
        output.truncate(output.trim_end().len());
        output
    }

    /// Every link once: those of the markup, then addresses written out in the text.
    pub fn links(&self) -> Vec<PostLink> {
        let mut links: Vec<PostLink> = Vec::new();
        self.visit(&mut |block| match block {
            Block::Paragraph { text } | Block::Heading { text, .. } => {
                let mut previous = None;
                for run in text {
                    match (&run.link, links.last_mut()) {
                        // One link can hold several runs.
                        (Some(url), Some(last)) if previous == Some(url) => last.label.push_str(&run.text),
                        (Some(url), _) => links.push(PostLink { url: url.clone(), label: run.text.clone() }),
                        (None, _) => {}
                    }
                    previous = run.link.as_ref();
                }
            }
            Block::Image { link: Some(url), .. } => links.push(PostLink { url: url.clone(), label: String::new() }),
            _ => {}
        });
        links.extend(written_links(&self.plain_text()));
        let mut seen = HashSet::new();
        links.retain(|link| seen.insert(link.url.clone()));
        for link in &mut links {
            link.label = link.label.trim().to_owned();
            if link.label.is_empty() {
                link.label = Url::parse(&link.url).ok().and_then(|url| url.host_str().map(str::to_owned)).unwrap_or_default();
            }
        }
        links
    }

    /// The pictures in the text, address and name.
    pub fn images(&self) -> Vec<(String, String)> {
        let mut images = Vec::new();
        self.visit(&mut |block| {
            if let Block::Image { url, name, .. } = block {
                images.push((url.clone(), name.clone()));
            }
        });
        images
    }

    /// Replaces addresses that must not be shown. `hide` maps a piece of text or an address to
    /// what may be shown of it. A link whose address changes becomes plain text; a picture or
    /// video whose address changes is removed.
    pub fn redact(&mut self, hide: &mut dyn FnMut(&str) -> String) {
        self.blocks.retain_mut(|block| {
            match block {
                Block::Paragraph { text } | Block::Heading { text, .. } => {
                    for run in text.iter_mut() {
                        run.text = hide(&run.text);
                        run.link = run.link.take().filter(|url| hide(url) == *url);
                    }
                }
                Block::List { items, .. } => items.iter_mut().for_each(|item| item.redact(hide)),
                Block::Quote { content } => content.redact(hide),
                Block::Code { text } => *text = hide(text),
                Block::Image { url, name, link } => {
                    *name = hide(name);
                    *link = link.take().filter(|url| hide(url) == *url);
                    return hide(url) == *url;
                }
                Block::Video { url, .. } => return hide(url) == *url,
                Block::Rule => {}
            }
            true
        });
    }

    fn visit<'a>(&'a self, visitor: &mut dyn FnMut(&'a Block)) {
        for block in &self.blocks {
            visitor(block);
            match block {
                Block::List { items, .. } => items.iter().for_each(|item| item.visit(visitor)),
                Block::Quote { content } => content.visit(visitor),
                _ => {}
            }
        }
    }
}

/// Addresses written out in a text.
fn written_links(text: &str) -> Vec<PostLink> {
    pattern!(r#"(?i)https?://[^\s<>"'，。；）)\]]+"#)
        .find_iter(text)
        .filter_map(|found| {
            let url = Url::parse(found.as_str().trim_end_matches(['.', ',', ';', ':', '!', '?'])).ok()?;
            let password = url.fragment().is_some_and(|fragment| fragment.starts_with("P!"))
                && url.host_str().is_some_and(|host| host.contains("mega."));
            let label = if password { t!("downloads.post.megaPasswordLink") } else { url.to_string() };
            Some(PostLink { url: url.into(), label })
        })
        .collect()
}

/// How a page is read.
#[derive(Default)]
pub(super) struct Reader {
    pub base: Option<Url>,
    /// Links and pictures of anything but plain `https` addresses are dropped.
    pub https_only: bool,
    /// Pictures and videos are dropped, as from comments.
    pub text_only: bool,
}

impl Reader {
    /// The address, when it is one that may be used.
    fn address(&self, value: &str) -> Option<String> {
        let value = value.trim();
        if value.is_empty() {
            return None;
        }
        let url = match &self.base {
            Some(base) => base.join(value).ok()?,
            None => Url::parse(value).ok()?,
        };
        let allowed = match url.scheme() {
            "https" => !self.https_only || (url.username().is_empty() && url.password().is_none()),
            "http" => !self.https_only,
            _ => false,
        };
        allowed.then(|| url.into())
    }

    /// Where a picture is loaded from. Pages that load late keep the address aside.
    fn picture(&self, element: &ElementRef<'_>) -> Option<String> {
        let address = ["data-src", "data-lazy-src", "data-original", "src"]
            .iter()
            .find_map(|name| element.attr(name).filter(|value| !value.is_empty()))?;
        self.address(address)
    }

    fn link(&self, element: &ElementRef<'_>) -> Option<String> {
        self.address(element.attr("href")?)
    }
}

/// A read page: the tree, and everything it pointed to, also what has no text to show.
#[derive(Debug, Default)]
pub(super) struct Extract {
    pub content: RichText,
    pub links: Vec<PostLink>,
    pub images: Vec<PostImage>,
}

pub(super) fn read_html(html: &str, reader: &Reader) -> Extract {
    let mut builder = Builder::new(reader);
    builder.element(&Html::parse_document(html).root_element(), &Inline::default(), 0);
    builder.finish()
}

/// Puts blocks together from pieces that come in reading order.
struct Builder<'a> {
    reader: &'a Reader,
    /// Open quotes and lists; the first is the text itself.
    stack: Vec<RichText>,
    line: Vec<Inline>,
    kept: usize,
    links: Vec<PostLink>,
    images: Vec<PostImage>,
}

impl<'a> Builder<'a> {
    fn new(reader: &'a Reader) -> Self {
        Self {
            reader,
            stack: vec![RichText::default()],
            line: Vec::new(),
            kept: 0,
            links: Vec::new(),
            images: Vec::new(),
        }
    }

    fn finish(mut self) -> Extract {
        self.end_paragraph();
        let mut seen = HashSet::new();
        self.images.retain(|image| seen.insert(image.url.clone()));
        Extract { content: self.stack.swap_remove(0), links: self.links, images: self.images }
    }

    fn push(&mut self, block: Block) {
        self.end_paragraph();
        if let Some(content) = self.stack.last_mut() {
            content.blocks.push(block);
        }
    }

    /// Adds text. Outside of `<pre>` spaces and line breaks of the source count as one space.
    fn text(&mut self, text: &str, style: &Inline, preserve: bool) {
        let left = MAX_TEXT.saturating_sub(self.kept);
        if left == 0 || text.is_empty() {
            return;
        }
        let at_start = |line: &[Inline]| line.last().is_none_or(|run| run.text.ends_with([' ', '\n']));
        let mut added = String::new();
        let mut spaced = at_start(&self.line);
        for character in text.chars().take(left) {
            match character {
                '\u{200b}' | '\u{200c}' | '\u{feff}' => {}
                ' ' | '\t' | '\r' | '\n' | '\u{c}' if !preserve => {
                    if !spaced {
                        added.push(' ');
                    }
                    spaced = true;
                }
                _ => {
                    added.push(character);
                    spaced = false;
                }
            }
        }
        if added.is_empty() {
            return;
        }
        self.kept += added.chars().count();
        match self.line.last_mut() {
            Some(last) if last.same_style(style) => last.text.push_str(&added),
            _ => self.line.push(Inline { text: added, ..style.clone() }),
        }
    }

    fn line_break(&mut self) {
        // A break before any text would only add empty space.
        if let Some(last) = self.line.last_mut() {
            last.text.truncate(last.text.trim_end_matches(' ').len());
            last.text.push('\n');
        }
    }

    /// The text collected since the last block, without the space around it.
    fn take_line(&mut self) -> Vec<Inline> {
        let mut line = std::mem::take(&mut self.line);
        while let Some(last) = line.last_mut() {
            last.text.truncate(last.text.trim_end().len());
            if !last.text.is_empty() {
                break;
            }
            line.pop();
        }
        while let Some(first) = line.first_mut() {
            first.text = first.text.trim_start().to_owned();
            if !first.text.is_empty() {
                break;
            }
            line.remove(0);
        }
        // Three empty lines say no more than one.
        for run in &mut line {
            while run.text.contains("\n\n\n") {
                run.text = run.text.replace("\n\n\n", "\n\n");
            }
        }
        line
    }

    fn end_paragraph(&mut self) {
        let text = self.take_line();
        if !text.is_empty()
            && let Some(content) = self.stack.last_mut()
        {
            content.blocks.push(Block::Paragraph { text });
        }
    }

    fn picture(&mut self, url: String, name: &str, link: Option<String>) {
        if self.reader.text_only {
            return;
        }
        self.images.push(PostImage {
            url: url.clone(),
            thumbnail: url.clone(),
            safe_thumbnail: String::new(),
            name: name.to_owned(),
        });
        self.push(Block::Image { url, name: name.to_owned(), link });
    }

    fn link(&mut self, url: &str, label: String) {
        self.links.push(PostLink { url: url.to_owned(), label });
    }

    /// Runs `fill` and returns the blocks it added.
    fn nested(&mut self, fill: impl FnOnce(&mut Self)) -> RichText {
        self.end_paragraph();
        self.stack.push(RichText::default());
        fill(self);
        self.end_paragraph();
        self.stack.pop().unwrap_or_default()
    }

    fn children(&mut self, element: &ElementRef<'_>, style: &Inline, depth: usize) {
        for child in element.children() {
            match child.value() {
                Node::Text(text) => self.text(text, style, false),
                Node::Element(_) => {
                    if let Some(child) = ElementRef::wrap(child) {
                        self.element(&child, style, depth + 1);
                    }
                }
                _ => {}
            }
        }
    }

    fn element(&mut self, element: &ElementRef<'_>, style: &Inline, depth: usize) {
        if depth > MAX_DEPTH {
            return;
        }
        let name = element.value().name();
        match name {
            "head" | "title" | "script" | "style" | "noscript" | "template" | "object" | "embed" | "audio" | "canvas"
            | "svg" | "button" | "input" | "textarea" | "select" => {}
            "br" => self.line_break(),
            "hr" => self.push(Block::Rule),
            "b" | "strong" => self.children(element, &Inline { bold: true, ..style.clone() }, depth),
            "i" | "em" | "cite" => self.children(element, &Inline { italic: true, ..style.clone() }, depth),
            "s" | "del" | "strike" => self.children(element, &Inline { strike: true, ..style.clone() }, depth),
            "code" | "kbd" | "samp" => self.children(element, &Inline { code: true, ..style.clone() }, depth),
            "a" => match self.reader.link(element) {
                Some(url) => {
                    self.link(&url, own_text(element));
                    self.children(element, &Inline { link: Some(url), ..style.clone() }, depth);
                }
                None => self.children(element, style, depth),
            },
            "img" => {
                let name = element.attr("alt").unwrap_or_default();
                if element.attr("data-emoticon").is_some() {
                    self.text(name, style, false);
                } else if let Some(url) = self.reader.picture(element) {
                    self.picture(url, name, style.link.clone());
                }
            }
            "video" => self.video(element),
            "iframe" => {
                if !self.reader.text_only
                    && let Some(url) = element.attr("src").and_then(embedded_video)
                {
                    self.push(Block::Video { url, poster: String::new(), file: false });
                }
            }
            "h1" | "h2" | "h3" | "h4" | "h5" | "h6" => self.heading(element, name.as_bytes()[1] - b'0', style, depth),
            "pre" => {
                let text: String = element.text().collect();
                let left = MAX_TEXT.saturating_sub(self.kept);
                let text: String = text.trim_matches(['\n', '\r']).trim_end().chars().take(left).collect();
                if !text.is_empty() {
                    self.kept += text.chars().count();
                    self.push(Block::Code { text });
                }
            }
            "ul" | "ol" => self.list(element, name == "ol", style, depth),
            "blockquote" => {
                let content = self.nested(|builder| builder.children(element, style, depth));
                if !content.is_empty() {
                    self.push(Block::Quote { content });
                }
            }
            "td" | "th" => {
                self.children(element, style, depth);
                self.text("  ", style, true);
            }
            "html" | "body" | "p" | "div" | "section" | "article" | "header" | "footer" | "main" | "aside" | "nav"
            | "figure" | "figcaption" | "details" | "summary" | "address" | "fieldset" | "form" | "table" | "thead"
            | "tbody" | "tfoot" | "tr" | "caption" | "dl" | "dt" | "dd" | "li" | "center" => {
                self.end_paragraph();
                self.children(element, style, depth);
                self.end_paragraph();
            }
            _ => self.children(element, style, depth),
        }
    }

    fn heading(&mut self, element: &ElementRef<'_>, level: u8, style: &Inline, depth: usize) {
        for block in self.nested(|builder| builder.children(element, style, depth)).blocks {
            self.push(match block {
                Block::Paragraph { text } => Block::Heading { level, text },
                block => block,
            });
        }
    }

    fn list(&mut self, element: &ElementRef<'_>, ordered: bool, style: &Inline, depth: usize) {
        self.end_paragraph();
        let mut items = Vec::new();
        for child in element.child_elements() {
            let item = self.nested(|builder| match child.value().name() {
                "li" => builder.children(&child, style, depth + 1),
                _ => builder.element(&child, style, depth + 1),
            });
            if !item.is_empty() {
                items.push(item);
            }
        }
        if !items.is_empty() {
            self.push(Block::List { ordered, items });
        }
    }

    fn video(&mut self, element: &ElementRef<'_>) {
        if self.reader.text_only {
            return;
        }
        let source = element
            .attr("src")
            .or_else(|| element.child_elements().filter(|child| child.value().name() == "source").find_map(|child| child.attr("src")))
            .and_then(|value| self.reader.address(value));
        if let Some(url) = source {
            let poster = element.attr("poster").and_then(|value| self.reader.address(value)).unwrap_or_default();
            self.push(Block::Video { url, poster, file: true });
        }
    }
}

/// The text of an element with its spaces collapsed, without what buttons and scripts say.
fn own_text(element: &ElementRef<'_>) -> String {
    fn collect(element: &ElementRef<'_>, output: &mut String, depth: usize) {
        if depth > MAX_DEPTH {
            return;
        }
        for child in element.children() {
            match child.value() {
                Node::Text(text) => output.push_str(text),
                Node::Element(node) if !matches!(node.name(), "script" | "style" | "noscript" | "template" | "iframe" | "button") => {
                    if let Some(child) = ElementRef::wrap(child) {
                        collect(&child, output, depth + 1);
                    }
                }
                _ => {}
            }
        }
    }
    let mut text = String::new();
    collect(element, &mut text, 0);
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// The page of a video that a post shows in a frame.
fn embedded_video(source: &str) -> Option<String> {
    let source = source.trim();
    let url = Url::parse("https://localhost/").ok()?.join(source).ok()?;
    let host = url.host_str()?.trim_start_matches("www.").to_owned();
    let last = url.path_segments()?.rfind(|part| !part.is_empty())?.to_owned();
    let plain = last.chars().all(|character| character.is_ascii_alphanumeric() || "-_".contains(character));
    match host.as_str() {
        "youtube.com" | "youtube-nocookie.com" if plain && url.path().starts_with("/embed/") => {
            Some(format!("https://www.youtube.com/watch?v={last}"))
        }
        "player.vimeo.com" if plain => Some(format!("https://vimeo.com/{last}")),
        "streamable.com" if plain => Some(format!("https://streamable.com/{last}")),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn plain(text: &str) -> Inline {
        Inline { text: text.into(), ..Default::default() }
    }

    #[test]
    fn markup_becomes_blocks_and_nothing_else_survives() {
        let html = r#"<style>p{}</style><h2>Install</h2><p>Put it  into
            <b>Mods</b>,<br>then <a href="/guide?a=1&amp;b=2">read <i>this</i></a>.</p><p>&nbsp;</p>
            <ul><li>One</li><li>Two<ol><li>Deep</li></ol></li></ul><script>alert(1)</script><hr>
            <a href="https://x.test/full.png"><img data-src="/a.png" src="data:image/gif;base64,AA" alt="Cover"></a>
            <pre>
[Key]
  key = 1</pre><iframe src="//www.youtube.com/embed/abc-1_2?rel=0"></iframe><iframe src="https://ads.test/x"></iframe>
            <a href="javascript:alert(1)">bad</a><table><tr><td>A</td><td>B</td></tr></table>"#;
        let content = RichText::from_html(html, "https://example.org/mods/1");
        let link = Some("https://example.org/guide?a=1&b=2".to_owned());
        let item = |text: &str| RichText { blocks: vec![Block::Paragraph { text: vec![plain(text)] }] };
        let mut second = item("Two");
        second.blocks.push(Block::List { ordered: true, items: vec![item("Deep")] });
        assert_eq!(
            content.blocks,
            [
                Block::Heading { level: 2, text: vec![plain("Install")] },
                Block::Paragraph {
                    text: vec![
                        plain("Put it into "),
                        Inline { bold: true, ..plain("Mods") },
                        plain(",\nthen "),
                        Inline { link: link.clone(), ..plain("read ") },
                        Inline { link: link.clone(), italic: true, ..plain("this") },
                        plain("."),
                    ]
                },
                Block::List { ordered: false, items: vec![item("One"), second] },
                Block::Rule,
                Block::Image {
                    url: "https://example.org/a.png".into(),
                    name: "Cover".into(),
                    link: Some("https://x.test/full.png".into()),
                },
                Block::Code { text: "[Key]\n  key = 1".into() },
                Block::Video { url: "https://www.youtube.com/watch?v=abc-1_2".into(), poster: String::new(), file: false },
                Block::Paragraph { text: vec![plain("bad")] },
                Block::Paragraph { text: vec![plain("A  B")] },
            ]
        );
        assert_eq!(content.plain_text(), "Install\nPut it into Mods,\nthen read this.\nOne\nTwo\nDeep\n[Key]\n  key = 1\nbad\nA  B");
        assert_eq!(content.links()[0].label, "read this");
        assert_eq!(content.links()[1].label, "x.test");
    }

    #[test]
    fn written_addresses_are_links_too_and_hidden_ones_leave_no_trace() {
        let mut content = RichText::from_html(
            r#"<p>See https://example.org/a. or <a href="https://pan.test/s/secret">Download</a> https://pan.test/s/secret</p>
               <img src="https://pan.test/s/secret.png">"#,
            "",
        );
        assert_eq!(content.links().iter().map(|link| link.url.as_str()).collect::<Vec<_>>(), [
            "https://pan.test/s/secret",
            "https://example.org/a"
        ]);
        content.redact(&mut |text| {
            if text.contains("secret") { text.replace("https://pan.test/s/secret", "[…]") } else { text.to_owned() }
        });
        assert_eq!(content.plain_text(), "See https://example.org/a. or Download […]");
        assert_eq!(content.links().len(), 1);
        assert!(content.images().is_empty());
    }

    #[test]
    fn endless_nesting_and_length_are_cut() {
        let deep = format!("{}x{}", "<div>".repeat(5000), "</div>".repeat(5000));
        assert!(RichText::from_html(&deep, "").is_empty());
        assert_eq!(RichText::from_text(&"长".repeat(MAX_TEXT + 5)).plain_text().chars().count(), MAX_TEXT);
    }
}
