use metabiblos_model::*;

use crate::{ParseError, context::*, title_from};

/// Blank lines separate paragraphs. A lone "Chapter 3" or "PART ONE" line starts a chapter.
pub(crate) fn parse(im: &mut Importer, bytes: &[u8]) -> Result<(Metadata, Vec<Chapter>), ParseError> {
    let text = utf8(bytes)?;
    im.progress("parse", 0.1);
    let title = title_from(im.filename);
    let mut chapters: Vec<Chapter> = vec![];
    let mut start = 0;
    let mut offset = 0;
    let mut spans = vec![];
    for line in text.split_inclusive('\n') {
        if line.trim_matches(|c: char| c.is_whitespace() || c == '\u{feff}').is_empty() {
            spans.push(start..offset);
            start = offset + line.len();
        }
        offset += line.len();
    }
    spans.push(start..offset);
    for span in spans {
        let raw = text[span.clone()].trim_start_matches('\u{feff}');
        let value = raw.split_whitespace().collect::<Vec<_>>().join(" ");
        if value.is_empty() {
            continue;
        }
        let provenance =
            vec![Provenance { byte_range: Some([span.start as u64, span.end as u64]), ..im.native() }];
        if is_chapter_line(&value) {
            chapters.push(Chapter { id: new_id(), title: value, blocks: vec![], provenance });
            continue;
        }
        if chapters.is_empty() {
            chapters.push(Chapter { id: new_id(), title: title.clone(), blocks: vec![], provenance: vec![] });
        }
        if let Some(chapter) = chapters.last_mut() {
            let inlines = vec![Inline::text(value)];
            chapter.blocks.push(Block::new(BlockKind::Paragraph { inlines }, provenance));
        }
    }
    im.report(
        Severity::Info,
        "PLAIN_TEXT_STRUCTURE",
        "Plain text has no markup, so line breaks inside paragraphs were joined and only \"Chapter N\" style lines became chapters.",
        "Use Markdown to keep headings, verse or lists.",
    );
    Ok((Metadata { title, ..Default::default() }, chapters))
}

fn is_chapter_line(line: &str) -> bool {
    let mut words = line.split_whitespace();
    let first = words.next().unwrap_or_default().to_ascii_lowercase();
    let number = words.next().unwrap_or_default().trim_end_matches(['.', ':', '-', '—']).to_ascii_lowercase();
    const NAMES: [&str; 20] = [
        "one",
        "two",
        "three",
        "four",
        "five",
        "six",
        "seven",
        "eight",
        "nine",
        "ten",
        "eleven",
        "twelve",
        "thirteen",
        "fourteen",
        "fifteen",
        "sixteen",
        "seventeen",
        "eighteen",
        "nineteen",
        "twenty",
    ];
    matches!(first.as_str(), "chapter" | "part" | "book")
        && line.chars().count() <= 80
        && !line.ends_with(['.', ',', ';'])
        && !number.is_empty()
        && (number.bytes().all(|b| b.is_ascii_digit())
            || number.bytes().all(|b| b"ivxlcdm".contains(&b))
            || NAMES.contains(&number.as_str()))
}
