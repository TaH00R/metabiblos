use crate::{Block, BlockKind, Book, Inline};

/// Plain text of an inline run. Footnote references contribute nothing.
pub fn inline_text(inlines: &[Inline]) -> String {
    let mut out = String::new();
    push_inlines(inlines, &mut out);
    out
}

fn push_inlines(inlines: &[Inline], out: &mut String) {
    for inline in inlines {
        match inline {
            Inline::Text { value } | Inline::Code { value } => out.push_str(value),
            Inline::Math { latex } => out.push_str(latex),
            Inline::LineBreak => out.push(' '),
            Inline::FootnoteRef { .. } => {}
            other => {
                if let Some(children) = other.children() {
                    push_inlines(children, out);
                }
            }
        }
    }
}

/// Text owned directly by a block, excluding nested blocks.
pub fn own_text(block: &Block) -> String {
    match &block.kind {
        BlockKind::Code { text, .. } => text.clone(),
        BlockKind::Equation { latex, alt, .. } => alt.as_ref().unwrap_or(latex).clone(),
        BlockKind::Section { title, .. } => title.clone(),
        BlockKind::Figure { alt, caption, .. } => format!("{alt} {}", inline_text(caption)).trim().to_owned(),
        _ => {
            let parts: Vec<String> =
                block.inline_groups().into_iter().map(|g| inline_text(g)).filter(|t| !t.is_empty()).collect();
            parts.join(" ")
        }
    }
}

/// Visits blocks depth first in reading order.
pub fn walk_blocks<'a>(blocks: &'a [Block], visit: &mut dyn FnMut(&'a Block)) {
    for block in blocks {
        visit(block);
        for group in block.child_groups() {
            walk_blocks(group, visit);
        }
    }
}

pub fn walk_blocks_mut(blocks: &mut [Block], visit: &mut dyn FnMut(&mut Block)) {
    for block in blocks {
        visit(block);
        for group in block.child_groups_mut() {
            walk_blocks_mut(group, visit);
        }
    }
}

/// Copy of the book with volatile IDs replaced by positional ones, for comparing two conversions
/// of the same input.
pub fn normalize_ids(book: &Book) -> Book {
    let mut ids: Vec<String> = vec![book.id.clone()];
    ids.extend(book.sources.iter().map(|s| s.id.clone()));
    ids.extend(book.assets.iter().map(|a| a.id.clone()));
    for chapter in &book.chapters {
        ids.push(chapter.id.clone());
        walk_blocks(&chapter.blocks, &mut |b| ids.push(b.id.clone()));
    }
    let map: std::collections::HashMap<String, String> =
        ids.into_iter().enumerate().map(|(i, id)| (id, format!("id-{i}"))).collect();
    let mut value = serde_json::to_value(book).unwrap_or_default();
    remap(&mut value, &map);
    serde_json::from_value(value).unwrap_or_else(|_| book.clone())
}

fn remap(value: &mut serde_json::Value, map: &std::collections::HashMap<String, String>) {
    match value {
        serde_json::Value::String(s) => {
            if let Some(new) = map.get(s.as_str()) {
                *s = new.clone();
            } else if let Some(new) = s.strip_prefix('#').and_then(|id| map.get(id)) {
                *s = format!("#{new}");
            }
        }
        serde_json::Value::Array(items) => items.iter_mut().for_each(|v| remap(v, map)),
        serde_json::Value::Object(o) => o.values_mut().for_each(|v| remap(v, map)),
        _ => {}
    }
}
