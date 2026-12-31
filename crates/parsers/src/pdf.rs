use std::{
    collections::{HashMap, HashSet},
    panic::catch_unwind,
};

use hayro_syntax::{LoadPdfError, Pdf};
use metabiblos_model::*;

use crate::{ParseError, context::*, links::tidy, pdf_text::*, title_from};

pub(crate) fn parse(im: &mut Importer, bytes: &[u8]) -> Result<(Metadata, Vec<Chapter>), ParseError> {
    im.progress("open", 0.05);
    let entries = encryption_entries(bytes);
    let malformed = || {
        if !entries.is_empty() {
            return encrypted();
        }
        if bytes.windows(12).any(|w| w == b"BrotliDecode") {
            return ParseError::new(
                "UNSUPPORTED_PDF",
                "This PDF uses Brotli compression, which is not supported yet. Saving it again from a PDF reader may help.",
            );
        }
        ParseError::new(
            "MALFORMED_PDF",
            "This PDF is too damaged to open: no pages could be found in it. Try downloading it again.",
        )
    };
    let pdf = catch_unwind(|| Pdf::new(bytes.to_vec())).map_err(|_| malformed())?.map_err(|e| match e {
        LoadPdfError::Decryption(_) => encrypted(),
        LoadPdfError::Invalid => malformed(),
    })?;
    if is_encrypted(&pdf, &entries) {
        return Err(encrypted());
    }
    let count = pdf.pages().len();
    if count == 0 {
        return Err(malformed());
    }
    if count > im.limits.pages {
        return Err(ParseError::new(
            "PAGE_LIMIT",
            format!("The PDF has more than {} pages.", im.limits.pages),
        ));
    }

    let mut info: Vec<Page> = vec![];
    let mut lines: Vec<Line> = vec![];
    for index in 0..count {
        im.progress("extract", 0.05 + 0.75 * index as f32 / count as f32);
        let (page, mut found) = read_page(&pdf, index);
        info.push(page);
        lines.append(&mut found);
    }
    let on_pages: HashSet<u32> = lines.iter().map(|l| l.page).collect();
    let pages_where = |test: &dyn Fn(&Page) -> bool| {
        info.iter().filter(|p| test(p)).map(|p| p.number).collect::<Vec<u32>>()
    };
    let failed = pages_where(&|p| p.failed);
    let unreadable = pages_where(&|p| p.unreadable);
    let no_text = pages_where(&|p| !p.failed && !p.unreadable && !on_pages.contains(&p.number));
    let with_images = pages_where(&|p| p.has_images);
    if lines.is_empty() {
        return Err(if !unreadable.is_empty() {
            ParseError::new(
                "OCR_REQUIRED",
                "This PDF does not record which letters its shapes stand for, so its text cannot be read. Text recognition (OCR) is not available yet.",
            )
        } else if !with_images.is_empty() {
            ParseError::new(
                "OCR_REQUIRED",
                "This PDF is a scan: its pages are pictures with no text layer. Text recognition (OCR) is not available yet, so nothing was imported.",
            )
        } else if !failed.is_empty() {
            ParseError::new("MALFORMED_PDF", "No page of this PDF could be read.")
        } else {
            ParseError::new("NO_CONTENT", "This PDF contains no text or images.")
        });
    }

    im.progress("reconstruct", 0.85);
    im.report(
        Severity::Info,
        "PDF_BASIC_EXTRACTION",
        "PDF stores positioned letters, not structure. Headings, paragraphs and reading order were inferred from layout.",
        "Compare the result with the original pages.",
    );
    let fixed = FixedWidth::learn(&lines);
    lines.iter_mut().for_each(|l| l.code = fixed.covers(l));
    let furniture = running_furniture(&lines, &info);
    if !furniture.is_empty() {
        let mut names: Vec<&str> = furniture.iter().map(|i| lines[*i].text.trim()).collect();
        names.sort_unstable();
        names.dedup();
        let more = names.len().saturating_sub(3);
        names.truncate(3);
        let more = if more > 0 { format!(" and {more} more") } else { String::new() };
        im.report(
            Severity::Info,
            "PDF_RUNNING_TEXT_REMOVED",
            format!(
                "{} header, footer or page-number line(s) were left out: {}{more}.",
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
    let (lines, irregular) = reading_order(lines);
    if !irregular.is_empty() {
        im.warn(
            "PDF_LAYOUT_UNCERTAIN",
            format!("Tables or diagrams on {}: reading order may be wrong.", page_list(&irregular)),
            "Check these pages against the source.",
        );
    }
    let unmapped = lines.iter().flat_map(|l| l.text.chars()).filter(|c| is_unmapped(*c)).count();
    if unmapped > 0 {
        im.warn(
            "PDF_UNKNOWN_CHARACTERS",
            format!("{unmapped} character(s), often math symbols, have no text equivalent in this PDF and may look wrong."),
            "Compare formulas with the original pages.",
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
            format!("{} could not be fully read; some text is missing there.", page_list(&failed)),
            "",
        );
    }

    let guessed = pages_where(&|p| p.guessed);
    if !guessed.is_empty() {
        im.warn(
            "PDF_TEXT_GUESSED",
            format!(
                "Some fonts on {} do not name their letters, so they were worked out from codes.",
                page_list(&guessed)
            ),
            "Check these pages for wrong letters and symbols.",
        );
    }
    if !unreadable.is_empty() {
        im.warn(
            "PDF_TEXT_UNREADABLE",
            format!(
                "The file does not say which letters are used on {}. A placeholder marks each page.",
                page_list(&unreadable)
            ),
            "Text recognition (OCR) is not available yet.",
        );
    }

    let mut fallbacks: HashMap<u32, &str> = HashMap::new();
    fallbacks
        .extend(unreadable.iter().map(|p| (*p, "This page's letters cannot be identified without OCR.")));
    fallbacks.extend(no_text.iter().map(|p| (*p, "This page has no text layer and needs OCR.")));
    fallbacks.extend(failed.iter().map(|p| (*p, "This page could not be fully read.")));
    let mut blocks = reconstruct(im, &lines, &info, &fallbacks, &fixed);
    let (mut metadata, titled) = metadata(&pdf, im.filename);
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
    let outline = outline(&pdf);
    let chapters = split_by_outline(blocks, &outline, &metadata.title)
        .unwrap_or_else(|blocks| split_chapters(blocks, &metadata.title));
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

fn is_unmapped(c: char) -> bool {
    matches!(c, '\u{e000}'..='\u{f8ff}' | '\u{fffd}')
}

/// Widths used by fixed-width fonts. The extractor does not name fonts, but only a fixed-width
/// font gives "i" and "m" the same advance.
#[derive(Default)]
struct FixedWidth {
    widths: HashSet<i32>,
    /// Widths that proportional text hardly ever uses, so short runs can be trusted too.
    distinct: HashSet<i32>,
}

impl FixedWidth {
    fn learn(lines: &[Line]) -> Self {
        #[derive(Default)]
        struct Seen {
            narrow: HashSet<char>,
            wide: HashSet<char>,
            count: usize,
            in_runs: usize,
        }
        let mut seen: HashMap<i32, Seen> = HashMap::new();
        for line in lines {
            for (i, glyph) in line.glyphs.iter().enumerate() {
                let Some(c) = line.text[glyph.start..].chars().next().filter(|c| *c != ' ') else { continue };
                let entry = seen.entry(glyph.width).or_default();
                entry.count += 1;
                if "il.:;|'".contains(c) {
                    entry.narrow.insert(c);
                } else if "mwMW".contains(c) {
                    entry.wide.insert(c);
                }
                let same = |j: Option<usize>| {
                    j.and_then(|j| line.glyphs.get(j)).is_some_and(|g| g.width == glyph.width)
                };
                entry.in_runs += usize::from(same(i.checked_sub(1)) || same(Some(i + 1)));
            }
        }
        let fixed = |s: &Seen| s.narrow.len() >= 2 && !s.wide.is_empty() && s.count >= 20;
        let clean = |s: &Seen| s.in_runs * 10 >= s.count * 9;
        Self {
            widths: seen.iter().filter(|(_, s)| fixed(s)).map(|(w, _)| *w).collect(),
            distinct: seen.iter().filter(|(_, s)| fixed(s) && clean(s)).map(|(w, _)| *w).collect(),
        }
    }

    fn covers(&self, line: &Line) -> bool {
        let mut width = None;
        let mut letters = 0;
        for glyph in &line.glyphs {
            let c = line.text[glyph.start..].chars().next().unwrap_or(' ');
            if c == ' ' {
                continue;
            }
            // Arrows and box drawing are often borrowed from another font.
            if !c.is_ascii() {
                continue;
            }
            if !self.widths.contains(&glyph.width) || width.is_some_and(|w| w != glyph.width) {
                return false;
            }
            width = Some(glyph.width);
            letters += usize::from(!c.is_ascii_digit());
        }
        letters > 0 || width.is_some_and(|w| self.distinct.contains(&w))
    }

    /// Splits text into prose and code pieces, for code words inside a sentence.
    fn pieces(&self, line: &Line) -> Vec<(String, bool)> {
        let mut out: Vec<(String, bool)> = vec![];
        let mut push = |text: &str, code: bool| match out.last_mut() {
            Some((last, kind)) if *kind == code => last.push_str(text),
            _ if text.is_empty() => {}
            _ => out.push((text.to_owned(), code)),
        };
        let end_of = |i: usize| line.glyphs.get(i).map_or(line.text.len(), |g| g.start);
        let char_at = |i: usize| line.text[line.glyphs[i].start..].chars().next().unwrap_or(' ');
        let mut i = 0;
        let mut done = 0;
        while i < line.glyphs.len() {
            let width = line.glyphs[i].width;
            let mut end = i;
            if self.distinct.contains(&width) && char_at(i) != ' ' {
                while end < line.glyphs.len() && line.glyphs[end].width == width {
                    end += 1;
                }
                while end > i && char_at(end - 1) == ' ' {
                    end -= 1;
                }
            }
            let run = || (i..end).map(char_at);
            let boundary = (i == 0 || !line.text[..line.glyphs[i].start].ends_with(char::is_alphanumeric))
                && (end >= line.glyphs.len() || !char_at(end).is_alphanumeric());
            if end >= i + 2 && boundary && run().any(|c| !c.is_ascii_digit()) {
                push(&line.text[done..line.glyphs[i].start], false);
                // The next glyph's start would include a space added between glyphs.
                let last = line.glyphs[end - 1].start;
                let stop = last + char_at(end - 1).len_utf8().max(1);
                push(&line.text[line.glyphs[i].start..stop], true);
                done = stop;
                i = end;
            } else {
                i = i.max(end.saturating_sub(1)) + 1;
            }
        }
        push(&line.text[done..end_of(line.glyphs.len())], false);
        out
    }
}

/// Groups line indexes that share a baseline, top to bottom and left to right.
fn rows(lines: &[Line], mut indexes: Vec<usize>) -> Vec<Vec<usize>> {
    indexes.sort_by(|a, b| lines[*a].y.total_cmp(&lines[*b].y));
    let mut out: Vec<Vec<usize>> = vec![];
    for i in indexes {
        match out.last_mut() {
            Some(row) if lines[i].y - lines[row[0]].y <= lines[i].size.min(lines[row[0]].size) * 0.4 => {
                row.push(i)
            }
            _ => out.push(vec![i]),
        }
    }
    for row in &mut out {
        row.sort_by(|a, b| lines[*a].x0.total_cmp(&lines[*b].x0));
    }
    out
}

fn by_page(lines: &[Line]) -> Vec<(u32, Vec<usize>)> {
    let mut out: Vec<(u32, Vec<usize>)> = vec![];
    for (i, line) in lines.iter().enumerate() {
        match out.last_mut() {
            Some((page, group)) if *page == line.page && lines[group[0]].turn == line.turn => group.push(i),
            _ => out.push((line.page, vec![i])),
        }
    }
    out
}

/// Finds headers and footers. Only the outermost row at each edge qualifies, and only if it
/// repeats on other pages or carries the running page number, so body text is never at risk.
fn running_furniture(lines: &[Line], pages: &[Page]) -> HashSet<usize> {
    let heights: HashMap<u32, f64> = pages.iter().map(|p| (p.number, p.height)).collect();
    // Line indexes, text, page, offsets between printed and physical page number, rounded height.
    type Edge = (Vec<usize>, String, u32, Vec<i64>, i64);
    let mut edges: Vec<Edge> = vec![];
    for (page, indexes) in by_page(lines) {
        if lines[indexes[0]].turn != 0 {
            continue;
        }
        let height = heights.get(&page).copied().unwrap_or(0.0);
        let rows = rows(lines, indexes);
        let top = rows.first().filter(|r| lines[r[0]].y < height * 0.12);
        let bottom = rows.last().filter(|r| lines[r[0]].y > height * 0.88);
        for row in top.into_iter().chain(bottom) {
            let text = row.iter().map(|i| lines[*i].text.trim()).collect::<Vec<_>>().join(" ");
            // "40/721" and "Page 40" both carry the page number.
            let numbers = text.split(|c: char| !c.is_ascii_digit()).filter_map(|n| n.parse::<i64>().ok());
            let offsets = numbers.take(8).map(|n| n - i64::from(page)).collect();
            let y = (lines[row[0]].y / 4.0).round() as i64;
            edges.push((row.clone(), text, page, offsets, y));
        }
    }
    let mut offsets: HashMap<i64, HashSet<u32>> = HashMap::new();
    let mut repeats: HashMap<(String, i64), HashSet<u32>> = HashMap::new();
    let key = |text: &str, y: i64| (text.to_owned(), y);
    for (_, text, page, numbers, y) in &edges {
        for n in numbers {
            offsets.entry(*n).or_default().insert(*page);
        }
        repeats.entry(key(text, *y)).or_default().insert(*page);
    }
    // Unnumbered pages shift the offset during a book, so agreement among neighbours is enough.
    let numbered = |n: i64, page: u32| {
        let seen = &offsets[&n];
        let near = (page.saturating_sub(4)..=page + 4).filter(|p| seen.contains(p)).count();
        near >= 4 || (seen.len() >= 3 && seen.len() * 4 >= pages.len())
    };
    let mut out = HashSet::new();
    for (row, text, page, numbers, y) in &edges {
        let count = repeats[&key(text, *y)].len();
        // Code repeats by nature ("}" or "#[test]"), so it needs far more evidence.
        let code = row.iter().all(|i| lines[*i].code);
        let repeated = count >= if code { 3.max(pages.len() / 2) } else { 3 };
        if text.chars().count() <= 160 && (repeated || numbers.iter().any(|n| numbered(*n, *page))) {
            out.extend(row);
        }
    }
    out
}

/// Finds the empty strip between two columns. Returns the left edge of the right column.
fn gutter(lines: &[Line], indexes: &[usize], known: Option<f64>) -> Option<f64> {
    let code = indexes.iter().filter(|i| lines[**i].code).count();
    if indexes.len() < 4 || code * 2 > indexes.len() {
        return None;
    }
    let mut starts: Vec<(f64, usize)> = vec![];
    for i in indexes {
        let x = lines[*i].x0;
        match starts.iter_mut().find(|s| (s.0 - x).abs() < 3.0) {
            Some(s) => {
                s.0 = s.0.min(x);
                s.1 += 1;
            }
            None => starts.push((x, 1)),
        }
    }
    let rows_of = |side: &[&Line]| {
        let mut ys: Vec<f64> = side.iter().map(|l| l.y).collect();
        ys.sort_by(f64::total_cmp);
        ys.dedup_by(|a, b| (*a - *b).abs() < 2.0);
        ys.len()
    };
    let mut best: Option<(usize, f64)> = None;
    for (x, _) in starts.into_iter().filter(|s| s.1 >= 2) {
        let (mut left, mut right, mut crossing) = (vec![], vec![], 0);
        for i in indexes {
            let line = &lines[*i];
            if line.x1 <= x - line.size * 0.5 {
                left.push(line);
            } else if line.x0 >= x - 1.0 {
                right.push(line);
            } else {
                crossing += 1;
            }
        }
        // A page that follows two-column pages may end with only a few lines on the right.
        let needed = if known.is_some_and(|k| (k - x).abs() < 4.0) { 2 } else { 6 };
        let (l, r) = (rows_of(&left), rows_of(&right));
        // Short cells on either side mean a table, which reads row by row.
        let average =
            |side: &[&Line]| side.iter().map(|l| l.text.chars().count()).sum::<usize>() / side.len().max(1);
        let wide = average(&left) >= 14 && average(&right) >= 14;
        if l.min(r) >= needed
            && wide
            && crossing * 4 <= left.len() + right.len()
            && best.is_none_or(|b| l.min(r) > b.0)
        {
            best = Some((l.min(r), x));
        }
    }
    best.map(|b| b.1)
}

/// Splits indexes into groups that each read as a single column, in reading order.
fn columns(
    lines: &[Line],
    indexes: Vec<usize>,
    known: Option<f64>,
    depth: u8,
    out: &mut Vec<Vec<usize>>,
) -> Option<f64> {
    let Some(x) = gutter(lines, &indexes, known).filter(|_| depth < 4) else {
        if !indexes.is_empty() {
            out.push(indexes);
        }
        return None;
    };
    // Lines that cross the gutter, such as headings, divide the page into bands.
    let (mut left, mut right): (Vec<usize>, Vec<usize>) = (vec![], vec![]);
    let flush = |left: &mut Vec<usize>, right: &mut Vec<usize>, out: &mut Vec<Vec<usize>>| {
        for side in [std::mem::take(left), std::mem::take(right)] {
            columns(lines, side, None, depth + 1, out);
        }
    };
    let mut sorted = indexes;
    sorted.sort_by(|a, b| lines[*a].y.total_cmp(&lines[*b].y));
    let mut across: Vec<usize> = vec![];
    for i in sorted {
        let line = &lines[i];
        let crosses = line.x0 < x - 1.0 && line.x1 > x - line.size * 0.5;
        if crosses {
            flush(&mut left, &mut right, out);
            across.push(i);
            continue;
        }
        if !across.is_empty() {
            out.push(std::mem::take(&mut across));
        }
        if line.x0 >= x - 1.0 { right.push(i) } else { left.push(i) }
    }
    flush(&mut left, &mut right, out);
    if !across.is_empty() {
        out.push(across);
    }
    Some(x)
}

/// Orders each page by position, because programs draw text in any order (Chrome paints code after
/// prose). Also names pages where rows hold several separate pieces, as tables and diagrams do.
fn reading_order(lines: Vec<Line>) -> (Vec<Line>, Vec<u32>) {
    let mut out = Vec::with_capacity(lines.len());
    let mut irregular: Vec<u32> = vec![];
    let mut known = None;
    for (page, indexes) in by_page(&lines) {
        let mut groups = vec![];
        known = columns(&lines, indexes, known, 0, &mut groups).or(known);
        let mut shared = 0;
        for row in groups.into_iter().flat_map(|g| rows(&lines, g)) {
            shared += usize::from(row.len() > 1 && !row.iter().all(|i| lines[*i].code));
            let mut parts = row.into_iter().map(|i| lines[i].clone());
            let Some(mut line) = parts.next() else { continue };
            for part in parts {
                let gap = part.x0 - line.x1;
                let spaces = if line.code && part.code {
                    (gap / (line.size * 0.6)).round().clamp(0.0, 200.0) as usize
                } else {
                    usize::from(gap > line.size.max(part.size) * 0.11 && !line.text.ends_with(' '))
                };
                line.text.push_str(&" ".repeat(spaces));
                let shift = line.text.len();
                line.glyphs.extend(part.glyphs.iter().map(|g| Glyph { start: g.start + shift, ..*g }));
                line.text.push_str(&part.text);
                line.x1 = line.x1.max(part.x1);
                if part.size > line.size {
                    (line.size, line.y) = (part.size, part.y);
                }
                line.gapped |= gap > line.size * 1.5;
                line.bold &= part.bold;
                line.code &= part.code;
            }
            out.push(line);
        }
        if shared >= 3 && irregular.last() != Some(&page) {
            irregular.push(page);
        }
    }
    (out, irregular)
}

const BULLETS: [char; 6] = ['•', '◦', '▪', '‣', '●', '■'];

fn starts_with_bullet(text: &str) -> bool {
    text.trim_start().starts_with(BULLETS)
}

fn half(size: f64) -> i64 {
    (size * 2.0).round() as i64
}

/// Sizes and spacing of ordinary text, which everything else is judged against.
struct Metrics {
    /// Half points.
    body: i64,
    leading: f64,
    headings: Vec<i64>,
    /// Bold stands out, so a bold line on its own is a heading.
    bold_stands_out: bool,
}

impl Metrics {
    fn measure(lines: &[Line], pages: usize) -> Self {
        let mut weight: HashMap<i64, (usize, HashSet<u32>)> = HashMap::new();
        for line in lines.iter().filter(|l| !l.code) {
            let entry = weight.entry(half(line.size)).or_default();
            entry.0 += line.text.chars().count();
            entry.1.insert(line.page);
        }
        let body = weight.iter().max_by_key(|(size, n)| (n.0, -**size)).map_or(20, |(s, _)| *s);
        // A size seen on only a page or two is a diagram or title page, not a heading style.
        let enough = if pages > 50 { 3 } else { 1 };
        let mut headings: Vec<i64> = weight
            .iter()
            .filter(|(size, seen)| **size as f64 >= body as f64 * 1.15 && seen.1.len() >= enough)
            .map(|(size, _)| *size)
            .collect();
        headings.sort_unstable_by(|a, b| b.cmp(a));
        let mut gaps: Vec<f64> = lines
            .windows(2)
            .filter(|w| w[0].page == w[1].page && half(w[0].size) == body && half(w[1].size) == body)
            .map(|w| w[1].y - w[0].y)
            .filter(|g| *g > 0.0 && *g < body as f64 * 1.5)
            .collect();
        gaps.sort_by(f64::total_cmp);
        let bold = lines.iter().filter(|l| l.bold && !l.code).count();
        let leading = gaps.get(gaps.len() / 2).copied().unwrap_or(body as f64 * 0.6);
        Self { body, leading, headings, bold_stands_out: bold * 4 < lines.len() }
    }

    fn level(&self, line: &Line) -> Option<u8> {
        if !line.text.chars().any(char::is_alphabetic) {
            return None;
        }
        if let Some(rank) = self.headings.iter().position(|s| *s == half(line.size)) {
            return Some((rank + 1).min(6) as u8);
        }
        let sentence = line.text.trim_end().ends_with(['.', ',', ';', ':']);
        let bold = line.bold && !line.gapped && !line.code && self.bold_stands_out;
        (bold && !sentence && half(line.size) + 1 >= self.body && line.text.chars().count() >= 4)
            .then_some((self.headings.len() + 1).min(6) as u8)
    }

    fn is_code(&self, line: &Line) -> bool {
        line.code && self.level(line).is_none()
    }

    /// `right` is how far lines around the previous one reach.
    fn joins(&self, open: &[&Line], line: &Line, right: f64) -> bool {
        let Some(prev) = open.last() else { return false };
        if prev.turn != line.turn {
            return false;
        }
        let gap = line.y - prev.y;
        // The next page, or the top of the next column.
        let jumped = prev.page != line.page || gap <= 0.0;
        if self.is_code(prev) != self.is_code(line) {
            // A wrapped sentence can leave a line holding nothing but a code word.
            let mid = !prev.text.trim_end().ends_with(['.', ':', '!', '?']);
            let left = (line.x0 - open[0].x0).abs() < 1.0;
            return !self.is_code(open[0]) && !jumped && left && mid && gap <= self.leading * 1.15;
        }
        if self.is_code(line) {
            return open.iter().all(|l| self.is_code(l))
                && (prev.page != line.page || (gap > 0.0 && gap <= line.size * 3.2));
        }
        if starts_with_bullet(&line.text) || self.level(prev) != self.level(line) {
            return false;
        }
        let heading = self.level(line).is_some();
        if !heading && (half(prev.size) - half(line.size)).abs() > 2 {
            return false;
        }
        let ended = prev.text.trim_end().ends_with(['.', '!', '?', ':', '”', '"']);
        if jumped {
            return !heading
                && !line.gapped
                && !ended
                && line.text.trim_start().starts_with(char::is_lowercase);
        }
        let scale = line.size / (self.body as f64 / 2.0);
        if gap > self.leading * scale.max(1.0) * 1.35 {
            return false;
        }
        if heading {
            return true;
        }
        // Hanging text under a bullet is indented relative to it and still belongs to it.
        let hanging = starts_with_bullet(&open[0].text) && (!ended || line.x0 > open[0].x0 + line.size * 0.3);
        if line.x0 > prev.x0 + line.size * 0.9 && !hanging && ended {
            return false;
        }
        if hanging {
            return true;
        }
        // The next word would have fitted, so the line was ended on purpose.
        let letters = line.text.chars().count().max(1) as f64;
        let word = line.text.split_whitespace().next().map_or(0, |w| w.chars().count()) as f64;
        let slack = if ended { 0.5 } else { 1.0 };
        right - prev.x1 < word * (line.x1 - line.x0) / letters + line.size * slack
    }

    /// How far the block around each line reaches to the right.
    fn reach(&self, lines: &[Line]) -> Vec<f64> {
        let same = |a: &Line, b: &Line| {
            let gap = b.y - a.y;
            a.page == b.page
                && a.turn == b.turn
                && self.is_code(a) == self.is_code(b)
                && self.level(a) == self.level(b)
                && gap > 0.0
                && gap <= self.leading * 2.2
                && (a.x0 - b.x0).abs() <= a.size * 2.5
        };
        lines
            .chunk_by(same)
            .flat_map(|run| {
                let right = run.iter().map(|l| l.x1).fold(0.0, f64::max);
                std::iter::repeat_n(right, run.len())
            })
            .collect()
    }
}

fn reconstruct(
    im: &Importer,
    lines: &[Line],
    pages: &[Page],
    fallbacks: &HashMap<u32, &str>,
    fixed: &FixedWidth,
) -> Vec<Block> {
    let metrics = Metrics::measure(lines, pages.len());
    let numbered: HashMap<u32, &Page> = pages.iter().map(|p| (p.number, p)).collect();
    let mut out: Vec<Block> = vec![];
    let mut open: Vec<&Line> = vec![];
    let reach = metrics.reach(lines);
    let mut right = 0.0;
    let mut remaining = lines.iter().zip(&reach).peekable();
    let close = |open: &mut Vec<&Line>, out: &mut Vec<Block>| {
        let lines = std::mem::take(open);
        if !lines.is_empty() {
            push_block(im, &lines, &numbered, &metrics, fixed, out);
        }
    };
    for page in pages {
        while let Some((line, reach)) = remaining.next_if(|l| l.0.page == page.number) {
            if !metrics.joins(&open, line, right) {
                close(&mut open, &mut out);
            }
            open.push(line);
            right = *reach;
        }
        if let Some(reason) = fallbacks.get(&page.number) {
            close(&mut open, &mut out);
            let provenance = Provenance { page: Some(page.number), ..im.native() };
            out.push(Block::new(
                BlockKind::PageFallback { page: page.number, reason: (*reason).into() },
                vec![provenance],
            ));
        }
    }
    close(&mut open, &mut out);
    out
}

fn provenance(im: &Importer, lines: &[&Line], pages: &HashMap<u32, &Page>) -> Vec<Provenance> {
    let mut out = vec![];
    for on_page in lines.chunk_by(|a, b| a.page == b.page) {
        let number = on_page[0].page;
        let Some(page) = pages.get(&number) else { continue };
        let min = |f: &dyn Fn(&Line) -> f64| on_page.iter().map(|l| f(l)).fold(f64::INFINITY, f64::min);
        let max = |f: &dyn Fn(&Line) -> f64| on_page.iter().map(|l| f(l)).fold(0.0, f64::max);
        let upright = !page.rotated && on_page.iter().all(|l| l.turn == 0);
        let bbox = (upright && page.width > 0.0 && page.height > 0.0).then(|| {
            let unit = |v: f64, of: f64| ((v / of).clamp(0.0, 1.0) * 10_000.0).round() / 10_000.0;
            [
                unit(min(&|l| l.x0), page.width),
                unit(min(&|l| l.y - l.size * 0.8), page.height),
                unit(max(&|l| l.x1), page.width),
                unit(max(&|l| l.y + l.size * 0.25), page.height),
            ]
        });
        let bbox = bbox.filter(|b| b[0] <= b[2] && b[1] <= b[3]);
        out.push(Provenance { page: Some(number), bbox, method: "layout".into(), ..im.native() });
    }
    out
}

/// Rebuilds indentation and blank lines from positions.
fn code_text(lines: &[&Line]) -> String {
    let advance = lines
        .iter()
        .filter(|l| l.text.chars().count() >= 3)
        .map(|l| (l.x1 - l.x0) / l.text.chars().count() as f64)
        .fold(0.0, f64::max);
    let advance = if advance > 0.0 { advance } else { lines[0].size * 0.6 };
    let left = lines.iter().map(|l| l.x0).fold(f64::INFINITY, f64::min);
    let mut gaps: Vec<f64> =
        lines.windows(2).filter(|w| w[0].page == w[1].page).map(|w| w[1].y - w[0].y).collect();
    gaps.sort_by(f64::total_cmp);
    let step = gaps.get(gaps.len() / 4).copied().unwrap_or(0.0);
    let mut out = String::new();
    for (i, line) in lines.iter().enumerate() {
        if i > 0 {
            out.push('\n');
            if lines[i - 1].page == line.page && step > 0.0 && line.y - lines[i - 1].y > step * 1.6 {
                out.push('\n');
            }
        }
        let indent = ((line.x0 - left) / advance).round().clamp(0.0, 200.0) as usize;
        out.push_str(&" ".repeat(indent));
        out.push_str(line.text.trim_end());
    }
    out
}

fn push_block(
    im: &Importer,
    lines: &[&Line],
    pages: &HashMap<u32, &Page>,
    metrics: &Metrics,
    fixed: &FixedWidth,
    out: &mut Vec<Block>,
) {
    let provenance = provenance(im, lines, pages);
    if metrics.is_code(lines[0]) {
        out.push(Block::new(BlockKind::Code { language: String::new(), text: code_text(lines) }, provenance));
        return;
    }
    let mut run: Vec<Inline> = vec![];
    let mut tail = String::new();
    for line in lines {
        // "recon-" + "struct" was split by the typesetter; "well-" + "Known" was not.
        let trimmed = line.text.trim_start();
        let hyphenated = tail.ends_with(['-', '\u{ad}', '\u{2010}'])
            && tail.chars().rev().nth(1).is_some_and(char::is_alphabetic)
            && trimmed.starts_with(char::is_lowercase);
        if hyphenated && let Some(Inline::Text { value }) = run.last_mut() {
            value.truncate(value.trim_end().len());
            value.pop();
        } else if !run.is_empty() {
            run.push(Inline::text(" "));
        }
        for (value, code) in fixed.pieces(line) {
            run.push(if code { Inline::Code { value } } else { Inline::text(value) });
        }
        tail = line.text.trim_end().to_owned();
    }
    let mut inlines = tidy(run);
    if starts_with_bullet(&lines[0].text)
        && let Some(Inline::Text { value }) = inlines.first_mut()
    {
        *value = value.trim_start().trim_start_matches(BULLETS).to_owned();
        let inlines = tidy(inlines);
        if inlines.is_empty() {
            return;
        }
        let item =
            ListItem { blocks: vec![Block::new(BlockKind::Paragraph { inlines }, provenance.clone())] };
        if let Some(Block { kind: BlockKind::List { items, .. }, provenance: whole, .. }) = out.last_mut() {
            items.push(item);
            whole.extend(provenance);
        } else {
            out.push(Block::new(BlockKind::List { ordered: false, start: 1, items: vec![item] }, provenance));
        }
        return;
    }
    if inlines.is_empty() {
        return;
    }
    let kind = match metrics.level(lines[0]).filter(|_| inline_text(&inlines).chars().count() <= 200) {
        Some(level) => BlockKind::Heading { level, inlines },
        None => BlockKind::Paragraph { inlines },
    };
    out.push(Block::new(kind, provenance));
}

/// Uses the author's own bookmarks as chapters. Hands the blocks back if there are too few.
fn split_by_outline(
    blocks: Vec<Block>,
    outline: &[(usize, String, u32)],
    title: &str,
) -> Result<Vec<Chapter>, Vec<Block>> {
    // Skip a level that only wraps the whole book.
    let count = |l: usize| outline.iter().filter(|e| e.0 == l).count();
    let mut levels: Vec<usize> = outline.iter().map(|e| e.0).collect();
    levels.sort_unstable();
    levels.dedup();
    let pages = blocks.iter().filter_map(|b| b.provenance.first()?.page).max().unwrap_or(1) as usize;
    let Some(start) = levels.iter().position(|l| count(*l) >= 3) else { return Err(blocks) };
    // Big books bookmark parts first. Go down to chapters while the pieces are too long to use.
    let mut level = levels[start];
    for next in &levels[start + 1..] {
        let entries = outline.iter().filter(|e| e.0 <= level).count();
        if pages / entries <= 40 || entries + count(*next) > 400 {
            break;
        }
        level = *next;
    }
    let mut entries: Vec<(&str, u32)> =
        outline.iter().filter(|e| e.0 <= level).map(|e| (e.1.as_str(), e.2)).collect();
    entries.sort_by_key(|e| e.1);
    let fold =
        |s: &str| s.chars().filter(|c| c.is_alphanumeric()).flat_map(char::to_lowercase).collect::<String>();
    let page_of = |b: &Block| b.provenance.first().and_then(|p| p.page).unwrap_or(0);
    let mut starts: Vec<(usize, &str, bool)> = vec![];
    for (name, page) in entries {
        let from = starts.last().map_or(0, |s| s.0 + 1).max(blocks.partition_point(|b| page_of(b) < page));
        let wanted = fold(name);
        let on_page = blocks[from.min(blocks.len())..].iter().take_while(|b| page_of(b) == page);
        let hit = on_page.clone().position(|b| {
            let text = fold(&own_text(b));
            !text.is_empty()
                && matches!(b.kind, BlockKind::Heading { .. } | BlockKind::Paragraph { .. })
                && (text == wanted || (text.chars().count() >= 4 && wanted.ends_with(&text)))
        });
        match hit {
            Some(at) => starts.push((from + at, name, true)),
            None if from < blocks.len() => starts.push((from, name, false)),
            None => {}
        }
    }
    let mut chapters: Vec<Chapter> = vec![];
    let mut starts = starts.into_iter().peekable();
    for (i, block) in blocks.into_iter().enumerate() {
        if let Some((_, name, is_heading)) = starts.next_if(|s| s.0 == i) {
            let provenance = block.provenance.clone();
            let id = if is_heading { block.id.clone() } else { new_id() };
            chapters.push(Chapter { id, title: name.into(), blocks: vec![], provenance });
            if is_heading {
                continue;
            }
        }
        if chapters.is_empty() {
            chapters.push(Chapter { id: new_id(), title: title.into(), blocks: vec![], provenance: vec![] });
        }
        if let Some(chapter) = chapters.last_mut() {
            chapter.blocks.push(block);
        }
    }
    Ok(chapters)
}

/// Also says whether the file names its own title.
fn metadata(pdf: &Pdf, filename: &str) -> (Metadata, bool) {
    let info = pdf.metadata();
    let read = |value: &Option<Box<[u8]>>| value.as_deref().and_then(text);
    let title = read(&info.title);
    let titled = title.is_some();
    let metadata = Metadata {
        title: title.unwrap_or_else(|| title_from(filename)),
        authors: read(&info.author).into_iter().collect(),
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
