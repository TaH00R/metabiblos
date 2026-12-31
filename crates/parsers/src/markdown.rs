use std::collections::HashMap;

use metabiblos_model::*;
use pulldown_cmark::{CodeBlockKind, Event, Options, Parser, Tag, TagEnd};

use crate::{ParseError, context::*, html::Converter, links::*, title_from};

type Events<'e> = std::iter::Peekable<std::vec::IntoIter<(Event<'e>, std::ops::Range<usize>)>>;

const MAX_NESTING: usize = 18;

struct Builder<'b, 'a> {
    im: &'b mut Importer<'a>,
    notes: HashMap<String, String>,
    images: Vec<Block>,
}

pub(crate) fn parse(im: &mut Importer, bytes: &[u8]) -> Result<(Metadata, Vec<Chapter>), ParseError> {
    let text = utf8(bytes)?;
    // Blank the BOM out of the parser's view while keeping byte offsets relative to the file.
    let skip = if text.starts_with('\u{feff}') { 3 } else { 0 };
    let options = Options::ENABLE_TABLES
        | Options::ENABLE_FOOTNOTES
        | Options::ENABLE_STRIKETHROUGH
        | Options::ENABLE_MATH
        | Options::ENABLE_YAML_STYLE_METADATA_BLOCKS;
    im.progress("parse", 0.1);
    let mut depth = 0usize;
    let mut events = vec![];
    for (event, range) in Parser::new_ext(&text[skip..], options).into_offset_iter() {
        match &event {
            Event::Start(_) => depth += 1,
            Event::End(_) => depth = depth.saturating_sub(1),
            _ => {}
        }
        if depth > MAX_NESTING {
            return Err(ParseError::new(
                "NESTING_LIMIT",
                "Lists or quotes in this file are nested too deeply.",
            ));
        }
        events.push((event, range.start + skip..range.end + skip));
    }
    let mut metadata = Metadata::default();
    let mut builder = Builder { im, notes: HashMap::new(), images: vec![] };
    let mut events = events.into_iter().peekable();
    if matches!(events.peek(), Some((Event::Start(Tag::MetadataBlock(_)), _))) {
        events.next();
        while let Some((event, _)) =
            events.next_if(|(e, _)| !matches!(e, Event::End(TagEnd::MetadataBlock(_))))
        {
            if let Event::Text(t) = event {
                front_matter(&t, &mut metadata);
            }
        }
        events.next();
    }
    let blocks = builder.blocks(&mut events, None);
    let notes = builder.notes;
    im.progress("reconstruct", 0.7);
    let fallback = title_from(im.filename);
    let mut chapters = split_chapters(blocks, &mut metadata, &fallback);
    move_notes(&mut chapters, &notes);

    let mut slugs: HashMap<String, String> = HashMap::new();
    let mut add = |text: &str, id: &str| {
        let slug = slug(text);
        let mut key = slug.clone();
        let mut n = 0;
        while slugs.contains_key(&key) {
            n += 1;
            key = format!("{slug}-{n}");
        }
        slugs.insert(key, id.to_owned());
    };
    for chapter in &chapters {
        add(&chapter.title, &chapter.id);
        walk_blocks(&chapter.blocks, &mut |b| {
            if matches!(b.kind, BlockKind::Heading { .. }) {
                add(&own_text(b), &b.id);
            }
        });
    }
    let dropped = resolve(&mut chapters, &|raw| {
        if let Some(note) = raw.strip_prefix('^') {
            return notes.get(note).map_or(Target::Drop, |id| Target::Footnote(id.clone()));
        }
        raw.strip_prefix('#')
            .and_then(|a| slugs.get(&percent_decode(a).to_lowercase()))
            .map_or(Target::Drop, |id| Target::Href(format!("#{id}")))
    });
    if dropped > 0 {
        im.warn(
            "LINKS_DROPPED",
            format!("{dropped} link(s) point to a missing section, a local file or an unsafe address. Their text was kept."),
            "",
        );
    }
    Ok((metadata, chapters))
}

fn front_matter(text: &str, metadata: &mut Metadata) {
    for line in text.lines() {
        let Some((key, value)) = line.split_once(':') else { continue };
        let value = value.trim().trim_matches(['"', '\'']).to_owned();
        if value.is_empty() {
            continue;
        }
        match key.trim().to_ascii_lowercase().as_str() {
            "title" => metadata.title = value,
            "author" | "authors" => {
                metadata.authors = value
                    .trim_matches(['[', ']'])
                    .split(',')
                    .map(|a| a.trim().trim_matches(['"', '\'']).to_owned())
                    .filter(|a| !a.is_empty())
                    .collect()
            }
            "lang" | "language" if value.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-') => {
                metadata.language = value
            }
            "publisher" => metadata.publisher = Some(value),
            "rights" | "license" | "copyright" => metadata.rights = Some(value),
            "description" => metadata.description = Some(value),
            _ => {}
        }
    }
}

/// GitHub-style heading anchor.
fn slug(text: &str) -> String {
    text.trim()
        .to_lowercase()
        .chars()
        .filter_map(|c| match c {
            ' ' => Some('-'),
            c if c.is_alphanumeric() || c == '-' || c == '_' => Some(c),
            _ => None,
        })
        .collect()
}

/// Several H1s are chapters. A single leading H1 is the book title, and H2s are chapters.
fn split_chapters(blocks: Vec<Block>, metadata: &mut Metadata, fallback: &str) -> Vec<Chapter> {
    let level_of = |b: &Block| match b.kind {
        BlockKind::Heading { level, .. } => Some(level),
        _ => None,
    };
    let count = |n| blocks.iter().filter(|b| level_of(b) == Some(n)).count();
    let lone_title = count(1) == 1 && blocks.first().and_then(level_of) == Some(1);
    let split = if count(1) > 1 || (count(1) == 1 && !lone_title) { 1 } else { 2 };
    let mut blocks = blocks.into_iter();
    let mut lead = None;
    if lone_title && let Some(heading) = blocks.next() {
        let text = own_text(&heading);
        if metadata.title.is_empty() {
            metadata.title = text.clone();
        }
        lead = Some((text, heading));
    }
    if metadata.title.trim().is_empty() {
        metadata.title = fallback.to_owned();
    }
    let mut chapters: Vec<Chapter> = vec![];
    for block in blocks {
        if level_of(&block) == Some(split) && !own_text(&block).trim().is_empty() {
            chapters.push(Chapter {
                title: own_text(&block),
                id: block.id,
                blocks: vec![],
                provenance: block.provenance,
            });
            continue;
        }
        if chapters.is_empty() {
            let (title, id, provenance) = match lead.take() {
                Some((title, heading)) => (title, heading.id, heading.provenance),
                None => (metadata.title.clone(), new_id(), vec![]),
            };
            chapters.push(Chapter { id, title, blocks: vec![], provenance });
        }
        if let Some(chapter) = chapters.last_mut() {
            chapter.blocks.push(block);
        }
    }
    chapters
}

/// Footnote definitions usually sit at the end of a file; keep each with its first reference.
fn move_notes(chapters: &mut [Chapter], notes: &HashMap<String, String>) {
    let mut home: HashMap<String, usize> = HashMap::new();
    for (i, chapter) in chapters.iter().enumerate() {
        walk_blocks(&chapter.blocks, &mut |b| {
            for group in b.inline_groups() {
                note_labels(group, &mut |label| {
                    if let Some(id) = notes.get(label) {
                        home.entry(id.clone()).or_insert(i);
                    }
                });
            }
        });
    }
    let mut moved: Vec<(usize, Block)> = vec![];
    for (i, chapter) in chapters.iter_mut().enumerate() {
        let (stay, go) = std::mem::take(&mut chapter.blocks)
            .into_iter()
            .partition(|b| home.get(&b.id).is_none_or(|h| *h == i));
        chapter.blocks = stay;
        moved.extend(go.into_iter().map(|b: Block| (home[&b.id], b)));
    }
    for (i, block) in moved {
        chapters[i].blocks.push(block);
    }
}

fn note_labels(run: &[Inline], visit: &mut dyn FnMut(&str)) {
    for inline in run {
        if let Inline::Link { href, .. } = inline
            && let Some(label) = href.strip_prefix(RAW).and_then(|h| h.strip_prefix('^'))
        {
            visit(label);
        }
        if let Some(children) = inline.children() {
            note_labels(children, visit);
        }
    }
}

impl Builder<'_, '_> {
    fn provenance(&self, range: &std::ops::Range<usize>) -> Vec<Provenance> {
        vec![Provenance { byte_range: Some([range.start as u64, range.end as u64]), ..self.im.native() }]
    }

    /// Reads blocks up to and including `end`. Bare inline events (tight list items) form paragraphs.
    fn blocks(&mut self, events: &mut Events, end: Option<TagEnd>) -> Vec<Block> {
        let mut out: Vec<Block> = vec![];
        while let Some((event, range)) = events.peek().cloned() {
            let kind = match event {
                Event::End(tag) => {
                    events.next();
                    if Some(tag) == end {
                        break;
                    }
                    continue;
                }
                Event::Start(ref tag) if !is_inline(tag) => {
                    let tag = tag.clone();
                    events.next();
                    match tag {
                        Tag::Paragraph => {
                            let run = self.inlines(events, Some(TagEnd::Paragraph));
                            self.paragraph(run, &range, &mut out);
                            continue;
                        }
                        Tag::Heading { level, .. } => {
                            let inlines = tidy(self.inlines(events, Some(TagEnd::Heading(level))));
                            if inlines.is_empty() {
                                continue;
                            }
                            BlockKind::Heading { level: level as u8, inlines }
                        }
                        Tag::BlockQuote(kind) => {
                            BlockKind::Quote { blocks: self.blocks(events, Some(TagEnd::BlockQuote(kind))) }
                        }
                        Tag::CodeBlock(kind) => {
                            let mut text = String::new();
                            for (event, _) in events.by_ref() {
                                match event {
                                    Event::Text(t) => text.push_str(&t),
                                    Event::End(TagEnd::CodeBlock) => break,
                                    _ => {}
                                }
                            }
                            let language = match kind {
                                CodeBlockKind::Fenced(info) => {
                                    info.split([' ', ',']).next().unwrap_or_default().to_owned()
                                }
                                CodeBlockKind::Indented => String::new(),
                            };
                            text.truncate(text.trim_end_matches('\n').len());
                            BlockKind::Code { language, text }
                        }
                        Tag::List(start) => {
                            let mut items = vec![];
                            while let Some((event, _)) = events.next() {
                                match event {
                                    Event::Start(Tag::Item) => items
                                        .push(ListItem { blocks: self.blocks(events, Some(TagEnd::Item)) }),
                                    Event::End(TagEnd::List(_)) => break,
                                    _ => {}
                                }
                            }
                            BlockKind::List { ordered: start.is_some(), start: start.unwrap_or(1), items }
                        }
                        Tag::Table(_) => self.table(events),
                        Tag::FootnoteDefinition(label) => {
                            let blocks = self.blocks(events, Some(TagEnd::FootnoteDefinition));
                            let block = Block::new(
                                BlockKind::Footnote { label: label.to_string(), blocks },
                                self.provenance(&range),
                            );
                            self.notes.entry(label.to_string()).or_insert_with(|| block.id.clone());
                            out.push(block);
                            continue;
                        }
                        Tag::HtmlBlock => {
                            let mut html = String::new();
                            for (event, _) in events.by_ref() {
                                match event {
                                    Event::Html(t) | Event::Text(t) => html.push_str(&t),
                                    Event::End(TagEnd::HtmlBlock) => break,
                                    _ => {}
                                }
                            }
                            let provenance = self.provenance(&range).remove(0);
                            let load = |im: &mut Importer, src: &str| im.load_image(src);
                            out.extend(Converter::new(self.im, &load, provenance, "").convert(&html));
                            continue;
                        }
                        _ => continue,
                    }
                }
                Event::Rule => {
                    events.next();
                    BlockKind::ThematicBreak
                }
                _ => {
                    let run = self.inlines(events, None);
                    self.paragraph(run, &range, &mut out);
                    continue;
                }
            };
            let provenance = self.provenance(&range);
            out.push(Block::new(kind, provenance));
            out.append(&mut self.images);
        }
        out
    }

    fn paragraph(&mut self, run: Vec<Inline>, range: &std::ops::Range<usize>, out: &mut Vec<Block>) {
        let provenance = self.provenance(range);
        let mut figures = std::mem::take(&mut self.images).into_iter();
        let mut part = vec![];
        let emit = |part: &mut Vec<Inline>, out: &mut Vec<Block>| {
            let mut inlines = tidy(std::mem::take(part));
            if inlines.is_empty() {
                return;
            }
            let kind = match inlines.as_mut_slice() {
                [Inline::Math { latex }] if latex.starts_with(RAW) => {
                    BlockKind::Equation { latex: latex[RAW.len()..].trim().to_owned(), display: true }
                }
                _ => {
                    inlines.iter_mut().for_each(strip_display);
                    BlockKind::Paragraph { inlines }
                }
            };
            out.push(Block::new(kind, provenance.clone()));
        };
        for inline in run {
            // Top-level images split the paragraph where they stood.
            if matches!(&inline, Inline::Text { value } if value == RAW) {
                emit(&mut part, out);
                out.extend(figures.next().map(|f| Block { provenance: provenance.clone(), ..f }));
            } else {
                part.push(inline);
            }
        }
        emit(&mut part, out);
        out.extend(figures.map(|f| Block { provenance: provenance.clone(), ..f }));
    }

    fn table(&mut self, events: &mut Events) -> BlockKind {
        let mut rows: Vec<Vec<Cell>> = vec![];
        let mut header = false;
        while let Some((event, _)) = events.next() {
            match event {
                Event::Start(Tag::TableHead) => {
                    header = true;
                    rows.push(vec![]);
                }
                Event::Start(Tag::TableRow) => {
                    header = false;
                    rows.push(vec![]);
                }
                Event::Start(Tag::TableCell) => {
                    let inlines = tidy(self.inlines(events, Some(TagEnd::TableCell)));
                    if let Some(row) = rows.last_mut() {
                        row.push(Cell { header, col_span: 1, row_span: 1, inlines });
                    }
                }
                Event::End(TagEnd::Table) => break,
                _ => {}
            }
        }
        BlockKind::Table { caption: vec![], rows }
    }

    fn inlines(&mut self, events: &mut Events, end: Option<TagEnd>) -> Vec<Inline> {
        let mut out = vec![];
        loop {
            // Without an explicit end, stop at the first event that is not inline.
            let stop = |e: &Event| match e {
                Event::Start(tag) => !is_inline(tag),
                Event::End(_) | Event::Rule | Event::Html(_) => true,
                _ => false,
            };
            if end.is_none() && events.peek().is_none_or(|(e, _)| stop(e)) {
                break;
            }
            let Some((event, _)) = events.next() else { break };
            match event {
                Event::End(tag) if Some(tag) == end => break,
                Event::Text(t) => out.push(Inline::text(t.replace('\0', "\u{fffd}"))),
                Event::Code(t) => out.push(Inline::Code { value: t.to_string() }),
                Event::InlineMath(t) => out.push(Inline::Math { latex: t.to_string() }),
                Event::DisplayMath(t) => out.push(Inline::Math { latex: format!("{RAW}{t}") }),
                Event::SoftBreak => out.push(Inline::text(" ")),
                Event::HardBreak => out.push(Inline::LineBreak),
                Event::FootnoteReference(label) => out
                    .push(Inline::Link { href: format!("{RAW}^{label}"), children: vec![Inline::text("*")] }),
                Event::InlineHtml(tag) => {
                    let tag = tag.trim().to_ascii_lowercase();
                    if tag.starts_with("<br") {
                        out.push(Inline::LineBreak);
                    } else if !tag.starts_with("<!--") {
                        self.im.warn(
                            "INLINE_HTML_IGNORED",
                            "Inline HTML tags were removed; the text between them was kept.",
                            "",
                        );
                    }
                }
                Event::Start(tag) => {
                    let end = tag.to_end();
                    let children = self.inlines(events, Some(end));
                    match tag {
                        Tag::Emphasis => out.push(Inline::Emphasis { children }),
                        Tag::Strong => out.push(Inline::Strong { children }),
                        Tag::Strikethrough => out.push(Inline::Strikethrough { children }),
                        Tag::Link { dest_url, .. } => {
                            let href = dest_url.trim();
                            let href = if is_safe_external_href(href) {
                                href.to_owned()
                            } else {
                                format!("{RAW}{}", href.replace('\0', ""))
                            };
                            out.push(Inline::Link { href, children });
                        }
                        Tag::Image { dest_url, title, .. } => {
                            if let Some(asset) = self.im.load_image(&dest_url) {
                                let caption = tidy(vec![Inline::text(title.to_string())]);
                                let alt = inline_text(&children);
                                let alt = (!alt.trim().is_empty()).then_some(alt);
                                let kind = self.im.figure(asset, alt.as_deref(), caption);
                                self.images.push(Block::new(kind, vec![self.im.native()]));
                                out.push(Inline::text(RAW));
                            } else if !children.is_empty() {
                                out.extend(children);
                            }
                        }
                        _ => out.extend(children),
                    }
                }
                _ => {}
            }
        }
        // Image markers only mean something at the top of a paragraph.
        if !matches!(end, None | Some(TagEnd::Paragraph)) {
            out.retain(|i| !matches!(i, Inline::Text { value } if value == RAW));
        }
        out
    }
}

fn strip_display(inline: &mut Inline) {
    if let Inline::Math { latex } = inline
        && let Some(rest) = latex.strip_prefix(RAW)
    {
        *latex = rest.trim().to_owned();
    }
    if let Some(children) = inline.children_mut() {
        children.iter_mut().for_each(strip_display);
    }
}

fn is_inline(tag: &Tag) -> bool {
    matches!(tag, Tag::Emphasis | Tag::Strong | Tag::Strikethrough | Tag::Link { .. } | Tag::Image { .. })
}
