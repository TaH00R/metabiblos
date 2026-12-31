use std::{
    collections::{HashMap, HashSet},
    ops::Range,
    panic::catch_unwind,
};

use hayro_syntax::{LoadPdfError, Pdf};
use metabiblos_model::*;

use crate::{
    ParseError,
    context::*,
    links::tidy,
    parallel::ordered,
    pdf_image,
    pdf_regions::{self, Kind, Region},
    pdf_symbols::Fonts,
    pdf_text::*,
    title_from,
};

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

    let mut fonts = Fonts::default();
    pdf.pages().iter().for_each(|page| fonts.learn(page));
    let mut info: Vec<Page> = vec![];
    let mut lines: Vec<Line> = vec![];
    let read = |reader: &mut Reader<'_>, index: usize| reader.page(index);
    for (page, mut found) in ordered(count, || Reader::new(&pdf, &fonts), read, &mut |done| {
        im.progress("extract", 0.05 + 0.4 * done)
    }) {
        info.push(page);
        lines.append(&mut found);
    }
    let on_pages: HashSet<u32> = lines.iter().map(|l| l.page).collect();
    let pages_where = |test: &dyn Fn(&Page) -> bool| {
        info.iter().filter(|p| test(p)).map(|p| p.number).collect::<Vec<u32>>()
    };
    let failed = pages_where(&|p| p.failed);
    let unreadable = pages_where(&|p| p.unreadable);
    // Pages left blank on purpose have nothing to report.
    let no_text = pages_where(&|p| {
        !p.failed && !p.unreadable && !on_pages.contains(&p.number) && (p.has_images || !p.marks.is_empty())
    });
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

    im.progress("reconstruct", 0.5);
    im.report(
        Severity::Info,
        "PDF_BASIC_EXTRACTION",
        "PDF stores positioned letters, not structure. Headings, paragraphs and reading order were inferred from layout.",
        "Compare the result with the original pages.",
    );
    let fixed = FixedWidth::learn(&lines);
    lines.iter_mut().for_each(|l| l.code = fixed.covers(l));
    lone_brackets(&mut lines);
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
    let metrics = Metrics::measure(&lines, info.len());
    let (lines, regions) = pdf_regions::find(lines, &info, &metrics);
    let body = metrics.body as f64 / 2.0;
    let deadline = im.soft_deadline();
    let (images, late) =
        pdf_image::cut(&pdf, &regions, body, deadline, &mut |done| im.progress("pictures", 0.5 + 0.4 * done));
    let assets: Vec<Option<String>> = images
        .into_iter()
        .map(|bytes| bytes.and_then(|b| im.add_image("a picture from the PDF", b)))
        .collect();
    if late {
        im.warn(
            "PDF_PICTURES_INCOMPLETE",
            "This book has more pictures than could be converted in time; some are missing.",
            "Split the PDF into smaller files.",
        );
    }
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
    let kept =
        |kind: Kind| regions.iter().zip(&assets).filter(|(r, a)| r.kind == kind && a.is_some()).count();
    let pictured: HashSet<u32> =
        regions.iter().zip(&assets).filter(|(_, a)| a.is_some()).map(|(r, _)| r.page).collect();
    let (figures, formulas) = (kept(Kind::Figure) + kept(Kind::WholePage), kept(Kind::Equation));
    let (rebuilt, tables) = (regions.iter().filter(|r| r.grid.is_some()).count(), kept(Kind::Table));
    if figures + formulas + tables + rebuilt > 0 {
        im.report(
            Severity::Info,
            "PDF_PICTURES",
            format!(
                "Kept as printed: {figures} figure(s), {formulas} formula(s) and {tables} table(s). Rebuilt as text: {rebuilt} table(s)."
            ),
            "Figure descriptions were made from captions and labels; improve them in the editor.",
        );
    }
    let missed: Vec<u32> = with_images.iter().copied().filter(|p| !pictured.contains(p)).collect();
    if !missed.is_empty() {
        im.warn(
            "PDF_IMAGES_OMITTED",
            format!("Small or decorative pictures on {} were left out.", page_list(&missed)),
            "Compare these pages with the original.",
        );
    }
    let unshown = |pages: Vec<u32>| pages.into_iter().filter(|p| !pictured.contains(p)).collect::<Vec<_>>();
    let as_pictures: Vec<u32> =
        no_text.iter().chain(&unreadable).copied().filter(|p| pictured.contains(p)).collect();
    if !as_pictures.is_empty() {
        im.warn(
            "PDF_PAGE_AS_PICTURE",
            format!(
                "No readable text on {}; shown as pictures, so they cannot be searched.",
                page_list(&as_pictures)
            ),
            "Text recognition (OCR) is not available yet.",
        );
    }
    let (no_text, unreadable) = (unshown(no_text), unshown(unreadable));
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
    let mut blocks = number_lists(reconstruct(im, &lines, &info, &fallbacks, &fixed, &regions, &assets));
    link_references(&mut blocks);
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
    let mut chapters = split_by_outline(blocks, &outline, &metadata.title)
        .unwrap_or_else(|blocks| split_chapters(blocks, &metadata.title));
    link_contents(&mut chapters);
    Ok((metadata, chapters))
}

/// A bracket alone on a line belongs to the program around it, whatever font it is in.
fn lone_brackets(lines: &mut [Line]) {
    let program: Vec<(u32, f64)> = lines.iter().filter(|l| l.code).map(|l| (l.page, l.y)).collect();
    for line in lines.iter_mut().filter(|l| !l.code) {
        let text = line.text.trim();
        if !text.is_empty() && text.len() <= 3 && text.chars().all(|c| "{}();".contains(c)) {
            let from = program.partition_point(|p| p.0 < line.page);
            line.code = program[from..]
                .iter()
                .take_while(|p| p.0 == line.page)
                .any(|p| (p.1 - line.y).abs() < line.size * 2.6);
        }
    }
}

fn encrypted() -> ParseError {
    ParseError::new(
        "UNSUPPORTED_ENCRYPTED_INPUT",
        "This PDF is encrypted. Metabiblos does not remove protection; use an unprotected copy.",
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
        // The font's own name settles it, when there is one.
        let visible = |g: &&Glyph| !line.text[g.start..].starts_with(' ');
        if line.glyphs.iter().filter(visible).any(|g| g.style.mono) {
            let foreign = |g: &&Glyph| {
                !g.style.mono && line.text[g.start..].starts_with(|c: char| c.is_ascii_alphanumeric())
            };
            let all = line.glyphs.iter().filter(visible).count();
            let other = line.glyphs.iter().filter(foreign).count();
            // Keywords in a statement may be set in another bold font.
            let statement = line.text.trim_end().ends_with([';', '{', '}', ')']);
            return other == 0 || (statement && other * 2 <= all && !line.text.contains(". "));
        }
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
    fn pieces(&self, line: &Line) -> Vec<(Range<usize>, bool)> {
        let mut out: Vec<(Range<usize>, bool)> = vec![];
        let mut push = |range: Range<usize>, code: bool| match out.last_mut() {
            Some((last, kind)) if *kind == code => last.end = range.end,
            _ if range.is_empty() => {}
            _ => out.push((range, code)),
        };
        let end_of = |i: usize| line.glyphs.get(i).map_or(line.text.len(), |g| g.start);
        let char_at = |i: usize| line.text[line.glyphs[i].start..].chars().next().unwrap_or(' ');
        let mut i = 0;
        let mut done = 0;
        while i < line.glyphs.len() {
            let width = line.glyphs[i].width;
            let mut end = i;
            let mono = line.glyphs[i].style.mono;
            if (mono || self.distinct.contains(&width)) && char_at(i) != ' ' {
                while end < line.glyphs.len()
                    && if mono { line.glyphs[end].style.mono } else { line.glyphs[end].width == width }
                {
                    end += 1;
                }
                while end > i && char_at(end - 1) == ' ' {
                    end -= 1;
                }
            }
            let run = || (i..end).map(char_at);
            let boundary = (i == 0 || !line.text[..line.glyphs[i].start].ends_with(char::is_alphanumeric))
                && (end >= line.glyphs.len() || !char_at(end).is_alphanumeric());
            if (mono && end > i || end >= i + 2 && boundary) && run().any(|c| !c.is_ascii_digit()) {
                push(done..line.glyphs[i].start, false);
                // The next glyph's start would include a space added between glyphs.
                let last = line.glyphs[end - 1].start;
                let stop = last + char_at(end - 1).len_utf8().max(1);
                push(line.glyphs[i].start..stop, true);
                done = stop;
                i = end;
            } else {
                i = i.max(end.saturating_sub(1)) + 1;
            }
        }
        push(done..end_of(line.glyphs.len()), false);
        out
    }
}

/// Groups line indexes that share a baseline, top to bottom and left to right.
pub(crate) fn rows(lines: &[Line], mut indexes: Vec<usize>) -> Vec<Vec<usize>> {
    indexes.sort_by(|a, b| lines[*a].y.total_cmp(&lines[*b].y));
    let mut out: Vec<Vec<usize>> = vec![];
    for i in indexes {
        match out.last_mut() {
            Some(row)
                if lines[i].region.is_none()
                    && lines[row[0]].region.is_none()
                    && lines[i].y - lines[row[0]].y <= lines[i].size.min(lines[row[0]].size) * 0.4 =>
            {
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

/// The page numbers of front matter: "xiv" is 14.
fn roman(text: &str) -> Option<i64> {
    let digit = |c: char| "ivxlc".find(c).map(|at| [1, 5, 10, 50, 100][at]);
    let digits: Vec<i64> = text.chars().map(digit).collect::<Option<_>>()?;
    let signed = digits.iter().enumerate().map(|(i, d)| if digits.get(i + 1) > Some(d) { -d } else { *d });
    (1..=8).contains(&digits.len()).then(|| signed.sum())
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
            // "40/721" and "Page 40" both carry the page number. In a sentence such as "lines 3–7
            // compute" numbers mean something else, so only whole words near the edge count.
            let words: Vec<&str> = text.split(|c: char| c.is_whitespace() || "/|".contains(c)).collect();
            let last = words.len().saturating_sub(2);
            let edge = |i: usize| words.len() <= 6 || i < 2 || i >= last;
            let numbers = words.iter().enumerate().filter(|(i, _)| edge(*i));
            let offsets = numbers
                .filter_map(|(_, w)| Some(w.parse().ok().or_else(|| roman(w))? - i64::from(page)))
                .collect();
            let y = (lines[row[0]].y / 4.0).round() as i64;
            // Page numbers in a font without letter names differ from page to page.
            let named = text.trim_end_matches(|c: char| is_unmapped(c) || c.is_whitespace());
            let text = if named.contains(char::is_alphabetic) { named.to_owned() } else { text };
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
pub(crate) fn gutter(lines: &[Line], indexes: &[usize], known: Option<f64>) -> Option<f64> {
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
pub(crate) fn columns(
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
        // Tables of contents are in order already.
        if indexes.iter().any(|i| lines[*i].entry.is_some()) {
            out.extend(indexes.iter().map(|i| lines[*i].clone()));
            continue;
        }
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
                // A bullet from another font does not set the size of its line.
                let bullet = starts_with_bullet(&line.text) && line.text.trim().chars().count() == 1;
                if part.size > line.size || bullet {
                    (line.size, line.y) = (part.size, part.y);
                }
                line.gapped |= gap > line.size * 1.5;
                line.bold &= part.bold;
                line.code &= part.code;
                line.listing &= part.listing;
                line.top = line.top.min(part.top);
                line.bottom = line.bottom.max(part.bottom);
            }
            out.push(line);
        }
        if shared >= 3 && irregular.last() != Some(&page) {
            irregular.push(page);
        }
    }
    (out, irregular)
}

pub(crate) fn starts_with_bullet(text: &str) -> bool {
    text.trim_start().starts_with(BULLETS)
}

pub(crate) fn half(size: f64) -> i64 {
    (size * 2.0).round() as i64
}

/// Sizes and spacing of ordinary text, which everything else is judged against.
pub(crate) struct Metrics {
    /// Half points.
    pub body: i64,
    pub leading: f64,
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

    pub fn level(&self, line: &Line) -> Option<u8> {
        if line.region.is_some() || line.listing || !line.text.chars().any(char::is_alphabetic) {
            return None;
        }
        // Large brackets and sums make a formula look like a heading.
        let words =
            line.text.split_whitespace().filter(|w| w.chars().filter(|c| c.is_alphabetic()).count() > 2);
        let math = line.glyphs.iter().filter(|g| g.style.math || g.style.script != 0).count();
        if math * 5 >= line.glyphs.len() * 2 && words.clone().count() < 3 {
            return None;
        }
        if line.text.contains(['=', '∑', '∏', '∫']) && words.count() < 3 {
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

    /// `right` is how far lines around the previous one reach. `interrupted` says that a figure or
    /// note stands between them.
    fn joins(&self, open: &[&Line], line: &Line, right: f64, interrupted: bool) -> bool {
        let Some(prev) = open.last() else { return false };
        if prev.entry.is_some() || line.entry.is_some() {
            return false;
        }
        if prev.turn != line.turn || prev.region.is_some() || line.region.is_some() || line.note.is_some() {
            return false;
        }
        let gap = line.y - prev.y;
        // The next page, or the top of the next column.
        let jumped = prev.page != line.page || gap <= 0.0 || interrupted;
        if self.is_code(prev) != self.is_code(line) {
            // A wrapped sentence can leave a line holding nothing but a code word.
            let mid = !prev.text.trim_end().ends_with(['.', ':', '!', '?']);
            let left = (line.x0 - open[0].x0).abs() < 1.0;
            return !self.is_code(open[0]) && !jumped && left && mid && gap <= self.leading * 1.15;
        }
        if self.is_code(line) {
            return open.iter().all(|l| self.is_code(l) && l.listing == line.listing)
                && !(line.listing && prev.page == line.page && first_number(line) == Some(1))
                && (prev.page != line.page || (gap > 0.0 && gap <= line.size * 3.2));
        }
        if starts_with_bullet(&line.text) || self.level(prev) != self.level(line) {
            return false;
        }
        // "2. ..." after "1. ...", or "1. ..." after a colon, is the next item of a list.
        if let Some(n) = counted(&line.text)
            && (n > 1 && counted(&open[0].text) == Some(n - 1)
                || n == 1 && prev.text.trim_end().ends_with(':'))
        {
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
        if prev.text.trim_end().ends_with(['-', '\u{2010}', '\u{ad}'])
            && line.text.trim_start().starts_with(char::is_lowercase)
        {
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

/// The step number at the start of a line of an algorithm.
fn first_number(line: &Line) -> Option<u32> {
    line.text.split_whitespace().next()?.parse().ok()
}

/// Turns lines into blocks.
struct Builder<'a> {
    pages: HashMap<u32, &'a Page>,
    metrics: Metrics,
    fixed: &'a FixedWidth,
    /// Block IDs of notes, by page and marker.
    notes: HashMap<(u32, String), String>,
    /// Markers of notes without any text, by block ID.
    lost: HashMap<String, String>,
    /// Words the book spells with a hyphen inside a line, such as "positive-definite".
    compounds: HashSet<String>,
    regions: &'a [Region],
    assets: &'a [Option<String>],
    source: Provenance,
    out: Vec<Block>,
    /// The last block is a table of contents.
    listing_contents: bool,
    /// Depth of the first row of that table.
    entry_base: usize,
}

fn reconstruct(
    im: &Importer,
    lines: &[Line],
    pages: &[Page],
    fallbacks: &HashMap<u32, &str>,
    fixed: &FixedWidth,
    regions: &[Region],
    assets: &[Option<String>],
) -> Vec<Block> {
    let mut b = Builder {
        pages: pages.iter().map(|p| (p.number, p)).collect(),
        metrics: Metrics::measure(lines, pages.len()),
        fixed,
        notes: lines.iter().filter_map(|l| Some(((l.page, l.note.clone()?), new_id()))).collect(),
        regions,
        assets,
        source: im.native(),
        out: vec![],
        listing_contents: false,
        entry_base: 0,
        lost: HashMap::new(),
        compounds: compounds(lines),
    };
    // Captioned figures and notes wait until the paragraph they interrupt is complete.
    let floats = |l: &Line| l.note.is_some() || l.region.is_some_and(|i| !regions[i].caption.is_empty());
    let mut open: Vec<&Line> = vec![];
    let mut waiting: Vec<Vec<&Line>> = vec![];
    let reach = b.metrics.reach(lines);
    let mut right = 0.0;
    let mut remaining = lines.iter().zip(&reach).peekable();
    for page in pages {
        while let Some((line, reach)) = remaining.next_if(|l| l.0.page == page.number) {
            if floats(line) {
                waiting.push(vec![line]);
                continue;
            }
            // A number set apart from its note.
            if let Some(note) = waiting.last_mut()
                && let [number] = note[..]
                && number.note.as_deref() == Some(number.text.trim())
                && number.page == line.page
                && (number.y - line.y).abs() < line.size * 0.6
                && line.x0 > number.x0
            {
                note.push(line);
                continue;
            }
            // Further lines of a note.
            if let Some(note) = waiting.last_mut()
                && note[0].note.is_some()
                && note[0].page == line.page
                && (half(line.size) - half(note[0].size)).abs() <= 1
                && b.metrics.joins(note, line, 0.0, false)
            {
                note.push(line);
                continue;
            }
            if !b.metrics.joins(&open, line, right, !waiting.is_empty()) {
                b.close(&mut open, &mut waiting);
            }
            open.push(line);
            right = *reach;
        }
        if let Some(reason) = fallbacks.get(&page.number) {
            b.close(&mut open, &mut waiting);
            let provenance = Provenance { page: Some(page.number), ..b.source.clone() };
            b.out.push(Block::new(
                BlockKind::PageFallback { page: page.number, reason: (*reason).into() },
                vec![provenance],
            ));
        }
    }
    b.close(&mut open, &mut waiting);
    if !b.lost.is_empty() {
        let lost = std::mem::take(&mut b.lost);
        walk_blocks_mut(&mut b.out, &mut |block| {
            block.inline_groups_mut().into_iter().for_each(|group| unlink_notes(group, &lost));
        });
    }
    b.out
}

/// The first or last piece of text in a run, inside any styling.
fn edge_text(run: &mut [Inline], last: bool) -> Option<&mut String> {
    let edge = if last { run.last_mut() } else { run.first_mut() }?;
    match edge {
        Inline::Text { value } => Some(value),
        other => edge_text(other.children_mut()?, last),
    }
}

fn styled(text: &str, style: Style) -> Inline {
    // Some fonts strike the sign through with a separate slash.
    let mut out = Inline::text(text.replace("/≡", "≢"));
    if style.script == 1 {
        out = Inline::Superscript { children: vec![out] };
    } else if style.script == -1 {
        out = Inline::Subscript { children: vec![out] };
    }
    if style.italic {
        out = Inline::Emphasis { children: vec![out] };
    }
    if style.bold {
        out = Inline::Strong { children: vec![out] };
    }
    out
}

/// Joins styled runs that a line break or space cut in two.
fn join_runs(run: Vec<Inline>) -> Vec<Inline> {
    let mut out: Vec<Inline> = vec![];
    for inline in run {
        let gap = matches!(out.last(), Some(Inline::Text { value }) if value.trim().is_empty());
        let at = out.len().checked_sub(1 + usize::from(gap));
        match (at.map(|i| &mut out[i]), inline) {
            (Some(Inline::Emphasis { children }), Inline::Emphasis { children: more })
            | (Some(Inline::Strong { children }), Inline::Strong { children: more }) => {
                if gap {
                    children.push(Inline::text(" "));
                }
                children.extend(more);
                let joined = join_runs(std::mem::take(children));
                *children = joined;
                if gap {
                    out.pop();
                }
            }
            (Some(Inline::Superscript { children }), Inline::Superscript { children: more })
            | (Some(Inline::Subscript { children }), Inline::Subscript { children: more })
                if !gap =>
            {
                children.extend(more)
            }
            (_, inline) => out.push(inline),
        }
    }
    out
}

impl Builder<'_> {
    fn close(&mut self, open: &mut Vec<&Line>, waiting: &mut Vec<Vec<&Line>>) {
        for lines in std::iter::once(std::mem::take(open)).chain(waiting.drain(..)) {
            let Some(first) = lines.first() else { continue };
            match first.region {
                Some(i) => self.push_region(i),
                None if first.note.is_some() => self.push_note(&lines),
                None => self.push_text(&lines),
            }
        }
    }

    /// Text with its styling. Headings keep only raised and lowered parts, since they have a style
    /// of their own.
    fn inlines(&self, lines: &[&Line], heading: bool) -> Vec<Inline> {
        let mut run: Vec<Inline> = vec![];
        let mut tail = String::new();
        for line in lines {
            // "recon-" + "struct" was split by the typesetter; "well-" + "Known" was not.
            let trimmed = line.text.trim_start();
            let hyphenated = tail.ends_with(['-', '\u{ad}', '\u{2010}'])
                && tail.chars().rev().nth(1).is_some_and(char::is_alphabetic)
                && trimmed.starts_with(char::is_lowercase);
            if hyphenated && let Some(value) = edge_text(&mut run, true) {
                value.truncate(value.trim_end().len());
                if !self.compounds.contains(&compound(&tail, trimmed)) {
                    value.pop();
                }
            } else if !run.is_empty() {
                run.push(Inline::text(" "));
            }
            let references = pdf_regions::references(line);
            for (range, code) in self.fixed.pieces(line) {
                if code {
                    run.push(Inline::Code { value: line.text[range].to_owned() });
                } else {
                    self.style(line, range, &references, heading, &mut run);
                }
            }
            tail = line.text.trim_end().to_owned();
        }
        tidy(join_runs(run))
    }

    fn style(
        &self,
        line: &Line,
        range: Range<usize>,
        references: &[(usize, usize, String)],
        heading: bool,
        run: &mut Vec<Inline>,
    ) {
        let from = line.glyphs.partition_point(|g| g.start < range.start);
        let to = line.glyphs.partition_point(|g| g.start < range.end);
        let end_of = |i: usize| if i < to { line.glyphs[i].start } else { range.end };
        let style_of = |i: usize| {
            let s = line.glyphs[i].style;
            Style {
                bold: s.bold && !heading,
                italic: s.italic && !heading,
                math: false,
                mono: false,
                script: s.script,
            }
        };
        // Text before the first glyph, such as an added space.
        let start = if from < to { line.glyphs[from].start } else { range.end };
        if range.start < start {
            run.push(Inline::text(&line.text[range.start..start]));
        }
        let mut i = from;
        while i < to {
            if let Some((_, end, marker)) = references.iter().find(|r| r.0 == i)
                && let Some(id) = self.notes.get(&(line.page, marker.clone()))
            {
                run.push(Inline::FootnoteRef { target: id.clone() });
                if line.text[..end_of(*end)].ends_with(' ') {
                    run.push(Inline::text(" "));
                }
                i = (*end).max(i + 1);
                continue;
            }
            let style = style_of(i);
            let mut end = i + 1;
            while end < to && !references.iter().any(|r| r.0 == end) {
                // Spaces take the style around them.
                let blank = line.text[line.glyphs[end].start..end_of(end + 1)].trim().is_empty();
                if style_of(end) != style && !(blank && style.script == 0) {
                    break;
                }
                end += 1;
            }
            let text = &line.text[line.glyphs[i].start..end_of(end)];
            let solid = text.trim_end();
            if !solid.is_empty() {
                run.push(styled(solid, style));
            }
            if solid.len() < text.len() {
                run.push(Inline::text(" "));
            }
            i = end;
        }
    }

    fn push_note(&mut self, lines: &[&Line]) {
        let marker = lines[0].note.clone().unwrap_or_default();
        let provenance = provenance(&self.source, lines, &self.pages);
        let mut inlines = self.inlines(lines, false);
        if let Some(text) = edge_text(&mut inlines, false)
            && let Some(rest) = text.trim_start().strip_prefix(marker.as_str())
        {
            *text = rest.trim_start_matches(['.', ')']).to_owned();
        }
        let inlines = tidy(inlines);
        if inlines.is_empty() {
            // The mark in the text has nothing to lead to.
            if let Some(id) = self.notes.get(&(lines[0].page, marker.clone())) {
                self.lost.insert(id.clone(), marker);
            }
            return;
        }
        let text = Block::new(BlockKind::Paragraph { inlines }, provenance.clone());
        let mut note =
            Block::new(BlockKind::Footnote { label: marker.clone(), blocks: vec![text] }, provenance);
        // A marker used twice on a page names the first note.
        if let Some(id) = self.notes.get(&(lines[0].page, marker))
            && !self.out.iter().rev().take(200).any(|b| b.id == *id)
        {
            note.id.clone_from(id);
        }
        self.out.push(note);
    }

    fn push_region(&mut self, index: usize) {
        let region = &self.regions[index];
        let asset = self.assets[index].clone();
        let page = self.pages.get(&region.page);
        let unit = |v: f64, of: f64| ((v / of).clamp(0.0, 1.0) * 10_000.0).round() / 10_000.0;
        let [x0, y0, x1, y1] = region.area;
        let method = if region.grid.is_some() { "layout" } else { "crop" };
        let provenance = vec![Provenance {
            page: Some(region.page),
            bbox: page
                .map(|p| [unit(x0, p.width), unit(y0, p.height), unit(x1, p.width), unit(y1, p.height)]),
            method: method.into(),
            ..self.source.clone()
        }];
        let caption: Vec<&Line> = region.caption.iter().collect();
        let caption = self.inlines(&caption, false);
        let text = region.text.split_whitespace().collect::<Vec<_>>().join(" ");
        let kind = if let Some(grid) = &region.grid {
            let rows = grid
                .rows
                .iter()
                .enumerate()
                .map(|(r, row)| {
                    row.iter()
                        .map(|cell| Cell {
                            header: r < grid.headers,
                            col_span: 1,
                            row_span: 1,
                            inlines: self.inlines(&cell.iter().collect::<Vec<_>>(), r < grid.headers),
                        })
                        .collect()
                })
                .collect();
            BlockKind::Table { caption, rows }
        } else {
            match (region.kind, asset) {
                (Kind::Equation, Some(id)) => BlockKind::Equation {
                    latex: String::new(),
                    display: true,
                    asset_id: Some(id),
                    alt: Some(if text.is_empty() { "Formula without a text version".into() } else { text }),
                },
                (_, Some(asset_id)) => {
                    let what = match region.kind {
                        Kind::WholePage => {
                            format!("Page {} of the original, shown as a picture.", region.page)
                        }
                        Kind::Table => format!("Table from page {} of the original.", region.page),
                        _ => format!("Picture from page {} of the original.", region.page),
                    };
                    let words: String = text.chars().take(2000).collect();
                    let alt = if words.is_empty() { what } else { format!("{what} Text in it: {words}") };
                    BlockKind::Figure { asset_id, alt, decorative: false, caption }
                }
                // Nothing could be drawn, so at least keep the words.
                (_, None) => {
                    for inlines in [tidy(vec![Inline::text(text)]), caption] {
                        if !inlines.is_empty() {
                            self.out.push(Block::new(BlockKind::Paragraph { inlines }, provenance.clone()));
                        }
                    }
                    return;
                }
            }
        };
        self.out.push(Block::new(kind, provenance));
    }

    /// Adds a row to the table of contents, below the last row that ranks higher.
    fn push_entry(&mut self, text: &str, depth: usize, provenance: Vec<Provenance>) {
        let list = || BlockKind::List { ordered: false, start: 1, items: vec![] };
        if !std::mem::replace(&mut self.listing_contents, true) {
            self.out.push(Block::new(list(), vec![]));
            self.entry_base = 0;
        }
        let Some(mut at) = self.out.last_mut() else { return };
        for p in &provenance {
            if !at.provenance.iter().any(|q| q.page == p.page) {
                at.provenance.push(Provenance { bbox: None, ..p.clone() });
            }
        }
        // A list that begins below its top level is not indented.
        if depth == 0 {
            self.entry_base = 0;
        }
        for step in 0..depth.saturating_sub(self.entry_base).min(4) {
            if matches!(&at.kind, BlockKind::List { items, .. } if items.is_empty()) {
                self.entry_base = depth - step;
                break;
            }
            let BlockKind::List { items, .. } = &mut at.kind else { return };
            let last = items.len() - 1;
            let blocks = &mut items[last].blocks;
            if !matches!(blocks.last(), Some(Block { kind: BlockKind::List { .. }, .. })) {
                blocks.push(Block::new(list(), provenance.clone()));
            }
            let last = blocks.len() - 1;
            at = &mut blocks[last];
        }
        if let BlockKind::List { items, .. } = &mut at.kind {
            let inlines = vec![Inline::Text { value: text.to_owned() }];
            items.push(ListItem { blocks: vec![Block::new(BlockKind::Paragraph { inlines }, provenance)] });
        }
    }

    fn push_text(&mut self, lines: &[&Line]) {
        let provenance = provenance(&self.source, lines, &self.pages);
        if let Some(depth) = lines[0].entry {
            return self.push_entry(&lines[0].text, depth, provenance);
        }
        self.listing_contents = false;
        if self.metrics.is_code(lines[0]) {
            let text = if lines[0].listing { listing_text(lines) } else { code_text(lines) };
            self.out.push(Block::new(BlockKind::Code { language: String::new(), text }, provenance));
            return;
        }
        let level = self.metrics.level(lines[0]);
        let mut inlines = self.inlines(lines, level.is_some());
        if starts_with_bullet(&lines[0].text)
            && let Some(value) = edge_text(&mut inlines, false)
        {
            *value = value.trim_start().trim_start_matches(BULLETS).to_owned();
            let inlines = tidy(inlines);
            if inlines.is_empty() {
                return;
            }
            let item =
                ListItem { blocks: vec![Block::new(BlockKind::Paragraph { inlines }, provenance.clone())] };
            if let Some(Block { kind: BlockKind::List { items, .. }, provenance: whole, .. }) =
                self.out.last_mut()
            {
                items.push(item);
                whole.extend(provenance);
            } else {
                let kind = BlockKind::List { ordered: false, start: 1, items: vec![item] };
                self.out.push(Block::new(kind, provenance));
            }
            return;
        }
        if inlines.is_empty() {
            return;
        }
        let kind = match level.filter(|_| inline_text(&inlines).chars().count() <= 200) {
            Some(level) => BlockKind::Heading { level, inlines },
            None => BlockKind::Paragraph { inlines },
        };
        self.out.push(Block::new(kind, provenance));
    }
}

/// Lays out the steps of an algorithm, with the numbers in a column of their own.
fn listing_text(lines: &[&Line]) -> String {
    // Where the step itself begins, after its number.
    let steps: Vec<(Option<u32>, usize, f64)> = lines
        .iter()
        .map(|line| {
            let number = first_number(line);
            let skip = if number.is_some() {
                line.text.find(|c: char| !c.is_ascii_digit() && c != ' ').unwrap_or(line.text.len())
            } else {
                0
            };
            let x = line.glyphs.iter().find(|g| g.start >= skip).map_or(line.x0, |g| g.x);
            (number, skip, x)
        })
        .collect();
    let left = steps.iter().map(|s| s.2).fold(f64::INFINITY, f64::min);
    let digits = steps.iter().filter_map(|s| s.0).max().map_or(1, |n| n.to_string().len());
    let mut out = String::new();
    for (line, (number, skip, x)) in lines.iter().zip(steps) {
        if !out.is_empty() {
            out.push('\n');
        }
        let indent = ((x - left) / (line.size * 0.5)).round().clamp(0.0, 80.0) as usize;
        let number = number.map(|n| n.to_string()).unwrap_or_default();
        out.push_str(&format!("{number:>digits$}  {}{}", " ".repeat(indent), line.text[skip..].trim_end()));
    }
    out
}

const LETTERS_ONLY: fn(char) -> bool = |c| !c.is_alphabetic();

/// The word made by the end of one line and the start of the next, with its hyphen.
fn compound(tail: &str, next: &str) -> String {
    let tail = tail.trim_end_matches(['-', '\u{ad}', '\u{2010}']);
    let left = tail.rsplit(LETTERS_ONLY).next().unwrap_or_default();
    let right = next.split(LETTERS_ONLY).next().unwrap_or_default();
    format!("{left}-{right}").to_lowercase()
}

/// Hyphenated words found inside lines, unless the book mostly writes them as one word.
fn compounds(lines: &[Line]) -> HashSet<String> {
    let mut hyphenated: HashMap<String, usize> = HashMap::new();
    let mut plain: HashMap<String, usize> = HashMap::new();
    for line in lines.iter().filter(|l| !l.code && l.region.is_none()) {
        for word in line.text.split(|c: char| !c.is_alphabetic() && !matches!(c, '-' | '\u{2010}')) {
            let word = word.to_lowercase().replace('\u{2010}', "-");
            let parts: Vec<&str> = word.split('-').collect();
            // "end-of-file" may break at either hyphen.
            for pair in parts.windows(2).filter(|p| p.iter().all(|w| !w.is_empty())) {
                *hyphenated.entry(pair.join("-")).or_default() += 1;
            }
            if let [one] = parts[..]
                && one.len() > 3
            {
                *plain.entry(one.to_owned()).or_default() += 1;
            }
        }
    }
    hyphenated.retain(|word, times| plain.get(&word.replace('-', "")).is_none_or(|p| p < times));
    hyphenated.into_keys().collect()
}

/// Reads 3 from a line that starts with "3. ".
fn counted(text: &str) -> Option<u32> {
    let (number, rest) = text.trim_start().split_once('.')?;
    (number.len() <= 3 && rest.starts_with(' ')).then(|| number.parse().ok())?
}

/// The number at the start of "3. Text", when text follows.
fn item_number(block: &Block) -> Option<u32> {
    let BlockKind::Paragraph { inlines } = &block.kind else { return None };
    let text = inline_text(inlines);
    let (number, rest) = text.split_once('.')?;
    let ready = number.len() <= 3 && rest.starts_with(' ') && rest.trim().len() > 1;
    // The number and its dot must share one piece of text to be taken off.
    let first = inline_text(inlines.get(..1)?);
    if ready && first.len() > number.len() { number.parse().ok() } else { None }
}

/// Turns paragraphs that count up, "1. ...", "2. ...", into a numbered list.
fn number_lists(blocks: Vec<Block>) -> Vec<Block> {
    let numbers: Vec<Option<u32>> = blocks.iter().map(item_number).collect();
    let counts_up = |a: Option<&Option<u32>>, b: Option<&Option<u32>>| match (a, b) {
        (Some(Some(a)), Some(Some(b))) => a + 1 == *b,
        _ => false,
    };
    let mut out: Vec<Block> = Vec::with_capacity(blocks.len());
    for (i, mut block) in blocks.into_iter().enumerate() {
        let continues = i > 0 && counts_up(numbers.get(i - 1), numbers.get(i));
        let begins = !continues && counts_up(numbers.get(i), numbers.get(i + 1));
        if !continues && !begins {
            out.push(block);
            continue;
        }
        if let BlockKind::Paragraph { inlines } = &mut block.kind {
            if let Some(text) = edge_text(inlines, false)
                && let Some((_, rest)) = text.split_once('.')
            {
                *text = rest.trim_start().to_owned();
            }
            *inlines = tidy(std::mem::take(inlines));
        }
        let provenance = block.provenance.clone();
        let item = ListItem { blocks: vec![block] };
        if continues
            && let Some(Block { kind: BlockKind::List { items, .. }, provenance: whole, .. }) = out.last_mut()
        {
            items.push(item);
            whole.extend(provenance);
        } else {
            let start = numbers[i].unwrap_or(1).into();
            out.push(Block::new(BlockKind::List { ordered: true, start, items: vec![item] }, provenance));
        }
    }
    out
}

/// Keeps the number of a note that could not be read as plain raised text.
fn unlink_notes(run: &mut [Inline], lost: &HashMap<String, String>) {
    for inline in run {
        if let Inline::FootnoteRef { target } = inline
            && let Some(marker) = lost.get(target)
        {
            *inline = styled(marker, Style { script: 1, ..Style::default() });
        } else if let Some(children) = inline.children_mut() {
            unlink_notes(children, lost);
        }
    }
}

/// Turns "see Figure 3.1" into a link when that figure is in the book.
fn link_references(blocks: &mut [Block]) {
    let mut targets: HashMap<(&'static str, String), String> = HashMap::new();
    walk_blocks(blocks, &mut |b| {
        let (text, only) = match &b.kind {
            BlockKind::Figure { caption, .. } | BlockKind::Table { caption, .. } => {
                (inline_text(caption), None)
            }
            // The title of a formula stands above it as a line of its own.
            // So may that of a program listing, where it is set apart by its style.
            BlockKind::Paragraph { inlines } => {
                let styled = matches!(inlines.first(), Some(Inline::Strong { .. } | Inline::Emphasis { .. }));
                (inline_text(inlines), (!styled).then_some("equation"))
            }
            BlockKind::Equation { alt: Some(alt), .. } => {
                // A number in brackets at the end names the formula.
                let number = alt.trim_end().strip_suffix(')').and_then(|t| t.rsplit_once('('));
                if let Some((_, n)) = number.filter(|(_, n)| {
                    n.contains('.')
                        && n.len() <= 8
                        && n.chars().all(|c| c.is_ascii_alphanumeric() || c == '.')
                }) {
                    targets.entry(("equation", n.into())).or_insert_with(|| b.id.clone());
                }
                return;
            }
            _ => return,
        };
        if let Some((kind, number, _)) = pdf_regions::label(&text)
            && only.is_none_or(|k| k == kind)
        {
            targets.entry((kind, number)).or_insert_with(|| b.id.clone());
        }
    });
    if targets.is_empty() {
        return;
    }
    walk_blocks_mut(blocks, &mut |b| {
        let own = b.id.clone();
        for group in b.inline_groups_mut() {
            link_run(group, &targets, &own);
        }
    });
}

/// Turns the rows of a table of contents into links to the chapters and sections they name.
fn link_contents(chapters: &mut [Chapter]) {
    let fold =
        |s: &str| s.chars().filter(|c| c.is_alphanumeric()).flat_map(char::to_lowercase).collect::<String>();
    let mut targets: HashMap<String, Option<String>> = HashMap::new();
    // "Chapter 3. Classification", "3. Classification" and "Classification" mean the same chapter.
    let bare = |t: &str| -> String {
        let t = t.strip_prefix("Chapter ").unwrap_or(t);
        t.trim_start_matches(|c: char| c.is_ascii_digit() || matches!(c, '.' | ':') || c.is_whitespace())
            .into()
    };
    let mut add = |title: &str, id: &str| {
        let (whole, bare) = (fold(title), fold(&bare(title)));
        for name in [&whole, &bare].into_iter().take(if whole == bare { 1 } else { 2 }) {
            // A title used twice, such as "Exercises", does not say which one is meant.
            targets.entry(name.clone()).and_modify(|t| *t = None).or_insert_with(|| Some(id.to_owned()));
        }
    };
    for chapter in chapters.iter() {
        add(&chapter.title, &chapter.id);
        walk_blocks(&chapter.blocks, &mut |b| {
            if let BlockKind::Heading { inlines, .. } = &b.kind {
                add(&inline_text(inlines), &b.id);
            }
        });
    }
    for block in chapters.iter_mut().flat_map(|c| &mut c.blocks) {
        let BlockKind::List { .. } = block.kind else { continue };
        let mut rows = 0;
        walk_blocks(std::slice::from_ref(block), &mut |b| {
            rows += usize::from(pdf_regions::page_number(&own_text(b)).is_some());
        });
        if rows < 5 {
            continue;
        }
        walk_blocks_mut(std::slice::from_mut(block), &mut |b| {
            let BlockKind::Paragraph { inlines } = &mut b.kind else { return };
            let [Inline::Text { value }] = &inlines[..] else { return };
            let title = pdf_regions::page_number(value).map_or(value.as_str(), |(title, _)| title);
            let id = [title.to_owned(), bare(title)].iter().find_map(|t| targets.get(&fold(t))?.clone());
            if let Some(id) = id {
                let href = format!("#{id}");
                *inlines = vec![Inline::Link { href, children: std::mem::take(inlines) }];
            }
        });
    }
}

fn link_run(run: &mut Vec<Inline>, targets: &HashMap<(&'static str, String), String>, own: &str) {
    let mut out = Vec::with_capacity(run.len());
    for mut inline in run.drain(..) {
        if matches!(inline, Inline::Link { .. }) {
            out.push(inline);
            continue;
        }
        if let Some(children) = inline.children_mut() {
            link_run(children, targets, own);
        }
        let Inline::Text { value } = inline else {
            out.push(inline);
            continue;
        };
        let mut done = 0;
        let mut at = 0;
        while let Some(next) = value[at..].find(['F', 'T', 'E', 'e']) {
            let start = at + next;
            at = start + 1;
            if value[..start].ends_with(char::is_alphanumeric) {
                continue;
            }
            let rest = &value[start..];
            let numbered =
                ["equation (", "Equation ("].iter().find_map(|w| rest.strip_prefix(w)).and_then(|r| {
                    let number = &r[..r.find(')')?];
                    Some(("equation", number.to_owned(), "equation (".len() + number.len() + 1))
                });
            let Some((kind, number, length)) = numbered.or_else(|| pdf_regions::label(rest)) else {
                continue;
            };
            // "Figure 2.2a" may mean part a of figure 2.2.
            let short = number.trim_end_matches(|c: char| c.is_ascii_lowercase()).to_owned();
            let Some(target) = targets.get(&(kind, number)).or_else(|| targets.get(&(kind, short))) else {
                continue;
            };
            if target == own {
                continue;
            }
            if done < start {
                out.push(Inline::text(&value[done..start]));
            }
            let children = vec![Inline::text(&value[start..start + length])];
            out.push(Inline::Link { href: format!("#{target}"), children });
            done = start + length;
            at = done;
        }
        if done < value.len() {
            out.push(Inline::text(&value[done..]));
        }
    }
    *run = out;
}

fn provenance(source: &Provenance, lines: &[&Line], pages: &HashMap<u32, &Page>) -> Vec<Provenance> {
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
        out.push(Provenance { page: Some(number), bbox, method: "layout".into(), ..source.clone() });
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

/// Uses the author's own bookmarks as parts, chapters and section headings. Hands the blocks back if
/// there are too few.
fn split_by_outline(
    mut blocks: Vec<Block>,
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
    struct Entry<'a> {
        depth: usize,
        name: &'a str,
        page: u32,
        /// Holds deeper entries.
        parent: bool,
    }
    let mut entries: Vec<Entry<'_>> = outline
        .iter()
        .enumerate()
        .map(|(i, (depth, name, page))| {
            let parent = outline.get(i + 1).is_some_and(|n| n.0 > *depth);
            Entry { depth: *depth, name, page: *page, parent }
        })
        .collect();
    entries.sort_by_key(|e| e.page);
    let fold =
        |s: &str| s.chars().filter(|c| c.is_alphanumeric()).flat_map(char::to_lowercase).collect::<String>();
    let page_of = |b: &Block| b.provenance.first().and_then(|p| p.page).unwrap_or(0);
    // Block index, name, whether that block is the title itself, whether it begins a part.
    let mut starts: Vec<(usize, &str, bool, bool)> = vec![];
    let mut next = 0;
    let mut sections: HashSet<usize> = HashSet::new();
    for entry in &entries {
        let from = next.max(blocks.partition_point(|b| page_of(b) < entry.page));
        let wanted = fold(entry.name);
        let on_page = blocks[from.min(blocks.len())..].iter().take_while(|b| page_of(b) == entry.page);
        let hit = on_page.clone().position(|b| {
            let text = fold(&own_text(b));
            let number = text.len().saturating_sub(wanted.len());
            !text.is_empty()
                && matches!(b.kind, BlockKind::Heading { .. } | BlockKind::Paragraph { .. })
                && (text == wanted
                    || (text.chars().count() >= 4 && wanted.ends_with(&text))
                    || (wanted.len() >= 6 && number <= 8 && text.ends_with(&wanted)))
        });
        if entry.depth > level {
            // Bookmarks below chapters confirm which lines are section headings.
            if let Some(at) = hit
                && let BlockKind::Heading { inlines, .. } | BlockKind::Paragraph { inlines } =
                    &mut blocks[from + at].kind
            {
                let inlines = std::mem::take(inlines);
                blocks[from + at].kind =
                    BlockKind::Heading { level: (entry.depth - level).min(5) as u8, inlines };
                sections.insert(from + at);
                next = from + at + 1;
            }
            continue;
        }
        let part = entry.depth < level && entry.parent;
        match hit {
            Some(at) => starts.push((from + at, entry.name, true, part)),
            None if from < blocks.len() => starts.push((from, entry.name, false, part)),
            None => continue,
        }
        next = starts.last().map_or(0, |s| s.0 + usize::from(s.2));
    }
    // Headings the bookmarks do not mention rank below those they do.
    let deepest = sections
        .iter()
        .filter_map(
            |i| if let BlockKind::Heading { level, .. } = blocks[*i].kind { Some(level) } else { None },
        )
        .max();
    let mut chapters: Vec<Chapter> = vec![];
    let mut starts = starts.into_iter().peekable();
    for (i, mut block) in blocks.into_iter().enumerate() {
        if let (Some(deepest), BlockKind::Heading { level, .. }) = (deepest, &mut block.kind)
            && !sections.contains(&i)
        {
            *level = (deepest + 1).min(6);
        }
        let mut is_title = false;
        while let Some((_, name, titled, part)) = starts.next_if(|s| s.0 == i) {
            is_title = titled;
            let id = if titled { block.id.clone() } else { new_id() };
            let mut chapter = Chapter::new(id, name, block.provenance.clone());
            chapter.part = part.then(|| name.to_owned());
            chapters.push(chapter);
            if titled {
                break;
            }
        }
        if is_title {
            continue;
        }
        if chapters.is_empty() {
            chapters.push(Chapter::new(new_id(), title, vec![]));
        }
        if let Some(chapter) = chapters.last_mut() {
            chapter.blocks.push(block);
        }
    }
    // A part without text of its own is only a heading over its chapters.
    let mut out: Vec<Chapter> = vec![];
    let mut part: Option<String> = None;
    let total = chapters.len();
    for (i, mut chapter) in chapters.into_iter().enumerate() {
        if chapter.part.is_none() {
            chapter.part = part.take();
        } else {
            part = None;
        }
        let bare = chapter.blocks.iter().all(|b| {
            own_text(b).trim().chars().count() < 12
                && b.child_groups().is_empty()
                && !matches!(
                    b.kind,
                    BlockKind::Figure { .. } | BlockKind::Table { .. } | BlockKind::Equation { .. }
                )
        });
        if chapter.part.as_deref() == Some(chapter.title.as_str()) && bare && i + 1 < total {
            part = chapter.part;
            continue;
        }
        out.push(chapter);
    }
    Ok(out)
}

/// Also says whether the file names its own title.
fn metadata(pdf: &Pdf, filename: &str) -> (Metadata, bool) {
    let info = pdf.metadata();
    let read = |value: &Option<Box<[u8]>>| value.as_deref().and_then(text);
    let title = read(&info.title);
    // Publishers put the ISBN in front: "[9780262270830] Introduction to Algorithms".
    let title = title.map(|t| match t.strip_prefix('[').and_then(|r| r.split_once(']')) {
        Some((isbn, rest))
            if !rest.trim().is_empty()
                && isbn.chars().all(|c| c.is_ascii_digit() || c == '-' || c == 'X') =>
        {
            rest.trim().to_owned()
        }
        _ => t,
    });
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
            let title = own_text(&block);
            chapters.push(Chapter::new(block.id, title, block.provenance));
            continue;
        }
        if chapters.is_empty() {
            chapters.push(Chapter::new(new_id(), title, vec![]));
        }
        if let Some(chapter) = chapters.last_mut() {
            chapter.blocks.push(block);
        }
    }
    chapters
}
