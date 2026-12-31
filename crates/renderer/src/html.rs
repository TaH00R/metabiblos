use std::{collections::HashMap, fmt::Write};

use metabiblos_model::*;

pub(crate) fn escape(text: &str) -> String {
    let mut out = String::with_capacity(text.len() + 8);
    for c in text.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            c if c.is_control() && !matches!(c, '\n' | '\t') => {}
            c => out.push(c),
        }
    }
    out
}

/// Widths of formula pictures come in steps of a fifth of an em, because the page's policy does not
/// allow inline styles. See `formula_css`.
const FORMULA_STEPS: u32 = 300;

fn formula_width(pixels: u32) -> u32 {
    (pixels * 5).div_ceil(EQUATION_PIXELS_PER_EM).clamp(1, FORMULA_STEPS)
}

pub(crate) fn formula_css() -> String {
    (1..=FORMULA_STEPS).map(|n| format!(".e{n}{{width:{}.{}em}}", n / 5, n % 5 * 2)).collect()
}

/// Where an asset or block lives in the output, which differs between a site and a single file.
pub(crate) struct Places<'a> {
    pub image: &'a dyn Fn(&Asset) -> String,
    /// ID to page file name; empty when everything is on one page.
    pub pages: HashMap<&'a str, String>,
}

pub(crate) struct Writer<'a> {
    pub out: String,
    assets: HashMap<&'a str, &'a Asset>,
    places: &'a Places<'a>,
    page: String,
    note_labels: HashMap<&'a str, &'a str>,
    /// Footnotes already referenced on this page, for back links.
    referenced: std::collections::HashSet<&'a str>,
    /// Source heading levels currently open, outermost first.
    open_levels: Vec<u8>,
    base_level: usize,
}

impl<'a> Writer<'a> {
    pub fn new(book: &'a Book, places: &'a Places<'a>, page: &str, chapter_level: usize) -> Self {
        let mut note_labels = HashMap::new();
        for chapter in &book.chapters {
            walk_blocks(&chapter.blocks, &mut |b| {
                if let BlockKind::Footnote { label, .. } = &b.kind {
                    note_labels.insert(b.id.as_str(), label.as_str());
                }
            });
        }
        Self {
            out: String::new(),
            assets: book.assets.iter().map(|a| (a.id.as_str(), a)).collect(),
            places,
            page: page.into(),
            note_labels,
            referenced: Default::default(),
            open_levels: vec![],
            base_level: chapter_level,
        }
    }

    pub fn chapter(&mut self, chapter: &'a Chapter) {
        self.open_levels.clear();
        let level = self.base_level;
        let part = chapter
            .part
            .as_ref()
            // A part's own opening page already says it.
            .filter(|p| p.trim() != chapter.title.trim())
            .map(|p| format!("<p class=\"part\">{}</p>\n", escape(p)))
            .unwrap_or_default();
        let _ = write!(
            self.out,
            "<section class=\"chapter\" id=\"{id}\" aria-labelledby=\"{id}-title\">\n{part}<h{level} class=\"chapter-title\" id=\"{id}-title\" tabindex=\"-1\">{title}</h{level}>\n",
            id = escape(&chapter.id),
            title = escape(&chapter.title),
        );
        let is_note = |b: &&Block| matches!(b.kind, BlockKind::Footnote { .. });
        for block in chapter.blocks.iter().filter(|b| !is_note(b)) {
            self.block(block);
        }
        let notes: Vec<&Block> = chapter.blocks.iter().filter(is_note).collect();
        if !notes.is_empty() {
            self.out.push_str("<div class=\"footnotes\" role=\"group\" aria-label=\"Footnotes\">\n");
            for note in notes {
                self.block(note);
            }
            self.out.push_str("</div>\n");
        }
        self.out.push_str("</section>\n");
    }

    fn blocks(&mut self, blocks: &'a [Block]) {
        for block in blocks {
            self.block(block);
        }
    }

    /// Maps source heading levels to a gapless outline below the chapter title.
    fn heading_level(&mut self, source: u8) -> usize {
        while self.open_levels.last().is_some_and(|l| *l >= source) {
            self.open_levels.pop();
        }
        self.open_levels.push(source);
        (self.base_level + self.open_levels.len()).min(6)
    }

    fn block(&mut self, block: &'a Block) {
        let id = escape(&block.id);
        match &block.kind {
            BlockKind::Paragraph { inlines } => {
                let _ = write!(self.out, "<p id=\"{id}\">");
                self.inlines(inlines);
                self.out.push_str("</p>\n");
            }
            BlockKind::Heading { level, inlines } => {
                let level = self.heading_level(*level);
                let _ = write!(self.out, "<h{level} id=\"{id}\">");
                self.inlines(inlines);
                let _ = writeln!(self.out, "</h{level}>");
            }
            BlockKind::Quote { blocks } => {
                let _ = writeln!(self.out, "<blockquote id=\"{id}\">");
                self.blocks(blocks);
                self.out.push_str("</blockquote>\n");
            }
            BlockKind::List { ordered, start, items } => {
                let tag = if *ordered { "ol" } else { "ul" };
                let _ = write!(self.out, "<{tag} id=\"{id}\"");
                if *ordered && *start != 1 {
                    let _ = write!(self.out, " start=\"{start}\"");
                }
                self.out.push_str(">\n");
                for item in items {
                    self.out.push_str("<li>");
                    self.blocks(&item.blocks);
                    self.out.push_str("</li>\n");
                }
                let _ = writeln!(self.out, "</{tag}>");
            }
            BlockKind::Code { language, text } => {
                let label = if language.is_empty() {
                    "Code".to_owned()
                } else {
                    format!("Code, {}", escape(language))
                };
                let _ = writeln!(
                    self.out,
                    "<pre id=\"{id}\" tabindex=\"0\" role=\"region\" aria-label=\"{label}\"><code>{}</code></pre>",
                    escape(text)
                );
            }
            BlockKind::Equation { asset_id: Some(asset), alt, .. } => {
                let _ = write!(self.out, "<div class=\"formula\" id=\"{id}\">");
                if let Some(asset) = self.assets.get(asset.as_str()) {
                    let (w, h) = (asset.width.unwrap_or(1), asset.height.unwrap_or(1));
                    let _ = write!(
                        self.out,
                        "<img class=\"e{}\" src=\"{}\" alt=\"{}\" width=\"{w}\" height=\"{h}\" loading=\"lazy\">",
                        formula_width(w),
                        escape(&(self.places.image)(asset)),
                        escape(alt.as_deref().unwrap_or_default())
                    );
                }
                self.out.push_str("</div>\n");
            }
            BlockKind::Equation { latex, .. } => {
                let _ = writeln!(
                    self.out,
                    "<div class=\"equation\" id=\"{id}\" tabindex=\"0\" role=\"region\" aria-label=\"Equation, TeX source\"><code>{}</code></div>",
                    escape(latex)
                );
            }
            BlockKind::Figure { asset_id, alt, caption, .. } => {
                let _ = write!(self.out, "<figure id=\"{id}\">");
                if let Some(asset) = self.assets.get(asset_id.as_str()) {
                    let _ = write!(
                        self.out,
                        "<img src=\"{}\" alt=\"{}\"",
                        escape(&(self.places.image)(asset)),
                        escape(alt)
                    );
                    if let (Some(w), Some(h)) = (asset.width, asset.height) {
                        let _ = write!(self.out, " width=\"{w}\" height=\"{h}\"");
                    }
                    self.out.push_str(" loading=\"lazy\">");
                }
                if !caption.is_empty() {
                    self.out.push_str("<figcaption>");
                    self.inlines(caption);
                    self.out.push_str("</figcaption>");
                }
                self.out.push_str("</figure>\n");
            }
            BlockKind::Table { caption, rows } => {
                let name = inline_text(caption);
                let name = if name.is_empty() { "Table".to_owned() } else { escape(&name) };
                let _ = write!(
                    self.out,
                    "<div class=\"table\" id=\"{id}\" tabindex=\"0\" role=\"region\" aria-label=\"{name}\"><table>"
                );
                if !caption.is_empty() {
                    self.out.push_str("<caption>");
                    self.inlines(caption);
                    self.out.push_str("</caption>");
                }
                for row in rows {
                    self.out.push_str("<tr>");
                    for (column, cell) in row.iter().enumerate() {
                        let tag = if cell.header { "th" } else { "td" };
                        let _ = write!(self.out, "<{tag}");
                        if cell.header {
                            let row_header = column == 0 && row.iter().skip(1).any(|c| !c.header);
                            let _ = write!(self.out, " scope=\"{}\"", if row_header { "row" } else { "col" });
                        }
                        if cell.col_span > 1 {
                            let _ = write!(self.out, " colspan=\"{}\"", cell.col_span);
                        }
                        if cell.row_span > 1 {
                            let _ = write!(self.out, " rowspan=\"{}\"", cell.row_span);
                        }
                        self.out.push('>');
                        self.inlines(&cell.inlines);
                        let _ = write!(self.out, "</{tag}>");
                    }
                    self.out.push_str("</tr>");
                }
                self.out.push_str("</table></div>\n");
            }
            BlockKind::Footnote { label, blocks } => {
                let _ = write!(
                    self.out,
                    "<div class=\"footnote\" id=\"{id}\" role=\"note\"><span class=\"note-label\">{}</span><div>",
                    escape(label)
                );
                self.blocks(blocks);
                if self.referenced.contains(block.id.as_str()) {
                    let _ = write!(
                        self.out,
                        "<a class=\"backlink\" href=\"#{id}-ref\" aria-label=\"Back to reference {}\">↩</a>",
                        escape(label)
                    );
                }
                self.out.push_str("</div></div>\n");
            }
            BlockKind::ThematicBreak => {
                let _ = writeln!(self.out, "<hr id=\"{id}\">");
            }
            BlockKind::Section { title, blocks } => {
                let depth = self.open_levels.clone();
                let source = self.open_levels.last().map_or(1, |l| l + 1).min(6);
                let level = self.heading_level(source);
                let _ = writeln!(self.out, "<section id=\"{id}\"><h{level}>{}</h{level}>", escape(title));
                self.blocks(blocks);
                self.out.push_str("</section>\n");
                self.open_levels = depth;
            }
            BlockKind::PageFallback { page, reason } => {
                let _ = writeln!(
                    self.out,
                    "<div class=\"fallback\" id=\"{id}\" role=\"note\"><strong>Source page {page} is not included.</strong> {}</div>",
                    escape(reason)
                );
            }
        }
    }

    fn href(&self, target: &str) -> String {
        match self.places.pages.get(target) {
            Some(page) if *page != self.page => format!("{}#{}", escape(page), escape(target)),
            _ => format!("#{}", escape(target)),
        }
    }

    fn inlines(&mut self, inlines: &'a [Inline]) {
        for inline in inlines {
            let tag = match inline {
                Inline::Text { value } => {
                    self.out.push_str(&escape(value));
                    continue;
                }
                Inline::Code { value } => {
                    let _ = write!(self.out, "<code>{}</code>", escape(value));
                    continue;
                }
                Inline::Math { latex } => {
                    let _ = write!(self.out, "<code class=\"math\">{}</code>", escape(latex));
                    continue;
                }
                Inline::LineBreak => {
                    self.out.push_str("<br>");
                    continue;
                }
                Inline::FootnoteRef { target } => {
                    let label = self.note_labels.get(target.as_str()).copied().unwrap_or("?");
                    let (href, label) = (self.href(target), escape(label));
                    let id = if self.referenced.insert(target) {
                        format!(" id=\"{}-ref\"", escape(target))
                    } else {
                        String::new()
                    };
                    let _ = write!(
                        self.out,
                        "<sup><a class=\"noteref\"{id} href=\"{href}\" aria-label=\"Footnote {label}\">{label}</a></sup>"
                    );
                    continue;
                }
                Inline::Link { href, children } => {
                    if let Some(target) = href.strip_prefix('#') {
                        let _ = write!(self.out, "<a href=\"{}\">", self.href(target));
                    } else if is_safe_external_href(href) {
                        let _ = write!(self.out, "<a href=\"{}\" rel=\"noopener noreferrer\">", escape(href));
                    } else {
                        self.inlines(children);
                        continue;
                    }
                    self.inlines(children);
                    self.out.push_str("</a>");
                    continue;
                }
                Inline::Emphasis { .. } => "em",
                Inline::Strong { .. } => "strong",
                Inline::Strikethrough { .. } => "s",
                Inline::Superscript { .. } => "sup",
                Inline::Subscript { .. } => "sub",
            };
            let _ = write!(self.out, "<{tag}>");
            self.inlines(inline.children().map_or(&[], Vec::as_slice));
            let _ = write!(self.out, "</{tag}>");
        }
    }
}
