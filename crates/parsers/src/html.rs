use std::collections::{HashMap, HashSet};

use ego_tree::{NodeId, NodeRef};
use metabiblos_model::*;
use scraper::{ElementRef, Html, Node};

use crate::{context::Importer, links::*};

/// Room is left under the model limits for the containers a fragment is placed in.
const MAX_BLOCKS_DEEP: usize = 16;
const MAX_INLINES_DEEP: usize = 8;
const MAX_DOM_DEPTH: usize = 150;

pub(crate) type LoadImage<'a> = dyn Fn(&mut Importer, &str) -> Option<String> + 'a;

/// Turns untrusted (X)HTML into blocks by whitelisting. Markup never passes through.
pub(crate) struct Converter<'c, 'a> {
    pub im: &'c mut Importer<'a>,
    pub load_image: &'c LoadImage<'c>,
    pub provenance: Provenance,
    /// Prefixed to in-document hrefs so the link pass knows the containing file.
    pub base: String,
    /// Source element ID to block ID.
    pub anchors: HashMap<String, String>,
    pub footnotes: HashSet<String>,
    pending: Vec<String>,
    holds_blocks: HashSet<NodeId>,
    deferred: Vec<Block>,
}

const BLOCK_TAGS: &[&str] = &[
    "address",
    "article",
    "aside",
    "blockquote",
    "body",
    "center",
    "dd",
    "details",
    "div",
    "dl",
    "dt",
    "figure",
    "figcaption",
    "footer",
    "form",
    "h1",
    "h2",
    "h3",
    "h4",
    "h5",
    "h6",
    "header",
    "hr",
    "img",
    "image",
    "li",
    "main",
    "nav",
    "ol",
    "p",
    "pre",
    "section",
    "summary",
    "svg",
    "table",
    "ul",
];

impl<'c, 'a> Converter<'c, 'a> {
    pub fn new(
        im: &'c mut Importer<'a>,
        load_image: &'c LoadImage<'c>,
        provenance: Provenance,
        base: &str,
    ) -> Self {
        Self {
            im,
            load_image,
            provenance,
            base: base.into(),
            anchors: HashMap::new(),
            footnotes: HashSet::new(),
            pending: vec![],
            holds_blocks: HashSet::new(),
            deferred: vec![],
        }
    }

    pub fn convert(&mut self, html: &str) -> Vec<Block> {
        let dom = Html::parse_document(&expand_self_closing(html));
        for node in dom.tree.nodes() {
            if node.value().as_element().is_some_and(|e| BLOCK_TAGS.contains(&e.name())) {
                for ancestor in node.ancestors() {
                    if !self.holds_blocks.insert(ancestor.id()) {
                        break;
                    }
                }
            }
        }
        let mut out = vec![];
        let mut run = vec![];
        self.flow(*dom.root_element(), &mut out, &mut run, 0, 0);
        self.flush(&mut run, &mut out);
        self.holds_blocks.clear();
        out
    }

    /// Anchors seen after the last block; they belong to whatever contains the fragment.
    pub fn take_pending(&mut self) -> Vec<String> {
        std::mem::take(&mut self.pending)
    }

    fn block(&mut self, kind: BlockKind, out: &mut Vec<Block>) {
        let mut provenance = self.provenance.clone();
        provenance.anchor = self.pending.first().cloned();
        let block = Block::new(kind, vec![provenance]);
        for anchor in self.pending.drain(..) {
            self.anchors.entry(anchor).or_insert_with(|| block.id.clone());
        }
        out.push(block);
    }

    fn flush(&mut self, run: &mut Vec<Inline>, out: &mut Vec<Block>) {
        let inlines = tidy(std::mem::take(run));
        if !inlines.is_empty() {
            self.block(BlockKind::Paragraph { inlines }, out);
        }
        out.append(&mut self.deferred);
    }

    fn flow(
        &mut self,
        node: NodeRef<Node>,
        out: &mut Vec<Block>,
        run: &mut Vec<Inline>,
        depth: usize,
        dom: usize,
    ) {
        for child in node.children() {
            match child.value() {
                Node::Text(t) => run.push(Inline::text(&**t)),
                Node::Element(_) => {
                    if let Some(el) = ElementRef::wrap(child) {
                        self.element(el, out, run, depth, dom + 1);
                    }
                }
                _ => {}
            }
        }
    }

    /// Converts the children of `el` into their own block list.
    fn nested(&mut self, el: ElementRef, depth: usize, dom: usize) -> Vec<Block> {
        let mut blocks = vec![];
        let mut run = vec![];
        self.flow(*el, &mut blocks, &mut run, depth + 1, dom);
        self.flush(&mut run, &mut blocks);
        blocks
    }

    fn element(
        &mut self,
        el: ElementRef,
        out: &mut Vec<Block>,
        run: &mut Vec<Inline>,
        depth: usize,
        dom: usize,
    ) {
        let name = el.value().name();
        if dom > MAX_DOM_DEPTH || depth > MAX_BLOCKS_DEEP {
            self.im.warn("NESTING_FLATTENED", "Very deeply nested markup was flattened to plain text.", "");
            run.push(Inline::text(el.text().collect::<String>()));
            return;
        }
        if self.skipped(el) {
            return;
        }
        let block_level = BLOCK_TAGS.contains(&name);
        if block_level {
            self.flush(run, out);
        }
        if let Some(id) = el.attr("id").or_else(|| el.attr("name").filter(|_| name == "a")) {
            self.pending.push(id.to_owned());
        }
        if !block_level {
            if self.holds_blocks.contains(&el.id()) {
                self.flow(*el, out, run, depth, dom);
            } else {
                self.inline(el, run, 0);
            }
            return;
        }
        let kind = el.attr("epub:type").unwrap_or_default();
        let role = el.attr("role").unwrap_or_default();
        let is_note =
            kind.split_whitespace().any(|t| matches!(t, "footnote" | "endnote" | "rearnote" | "note"))
                || matches!(role, "doc-footnote" | "doc-endnote");
        if is_note && depth == 0 {
            let blocks = self.nested_with_anchor(el, dom);
            if let Some((blocks, anchors)) = blocks {
                let label = (self.footnotes.len() + 1).to_string();
                let block = Block::new(BlockKind::Footnote { label, blocks }, vec![self.provenance.clone()]);
                for a in anchors {
                    self.anchors.insert(a, block.id.clone());
                }
                self.footnotes.insert(block.id.clone());
                out.push(block);
            }
            return;
        }
        match name {
            "h1" | "h2" | "h3" | "h4" | "h5" | "h6" => {
                let level = name.as_bytes()[1] - b'0';
                let inlines = self.inline_only(el);
                if !inlines.is_empty() {
                    self.block(BlockKind::Heading { level, inlines }, out);
                }
                out.append(&mut self.deferred);
            }
            "blockquote" => {
                let blocks = self.nested(el, depth, dom);
                if !blocks.is_empty() {
                    self.block(BlockKind::Quote { blocks }, out);
                }
            }
            "ul" | "ol" => self.list(el, name == "ol", out, depth, dom),
            "pre" => {
                let text = el.text().collect::<String>();
                let language = el
                    .select(&selector("code"))
                    .next()
                    .and_then(|c| c.attr("class"))
                    .and_then(|c| c.split_whitespace().find_map(|t| t.strip_prefix("language-")))
                    .unwrap_or_default()
                    .to_owned();
                let text = text.strip_prefix('\n').unwrap_or(&text).trim_end().to_owned();
                if !text.is_empty() {
                    self.block(BlockKind::Code { language, text }, out);
                }
            }
            "hr" => self.block(BlockKind::ThematicBreak, out),
            "img" | "image" | "svg" => self.image(el, vec![], out),
            "figure" => self.figure(el, out, depth, dom),
            "table" => self.table(el, out),
            "dt" => {
                let children = self.inline_only(el);
                if !children.is_empty() {
                    self.block(BlockKind::Paragraph { inlines: vec![Inline::Strong { children }] }, out);
                }
                out.append(&mut self.deferred);
            }
            _ => {
                self.flow(*el, out, run, depth, dom);
                self.flush(run, out);
            }
        }
    }

    fn nested_with_anchor(&mut self, el: ElementRef, dom: usize) -> Option<(Vec<Block>, Vec<String>)> {
        let own = std::mem::take(&mut self.pending);
        let blocks = self.nested(el, 0, dom);
        (!blocks.is_empty()).then_some((blocks, own))
    }

    fn skipped(&mut self, el: ElementRef) -> bool {
        let name = el.value().name();
        match name {
            "head" | "script" | "style" | "template" | "noscript" | "link" | "meta" | "base" | "title" => {
                true
            }
            "iframe" | "object" | "embed" | "audio" | "video" | "canvas" | "input" | "button" | "select"
            | "textarea" => {
                self.im.warn(
                    "UNSUPPORTED_ELEMENT",
                    format!("Interactive or embedded content (<{name}>) was left out."),
                    "",
                );
                true
            }
            _ => false,
        }
    }

    fn list(&mut self, el: ElementRef, ordered: bool, out: &mut Vec<Block>, depth: usize, dom: usize) {
        let mut items = vec![];
        let own = std::mem::take(&mut self.pending);
        for child in el.child_elements() {
            if let Some(id) = child.attr("id") {
                self.pending.push(id.to_owned());
            }
            // Stray content between items is kept as its own item.
            let blocks = self.nested(child, depth, dom + 1);
            if !blocks.is_empty() {
                items.push(ListItem { blocks });
            }
        }
        if !items.is_empty() {
            let late = std::mem::replace(&mut self.pending, own);
            let start = el.attr("start").and_then(|s| s.trim().parse().ok()).unwrap_or(1);
            self.block(BlockKind::List { ordered, start, items }, out);
            self.pending = late;
        }
    }

    fn image(&mut self, el: ElementRef, caption: Vec<Inline>, out: &mut Vec<Block>) {
        let el = if el.value().name() == "svg" {
            match el.descendent_elements().find(|e| e.value().name() == "image") {
                Some(inner) => inner,
                None => {
                    self.im.warn(
                        "SVG_SKIPPED",
                        "An inline SVG drawing was left out because SVG can carry scripts.",
                        "Add a PNG version as a figure.",
                    );
                    return;
                }
            }
        } else {
            el
        };
        let src = ["src", "xlink:href", "href"].iter().find_map(|a| attr_any(el, a));
        let Some(src) = src else { return };
        let load = self.load_image;
        if let Some(asset) = load(self.im, &src) {
            let alt = el.attr("alt").map(str::to_owned);
            let kind = self.im.figure(asset, alt.as_deref(), caption);
            self.block(kind, out);
        } else if !caption.is_empty() {
            self.block(BlockKind::Paragraph { inlines: caption }, out);
        }
    }

    fn figure(&mut self, el: ElementRef, out: &mut Vec<Block>, depth: usize, dom: usize) {
        let images = el.select(&selector("img, svg")).count();
        let has_other = el.select(&selector("table, pre, p, ul, ol, blockquote")).any(|e| {
            !e.ancestors().any(|a| a.value().as_element().is_some_and(|x| x.name() == "figcaption"))
        });
        if images != 1 || has_other {
            // Not a plain image: keep the parts in order, caption included, as ordinary blocks.
            let mut run = vec![];
            self.flow(*el, out, &mut run, depth, dom);
            self.flush(&mut run, out);
            return;
        }
        let caption =
            el.select(&selector("figcaption")).next().map(|c| self.inline_only(c)).unwrap_or_default();
        if let Some(img) = el.select(&selector("img, svg")).next() {
            self.image(img, caption, out);
        }
    }

    fn table(&mut self, el: ElementRef, out: &mut Vec<Block>) {
        let mut rows: Vec<Vec<Cell>> = vec![];
        let mut caption = vec![];
        let own = std::mem::take(&mut self.pending);
        let in_this_table = |e: &ElementRef| {
            e.ancestors()
                .find(|a| a.value().as_element().is_some_and(|x| x.name() == "table"))
                .is_some_and(|t| t.id() == el.id())
        };
        for part in el.select(&selector("caption, tr")).filter(in_this_table) {
            if part.value().name() == "caption" {
                caption = self.inline_only(part);
                continue;
            }
            let mut row = vec![];
            for cell in part.child_elements().filter(|c| matches!(c.value().name(), "td" | "th")) {
                let span = |name| {
                    cell.attr(name).and_then(|v| v.trim().parse::<u32>().ok()).unwrap_or(1).clamp(1, 1000)
                };
                row.push(Cell {
                    header: cell.value().name() == "th",
                    col_span: span("colspan"),
                    row_span: span("rowspan"),
                    inlines: self.inline_only(cell),
                });
            }
            if !row.is_empty() {
                rows.push(row);
            }
        }
        if !rows.is_empty() {
            if table_shape(&rows).is_err() {
                self.im.warn(
                    "TABLE_SIMPLIFIED",
                    "A table with irregular cells was rebuilt as a plain grid; cell positions may differ.",
                    "Compare it with the source.",
                );
                square_up(&mut rows);
            }
            let late = std::mem::replace(&mut self.pending, own);
            self.pending.extend(late);
            self.block(BlockKind::Table { caption, rows }, out);
        }
        out.append(&mut self.deferred);
    }

    /// Inline content of an element whose block structure, if any, must be flattened.
    fn inline_only(&mut self, el: ElementRef) -> Vec<Inline> {
        let mut run = vec![];
        self.inline_children(el, &mut run, 0);
        tidy(run)
    }

    fn inline_children(&mut self, el: ElementRef, run: &mut Vec<Inline>, depth: usize) {
        for child in el.children() {
            match child.value() {
                Node::Text(t) => run.push(Inline::text(&**t)),
                Node::Element(_) => {
                    if let Some(child) = ElementRef::wrap(child) {
                        if let Some(id) = child.attr("id") {
                            self.pending.push(id.to_owned());
                        }
                        self.inline(child, run, depth + 1);
                    }
                }
                _ => {}
            }
        }
    }

    fn inline(&mut self, el: ElementRef, run: &mut Vec<Inline>, depth: usize) {
        if self.skipped(el) {
            return;
        }
        if depth > MAX_INLINES_DEEP {
            run.push(Inline::text(el.text().collect::<String>()));
            return;
        }
        let name = el.value().name();
        match name {
            "br" => return run.push(Inline::LineBreak),
            "img" | "svg" | "image" => {
                let mut figures = vec![];
                self.image(el, vec![], &mut figures);
                self.deferred.append(&mut figures);
                return;
            }
            "code" | "kbd" | "samp" | "tt" => {
                let value = el.text().collect::<String>().split_whitespace().collect::<Vec<_>>().join(" ");
                return run.push(Inline::Code { value });
            }
            "math" => {
                let tex = el
                    .select(&selector("annotation"))
                    .find(|a| a.attr("encoding").is_some_and(|e| e.contains("tex")))
                    .map(|a| a.text().collect::<String>())
                    .or_else(|| el.attr("alttext").map(str::to_owned));
                match tex {
                    Some(latex) => run.push(Inline::Math { latex: latex.trim().to_owned() }),
                    None => {
                        self.im.warn(
                            "MATH_FLATTENED",
                            "A MathML formula without a TeX source was reduced to its characters; its layout is lost.",
                            "Re-enter the formula from the source.",
                        );
                        run.push(Inline::text(el.text().collect::<String>()));
                    }
                }
                return;
            }
            _ => {}
        }
        let mut children = vec![];
        self.inline_children(el, &mut children, depth);
        let spaced = BLOCK_TAGS.contains(&name);
        run.extend(match name {
            "em" | "i" | "cite" | "dfn" | "var" => vec![Inline::Emphasis { children }],
            "strong" | "b" => vec![Inline::Strong { children }],
            "s" | "del" | "strike" => vec![Inline::Strikethrough { children }],
            "sup" => vec![Inline::Superscript { children }],
            "sub" => vec![Inline::Subscript { children }],
            "a" => match el.attr("href") {
                Some(_) if is_backlink(el) => vec![],
                Some(href) => {
                    let href = href.trim();
                    let href = if is_safe_external_href(href) {
                        href.to_owned()
                    } else {
                        format!("{RAW}{}{}", if href.starts_with('#') { &self.base } else { "" }, href)
                    };
                    vec![Inline::Link { href, children }]
                }
                None => children,
            },
            // Keep words apart when block boundaries are flattened.
            _ if spaced => {
                std::iter::once(Inline::text(" ")).chain(children).chain([Inline::text(" ")]).collect()
            }
            _ => children,
        });
    }
}

fn is_backlink(el: ElementRef) -> bool {
    el.attr("role") == Some("doc-backlink")
        || el.attr("epub:type") == Some("backlink")
        || matches!(el.text().collect::<String>().trim(), "↩" | "↩︎" | "↑" | "^")
}

fn attr_any(el: ElementRef, name: &str) -> Option<String> {
    el.value().attrs().find(|(n, _)| *n == name).map(|(_, v)| v.to_owned())
}

fn selector(css: &'static str) -> scraper::Selector {
    #[allow(clippy::expect_used)]
    scraper::Selector::parse(css).expect("static selector")
}

/// Drops spans and pads short rows so the table forms a rectangle.
fn square_up(rows: &mut [Vec<Cell>]) {
    let empty = || Cell { header: false, col_span: 1, row_span: 1, inlines: vec![] };
    for row in rows.iter_mut() {
        row.truncate(MAX_TABLE_COLUMNS);
        row.iter_mut().for_each(|c| (c.col_span, c.row_span) = (1, 1));
    }
    let width = rows.iter().map(Vec::len).max().unwrap_or(0);
    rows.iter_mut().for_each(|r| r.resize_with(width, empty));
}

/// XHTML allows `<title/>` or `<a id="x"/>`; an HTML parser would treat those as left open and
/// swallow what follows. Rewrites them as explicit pairs.
fn expand_self_closing(html: &str) -> String {
    const VOID: &[&str] = &[
        "area", "base", "br", "col", "embed", "hr", "img", "input", "link", "meta", "source", "track", "wbr",
    ];
    let bytes = html.as_bytes();
    let mut out = String::with_capacity(html.len());
    let mut copied = 0;
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] != b'<' {
            i += 1;
            continue;
        }
        if html[i..].starts_with("<!--") {
            i = html[i..].find("-->").map_or(bytes.len(), |n| i + n + 3);
            continue;
        }
        let name_end = bytes[i + 1..]
            .iter()
            .position(|b| !(b.is_ascii_alphanumeric() || matches!(b, b':' | b'-' | b'_')))
            .map_or(bytes.len(), |n| i + 1 + n);
        if name_end == i + 1 {
            i += 1;
            continue;
        }
        let mut quote = None;
        let mut end = name_end;
        while end < bytes.len() {
            match (quote, bytes[end]) {
                (Some(q), b) if b == q => quote = None,
                (None, b @ (b'"' | b'\'')) => quote = Some(b),
                (None, b'>') => break,
                _ => {}
            }
            end += 1;
        }
        let name = &html[i + 1..name_end];
        if end < bytes.len() && bytes[end - 1] == b'/' && !VOID.contains(&name.to_ascii_lowercase().as_str())
        {
            out.push_str(&html[copied..end - 1]);
            out.push_str("></");
            out.push_str(name);
            out.push('>');
            copied = end + 1;
        }
        i = end + 1;
    }
    out.push_str(html.get(copied..).unwrap_or_default());
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn self_closing_elements_are_expanded() {
        assert_eq!(
            expand_self_closing("<title/><p a='/>'>x<br/><a id=\"n\"/>é</p><!-- <b/> -->"),
            "<title></title><p a='/>'>x<br/><a id=\"n\"></a>é</p><!-- <b/> -->"
        );
        assert_eq!(expand_self_closing("a < b <"), "a < b <");
        assert_eq!(expand_self_closing("<p"), "<p");
    }
}
