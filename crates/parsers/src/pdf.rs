use std::{
    collections::HashMap,
    panic::{AssertUnwindSafe, catch_unwind},
};

use metabiblos_model::*;
use pdf_extract::{Document, MediaBox, Object, OutputDev, OutputError, Transform, output_doc_page};

use crate::{ParseError, context::*, title_from};

#[derive(Debug, Clone)]
struct Line {
    text: String,
    page: u32,
    x0: f64,
    x1: f64,
    /// Baseline, measured down from the top of the page.
    y: f64,
    size: f64,
}

#[derive(Default)]
struct Collector {
    page: u32,
    left: f64,
    top: f64,
    width: f64,
    height: f64,
    lines: Vec<Line>,
}

impl OutputDev for Collector {
    fn begin_page(
        &mut self,
        _: u32,
        m: &MediaBox,
        _: Option<(f64, f64, f64, f64)>,
    ) -> Result<(), OutputError> {
        (self.left, self.top) = (m.llx, m.ury);
        (self.width, self.height) = (m.urx - m.llx, m.ury - m.lly);
        Ok(())
    }
    fn end_page(&mut self) -> Result<(), OutputError> {
        Ok(())
    }
    fn output_character(
        &mut self,
        trm: &Transform,
        width: f64,
        _spacing: f64,
        font_size: f64,
        text: &str,
    ) -> Result<(), OutputError> {
        let across = (trm.m11 * font_size).hypot(trm.m12 * font_size);
        let size = (trm.m21 * font_size).hypot(trm.m22 * font_size);
        let (x, y) = (trm.m31 - self.left, self.top - trm.m32);
        if ![across, size, x, y, width].iter().all(|v| v.is_finite()) || size <= 0.0 {
            return Ok(());
        }
        let end = x + width * across;
        let text: String = text.chars().filter(|c| !c.is_control()).collect();
        if let Some(line) = self.lines.last_mut() {
            let same_baseline = (y - line.y).abs() <= line.size.max(size) * 0.5;
            let gap = x - line.x1;
            if same_baseline && gap > -size * 2.0 && gap < size * 2.5 {
                if gap > size * 0.15 && !line.text.ends_with(' ') && !text.starts_with(' ') {
                    line.text.push(' ');
                }
                line.text.push_str(&text);
                line.x1 = line.x1.max(end);
                line.size = line.size.max(size);
                return Ok(());
            }
        }
        if !text.trim().is_empty() {
            self.lines.push(Line { text, page: self.page, x0: x, x1: end, y, size });
        }
        Ok(())
    }
    fn begin_word(&mut self) -> Result<(), OutputError> {
        Ok(())
    }
    fn end_word(&mut self) -> Result<(), OutputError> {
        Ok(())
    }
    fn end_line(&mut self) -> Result<(), OutputError> {
        Ok(())
    }
}

struct Page {
    number: u32,
    width: f64,
    height: f64,
    rotated: bool,
}

pub(crate) fn parse(im: &mut Importer, bytes: &[u8]) -> Result<(Metadata, Vec<Chapter>), ParseError> {
    im.progress("open", 0.05);
    let malformed = |m: &str| {
        if has_encrypt_entry(bytes) { encrypted() } else { ParseError::new("MALFORMED_PDF", m) }
    };
    let doc = catch_unwind(|| Document::load_mem(bytes))
        .map_err(|_| malformed("The PDF structure is damaged."))?
        .map_err(|e| malformed(&format!("The PDF structure is damaged: {}", clip(&e.to_string()))))?;
    if doc.is_encrypted() || doc.encryption_state.is_some() || doc.trailer.has(b"Encrypt") {
        return Err(encrypted());
    }
    let pages = doc.get_pages();
    if pages.is_empty() {
        return Err(malformed("The PDF has no pages."));
    }
    if pages.len() > im.limits.pages {
        return Err(ParseError::new(
            "PAGE_LIMIT",
            format!("The PDF has more than {} pages.", im.limits.pages),
        ));
    }

    let mut info: Vec<Page> = vec![];
    let mut lines: Vec<Line> = vec![];
    let (mut no_text, mut failed, mut with_images) = (vec![], vec![], vec![]);
    let total = pages.len() as f32;
    for (i, (&number, &object)) in pages.iter().enumerate() {
        im.progress("extract", 0.05 + 0.75 * i as f32 / total);
        let mut collector = Collector { page: number, ..Default::default() };
        // The extractor panics on some malformed files; contain that to the page.
        let result = catch_unwind(AssertUnwindSafe(|| output_doc_page(&doc, &mut collector, number)));
        if !matches!(result, Ok(Ok(()))) {
            failed.push(number);
        } else if collector.lines.is_empty() {
            no_text.push(number);
        }
        if page_has_images(&doc, object) {
            with_images.push(number);
        }
        info.push(Page {
            number,
            width: collector.width,
            height: collector.height,
            rotated: rotation(&doc, object) != 0,
        });
        lines.append(&mut collector.lines);
    }
    for line in &mut lines {
        line.text = line.text.split_whitespace().collect::<Vec<_>>().join(" ");
    }
    if lines.is_empty() {
        return Err(if with_images.is_empty() && failed.is_empty() {
            ParseError::new("NO_CONTENT", "This PDF contains no text or images.")
        } else if with_images.is_empty() {
            malformed("No page of this PDF could be read.")
        } else {
            ParseError::new(
                "OCR_REQUIRED",
                "This PDF is a scan: its pages are pictures with no text layer. Text recognition (OCR) is not available yet, so nothing was imported.",
            )
        });
    }

    im.progress("reconstruct", 0.85);
    im.report(
        Severity::Info,
        "PDF_BASIC_EXTRACTION",
        "PDF stores positioned letters, not structure. Headings, paragraphs and reading order were inferred from layout.",
        "Compare the result with the original pages.",
    );
    let furniture = running_furniture(&lines, &info);
    if !furniture.is_empty() {
        let mut names: Vec<String> = furniture
            .iter()
            .map(|i| lines[*i].text.clone())
            .collect::<std::collections::BTreeSet<_>>()
            .into_iter()
            .collect();
        let more = names.len().saturating_sub(3);
        names.truncate(3);
        let more = if more > 0 { format!(" and {more} more") } else { String::new() };
        im.report(
            Severity::Info,
            "PDF_RUNNING_TEXT_REMOVED",
            format!(
                "{} repeated header, footer or page-number line(s) were left out: {}{more}.",
                furniture.len(),
                names.iter().map(|n| format!("\"{}\"", clip(n))).collect::<Vec<_>>().join(", ")
            ),
            "",
        );
    }
    let mut index = 0;
    lines.retain(|_| {
        index += 1;
        !furniture.contains(&(index - 1))
    });
    // Same baseline but far apart means columns or a table; upward means out-of-order text.
    let mut irregular: Vec<u32> = lines
        .windows(2)
        .filter(|w| w[0].page == w[1].page)
        .filter(|w| (w[1].y - w[0].y).abs() <= w[0].size * 0.5 || w[1].y < w[0].y - w[1].size * 2.0)
        .map(|w| w[0].page)
        .collect();
    irregular.dedup();
    if !irregular.is_empty() {
        im.warn(
            "PDF_LAYOUT_UNCERTAIN",
            format!(
                "Columns, tables or out-of-order text on {}: reading order may be wrong.",
                page_list(&irregular)
            ),
            "Check these pages against the source.",
        );
    }
    if !with_images.is_empty() {
        im.warn(
            "PDF_IMAGES_OMITTED",
            format!("Pictures on {} were not extracted.", page_list(&with_images)),
            "PDF image extraction is not supported yet.",
        );
    }
    if !no_text.is_empty() {
        im.warn(
            "OCR_REQUIRED",
            format!("No text layer on {}. A placeholder marks each page.", page_list(&no_text)),
            "Text recognition (OCR) is not available yet.",
        );
    }
    if !failed.is_empty() {
        im.report(
            Severity::Error,
            "PDF_PAGE_FAILED",
            format!("{} could not be fully read; text is missing there.", page_list(&failed)),
            "",
        );
    }

    let mut fallbacks: HashMap<u32, &str> = HashMap::new();
    fallbacks.extend(no_text.iter().map(|p| (*p, "This page has no text layer and needs OCR.")));
    fallbacks.extend(failed.iter().map(|p| (*p, "This page could not be fully read.")));
    let mut blocks = reconstruct(im, &lines, &info, &fallbacks);
    let (mut metadata, titled) = metadata(&doc, im.filename);
    // A single largest heading at the very start is the title, as with a lone "#" in Markdown.
    let top = |b: &Block| matches!(b.kind, BlockKind::Heading { level: 1, .. });
    if blocks.len() > 1 && blocks.first().is_some_and(top) && blocks.iter().filter(|b| top(b)).count() == 1 {
        let text = own_text(&blocks[0]);
        if !titled {
            metadata.title = text.clone();
        }
        if metadata.title == text
            && blocks.iter().any(|b| matches!(b.kind, BlockKind::Heading { level: 2, .. }))
        {
            blocks.remove(0);
        }
    }
    let chapters = split_chapters(blocks, &metadata.title);
    Ok((metadata, chapters))
}

fn encrypted() -> ParseError {
    ParseError::new(
        "UNSUPPORTED_ENCRYPTED_INPUT",
        "This PDF is encrypted. METABIBLOS does not remove protection; use an unprotected copy.",
    )
}

fn page_list(pages: &[u32]) -> String {
    let shown: Vec<String> = pages.iter().take(12).map(u32::to_string).collect();
    let more = pages.len().saturating_sub(12);
    format!(
        "page{} {}{}",
        if pages.len() == 1 { "" } else { "s" },
        shown.join(", "),
        if more > 0 { format!(" and {more} more") } else { String::new() }
    )
}

fn inherited<'d>(doc: &'d Document, page: (u32, u16), key: &[u8]) -> Option<&'d Object> {
    let mut id = page;
    for _ in 0..32 {
        let dict = doc.get_object(id).ok()?.as_dict().ok()?;
        if let Ok(value) = dict.get(key) {
            return match value {
                Object::Reference(r) => doc.get_object(*r).ok(),
                other => Some(other),
            };
        }
        id = dict.get(b"Parent").ok()?.as_reference().ok()?;
    }
    None
}

fn rotation(doc: &Document, page: (u32, u16)) -> i64 {
    inherited(doc, page, b"Rotate").and_then(|r| r.as_i64().ok()).unwrap_or(0).rem_euclid(360)
}

fn page_has_images(doc: &Document, page: (u32, u16)) -> bool {
    let deref = |o: &'_ Object| match o {
        Object::Reference(r) => doc.get_object(*r).ok().cloned(),
        other => Some(other.clone()),
    };
    let Some(resources) = inherited(doc, page, b"Resources").and_then(|r| r.as_dict().ok()) else {
        return false;
    };
    let Some(objects) = resources.get(b"XObject").ok().and_then(deref) else { return false };
    let Ok(objects) = objects.as_dict() else { return false };
    objects.iter().any(|(_, o)| {
        deref(o).is_some_and(|o| {
            o.as_stream()
                .is_ok_and(|s| s.dict.get(b"Subtype").and_then(|t| t.as_name()).is_ok_and(|n| n == b"Image"))
        })
    })
}

/// Indexes of lines in the page margins that repeat on several pages, ignoring digits.
fn running_furniture(lines: &[Line], pages: &[Page]) -> std::collections::HashSet<usize> {
    let heights: HashMap<u32, f64> = pages.iter().map(|p| (p.number, p.height)).collect();
    let mut groups: HashMap<(String, i64), Vec<usize>> = HashMap::new();
    for (i, line) in lines.iter().enumerate() {
        let height = heights.get(&line.page).copied().unwrap_or(0.0);
        if height > 0.0 && (line.y < height * 0.08 || line.y > height * 0.92) {
            let mut key = String::new();
            for c in line.text.chars() {
                let c = if c.is_ascii_digit() { '#' } else { c };
                if !(c == '#' && key.ends_with('#')) {
                    key.push(c);
                }
            }
            groups.entry((key, (line.y / 4.0).round() as i64)).or_default().push(i);
        }
    }
    groups.into_values().filter(|g| g.len() >= 3).flatten().collect()
}

const BULLETS: [char; 5] = ['•', '◦', '▪', '‣', '●'];

fn starts_with_bullet(text: &str) -> bool {
    text.starts_with(BULLETS)
}

fn half(size: f64) -> i64 {
    (size * 2.0).round() as i64
}

fn reconstruct(im: &Importer, lines: &[Line], pages: &[Page], fallbacks: &HashMap<u32, &str>) -> Vec<Block> {
    let mut weight: HashMap<i64, usize> = HashMap::new();
    for line in lines {
        *weight.entry(half(line.size)).or_default() += line.text.chars().count();
    }
    let body = weight.iter().max_by_key(|(size, n)| (**n, -**size)).map_or(20, |(s, _)| *s);
    let mut heading_sizes: Vec<i64> =
        weight.keys().copied().filter(|s| *s as f64 >= body as f64 * 1.15).collect();
    heading_sizes.sort_unstable_by(|a, b| b.cmp(a));
    let level =
        |line: &Line| heading_sizes.iter().position(|s| *s == half(line.size)).map(|i| (i + 1).min(6) as u8);
    let mut gaps: Vec<f64> = lines
        .windows(2)
        .filter(|w| w[0].page == w[1].page && half(w[0].size) == body && half(w[1].size) == body)
        .map(|w| w[1].y - w[0].y)
        .filter(|g| *g > 0.0 && *g < body as f64 * 1.5)
        .collect();
    gaps.sort_by(f64::total_cmp);
    let leading = gaps.get(gaps.len() / 2).copied().unwrap_or(body as f64 * 0.6);
    let right = lines.iter().filter(|l| half(l.size) == body).map(|l| l.x1).fold(0.0, f64::max);

    let mut out: Vec<Block> = vec![];
    // Lines of the paragraph being built, with its heading level.
    let mut open: Vec<&Line> = vec![];
    let mut remaining = lines.iter().peekable();
    for page in pages {
        while let Some(line) = remaining.next_if(|l| l.page == page.number) {
            let joins = !starts_with_bullet(&line.text)
                && open.last().is_some_and(|prev| {
                    if half(prev.size) != half(line.size) {
                        return false;
                    }
                    let ended = prev.text.ends_with(['.', '!', '?', ':', '”', '"']);
                    if prev.page != line.page {
                        return level(line).is_none()
                            && !ended
                            && line.text.chars().next().is_some_and(char::is_lowercase);
                    }
                    let gap = line.y - prev.y;
                    let scale = line.size / (body as f64 / 2.0);
                    let indented = line.x0 > prev.x0 + line.size * 0.9 && open.len() > 1;
                    let short = ended && prev.x1 < right - line.size * 4.0;
                    gap > 0.0
                        && gap <= leading * scale.max(1.0) * 1.35
                        && !indented
                        && !(short && level(line).is_none())
                });
            if !joins {
                close(im, &mut open, pages, &level, &mut out);
            }
            open.push(line);
        }
        if let Some(reason) = fallbacks.get(&page.number) {
            close(im, &mut open, pages, &level, &mut out);
            let provenance = Provenance { page: Some(page.number), ..im.native() };
            out.push(Block::new(
                BlockKind::PageFallback { page: page.number, reason: (*reason).into() },
                vec![provenance],
            ));
        }
    }
    close(im, &mut open, pages, &level, &mut out);
    out
}

fn close(
    im: &Importer,
    open: &mut Vec<&Line>,
    pages: &[Page],
    level: &dyn Fn(&Line) -> Option<u8>,
    out: &mut Vec<Block>,
) {
    let lines = std::mem::take(open);
    let Some(first) = lines.first() else { return };
    let mut text = String::new();
    for line in &lines {
        // "recon-" + "struct" was split by the typesetter; "well-" + "Known" was not.
        let hyphenated = text.ends_with('-')
            && text.chars().rev().nth(1).is_some_and(char::is_alphabetic)
            && line.text.chars().next().is_some_and(char::is_lowercase);
        if hyphenated {
            text.pop();
        } else if !text.is_empty() {
            text.push(' ');
        }
        text.push_str(&line.text);
    }
    let mut provenance: Vec<Provenance> = vec![];
    for page in pages.iter().filter(|p| lines.iter().any(|l| l.page == p.number)) {
        let on_page = || lines.iter().filter(|l| l.page == page.number);
        let min = |f: &dyn Fn(&Line) -> f64| on_page().map(|l| f(l)).fold(f64::INFINITY, f64::min);
        let max = |f: &dyn Fn(&Line) -> f64| on_page().map(|l| f(l)).fold(0.0, f64::max);
        let bbox = (!page.rotated && page.width > 0.0 && page.height > 0.0).then(|| {
            let unit = |v: f64, of: f64| ((v / of).clamp(0.0, 1.0) * 10_000.0).round() / 10_000.0;
            [
                unit(min(&|l| l.x0), page.width),
                unit(min(&|l| l.y - l.size * 0.8), page.height),
                unit(max(&|l| l.x1), page.width),
                unit(max(&|l| l.y + l.size * 0.25), page.height),
            ]
        });
        let bbox = bbox.filter(|b| b[0] <= b[2] && b[1] <= b[3]);
        provenance.push(Provenance { page: Some(page.number), bbox, method: "layout".into(), ..im.native() });
    }
    if let Some(item) = text.strip_prefix(BULLETS).map(str::trim_start).filter(|t| !t.is_empty()) {
        let paragraph = BlockKind::Paragraph { inlines: vec![Inline::text(item)] };
        let item = ListItem { blocks: vec![Block::new(paragraph, provenance.clone())] };
        if let Some(Block { kind: BlockKind::List { items, .. }, provenance: whole, .. }) = out.last_mut() {
            items.push(item);
            whole.extend(provenance);
        } else {
            out.push(Block::new(BlockKind::List { ordered: false, start: 1, items: vec![item] }, provenance));
        }
        return;
    }
    let inlines = vec![Inline::text(text.clone())];
    let kind = match level(first).filter(|_| text.chars().count() <= 200) {
        Some(level) => BlockKind::Heading { level, inlines },
        None => BlockKind::Paragraph { inlines },
    };
    out.push(Block::new(kind, provenance));
}

/// Also says whether the file names its own title.
fn metadata(doc: &Document, filename: &str) -> (Metadata, bool) {
    let info = doc.trailer.get(b"Info").ok().and_then(|o| match o {
        Object::Reference(r) => doc.get_object(*r).ok(),
        other => Some(other),
    });
    let read = |key: &[u8]| {
        let bytes = info?.as_dict().ok()?.get(key).ok()?.as_str().ok()?;
        let text = if let Some(rest) = bytes.strip_prefix(&[0xFE, 0xFF]) {
            let units: Vec<u16> =
                rest.as_chunks::<2>().0.iter().map(|p| u16::from_be_bytes([p[0], p[1]])).collect();
            String::from_utf16_lossy(&units)
        } else {
            bytes.iter().map(|b| char::from(*b)).collect()
        };
        let text = text.chars().filter(|c| !c.is_control()).collect::<String>().trim().to_owned();
        (!text.is_empty()).then_some(text)
    };
    let title = read(b"Title");
    let titled = title.is_some();
    let metadata = Metadata {
        title: title.unwrap_or_else(|| title_from(filename)),
        authors: read(b"Author").into_iter().collect(),
        ..Default::default()
    };
    (metadata, titled)
}

/// The largest heading size used more than once starts chapters; otherwise the largest size does.
fn split_chapters(blocks: Vec<Block>, title: &str) -> Vec<Chapter> {
    let mut counts = [0usize; 7];
    for block in &blocks {
        if let BlockKind::Heading { level, .. } = block.kind {
            counts[usize::from(level.min(6))] += 1;
        }
    }
    let split = (1..7).find(|l| counts[*l] > 1).or_else(|| (1..7).find(|l| counts[*l] > 0));
    let mut chapters: Vec<Chapter> = vec![];
    for block in blocks {
        if let BlockKind::Heading { level, .. } = block.kind
            && Some(usize::from(level)) == split
        {
            chapters.push(Chapter {
                title: own_text(&block),
                id: block.id,
                blocks: vec![],
                provenance: block.provenance,
            });
            continue;
        }
        if chapters.is_empty() {
            chapters.push(Chapter { id: new_id(), title: title.into(), blocks: vec![], provenance: vec![] });
        }
        if let Some(chapter) = chapters.last_mut() {
            chapter.blocks.push(block);
        }
    }
    chapters
}

/// Tells "encrypted in a way the library cannot open" apart from "damaged".
fn has_encrypt_entry(bytes: &[u8]) -> bool {
    bytes.windows(9).rposition(|w| w == b"/Encrypt ").is_some()
}
