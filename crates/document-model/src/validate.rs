use std::collections::{HashMap, HashSet};

use crate::{Block, BlockKind, Book, Cell, Inline, SCHEMA_VERSION};

/// Kept low enough that a document always fits serde_json's recursion limit of 128.
pub const MAX_BLOCK_DEPTH: usize = 22;
pub const MAX_INLINE_DEPTH: usize = 10;
pub const MAX_BLOCKS: usize = 500_000;
pub const MAX_TABLE_COLUMNS: usize = 1_000;

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct ModelIssue {
    pub path: String,
    pub message: String,
}

impl std::fmt::Display for ModelIssue {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}: {}", self.path, self.message)
    }
}

pub const IMAGE_TYPES: [(&str, &str); 4] =
    [("image/png", "png"), ("image/jpeg", "jpg"), ("image/gif", "gif"), ("image/webp", "webp")];

pub fn extension_for(mime: &str) -> Option<&'static str> {
    IMAGE_TYPES.iter().find(|(m, _)| *m == mime).map(|(_, e)| *e)
}

/// External link policy shared by parsers, validation and the renderer.
pub fn is_safe_external_href(href: &str) -> bool {
    let lower = href.to_ascii_lowercase();
    ["http://", "https://", "mailto:", "tel:"].iter().any(|p| lower.starts_with(p))
        && href.len() <= 4096
        && !href.chars().any(|c| c.is_control() || c.is_whitespace())
}

pub fn is_valid_id(id: &str) -> bool {
    (1..=64).contains(&id.len()) && id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

struct Validator<'a> {
    issues: Vec<ModelIssue>,
    ids: HashSet<&'a str>,
    footnotes: HashSet<&'a str>,
    targets: HashSet<&'a str>,
    assets: HashSet<&'a str>,
    sources: HashSet<&'a str>,
    references: Vec<(String, &'a str, bool)>,
    blocks: usize,
}

/// Checks every model invariant. An empty result means the book is safe to store and render.
pub fn validate(book: &Book) -> Vec<ModelIssue> {
    let mut v = Validator {
        issues: vec![],
        ids: HashSet::new(),
        footnotes: HashSet::new(),
        targets: HashSet::new(),
        assets: HashSet::new(),
        sources: HashSet::new(),
        references: vec![],
        blocks: 0,
    };
    let major_minor = |s: &str| s.split('.').take(2).map(str::to_owned).collect::<Vec<_>>();
    if major_minor(&book.schema_version) != major_minor(SCHEMA_VERSION) {
        v.issue(
            "schemaVersion",
            format!("unsupported version {:?}; this build reads {SCHEMA_VERSION}", book.schema_version),
        );
    }
    v.id("id", &book.id);
    if book.metadata.title.trim().is_empty() {
        v.issue("metadata.title", "title is required");
    }
    if !book.metadata.language.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-') {
        v.issue("metadata.language", "must be a BCP 47 language tag");
    }
    for (i, s) in book.sources.iter().enumerate() {
        let at = format!("sources[{i}]");
        v.id(&at, &s.id);
        v.sources.insert(&s.id);
        if !is_sha256(&s.sha256) {
            v.issue(&at, "sha256 must be 64 lowercase hex digits");
        }
    }
    for (i, a) in book.assets.iter().enumerate() {
        let at = format!("assets[{i}]");
        v.id(&at, &a.id);
        v.assets.insert(&a.id);
        if !is_sha256(&a.sha256) {
            v.issue(&at, "sha256 must be 64 lowercase hex digits");
        }
        match extension_for(&a.mime) {
            None => v.issue(&at, format!("unsupported asset type {:?}", a.mime)),
            Some(ext) if a.path != format!("assets/{}.{ext}", a.sha256) => {
                v.issue(&at, "path must be assets/<sha256>.<ext>")
            }
            _ => {}
        }
    }
    if book.chapters.is_empty() {
        v.issue("chapters", "a book needs at least one chapter");
    }
    for (i, chapter) in book.chapters.iter().enumerate() {
        let at = format!("chapters[{i}]");
        v.id(&at, &chapter.id);
        v.targets.insert(&chapter.id);
        if chapter.title.trim().is_empty() {
            v.issue(&at, "chapter title is required");
        }
        if chapter.part.as_deref().is_some_and(|p| p.trim().is_empty()) {
            v.issue(&at, "part title may not be blank");
        }
        v.provenance(&at, &chapter.provenance);
        v.block_list(&at, &chapter.blocks, 0);
    }
    for (at, target, footnote) in std::mem::take(&mut v.references) {
        let known = if footnote { &v.footnotes } else { &v.targets };
        if !known.contains(target) {
            v.issue(
                &at,
                format!("reference to unknown {} {target:?}", if footnote { "footnote" } else { "target" }),
            );
        }
    }
    v.issues
}

fn is_sha256(s: &str) -> bool {
    s.len() == 64 && s.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

impl<'a> Validator<'a> {
    fn issue(&mut self, path: &str, message: impl Into<String>) {
        if self.issues.len() < 100 {
            self.issues.push(ModelIssue { path: path.into(), message: message.into() });
        }
    }

    fn id(&mut self, at: &str, id: &'a str) {
        if !is_valid_id(id) {
            self.issue(at, format!("invalid id {id:?}"));
        }
        if !self.ids.insert(id) {
            self.issue(at, format!("duplicate id {id:?}"));
        }
    }

    fn provenance(&mut self, at: &str, provenance: &'a [crate::Provenance]) {
        for p in provenance {
            if !self.sources.contains(p.source_id.as_str()) {
                self.issue(at, format!("provenance names unknown source {:?}", p.source_id));
            }
            if p.page == Some(0) {
                self.issue(at, "pages are 1-based");
            }
            if p.bbox
                .is_some_and(|b| b.iter().any(|v| !(0.0..=1.0).contains(v)) || b[0] > b[2] || b[1] > b[3])
            {
                self.issue(at, "bbox must be normalized [left, top, right, bottom]");
            }
            if p.confidence.is_some_and(|c| !(0.0..=1.0).contains(&c)) {
                self.issue(at, "confidence must be between 0 and 1");
            }
            if p.byte_range.is_some_and(|r| r[0] > r[1]) {
                self.issue(at, "byteRange is reversed");
            }
        }
    }

    fn block_list(&mut self, at: &str, blocks: &'a [Block], depth: usize) {
        if depth > MAX_BLOCK_DEPTH {
            self.issue(at, format!("blocks nest deeper than {MAX_BLOCK_DEPTH}"));
            return;
        }
        for (i, block) in blocks.iter().enumerate() {
            self.blocks += 1;
            if self.blocks > MAX_BLOCKS {
                if self.blocks == MAX_BLOCKS + 1 {
                    self.issue(at, format!("more than {MAX_BLOCKS} blocks"));
                }
                return;
            }
            self.block(&format!("{at}.blocks[{i}]"), block, depth);
        }
    }

    fn block(&mut self, at: &str, block: &'a Block, depth: usize) {
        self.id(at, &block.id);
        self.targets.insert(&block.id);
        self.provenance(at, &block.provenance);
        match &block.kind {
            BlockKind::Heading { level, .. } if !(1..=6).contains(level) => {
                self.issue(at, "heading level must be 1-6")
            }
            BlockKind::Figure { asset_id, alt, decorative, .. } => {
                if !self.assets.contains(asset_id.as_str()) {
                    self.issue(at, format!("figure references unknown asset {asset_id:?}"));
                }
                if alt.is_empty() && !decorative {
                    self.issue(at, "alt text is required unless the figure is decorative");
                }
            }
            BlockKind::Equation { asset_id: Some(asset), alt, .. } => {
                if !self.assets.contains(asset.as_str()) {
                    self.issue(at, format!("equation references unknown asset {asset:?}"));
                }
                if alt.as_deref().unwrap_or_default().trim().is_empty() {
                    self.issue(at, "an equation picture needs a text version");
                }
            }
            BlockKind::Table { rows, .. } => {
                if let Err(message) = table_shape(rows) {
                    self.issue(at, message);
                }
            }
            BlockKind::Footnote { label, .. } => {
                if label.is_empty() {
                    self.issue(at, "footnote label is required");
                }
                self.footnotes.insert(&block.id);
            }
            BlockKind::PageFallback { page: 0, .. } => self.issue(at, "pages are 1-based"),
            _ => {}
        }
        for group in block.inline_groups() {
            self.inlines(at, group, 0);
        }
        for group in block.child_groups() {
            self.block_list(at, group, depth + 1);
        }
    }

    fn inlines(&mut self, at: &str, inlines: &'a [Inline], depth: usize) {
        if depth > MAX_INLINE_DEPTH {
            self.issue(at, format!("inline content nests deeper than {MAX_INLINE_DEPTH}"));
            return;
        }
        for inline in inlines {
            match inline {
                Inline::Link { href, .. } => match href.strip_prefix('#') {
                    Some(target) => self.references.push((at.to_owned(), target, false)),
                    None if !is_safe_external_href(href) => {
                        self.issue(at, "link must be http(s), mailto, tel or an internal #id")
                    }
                    None => {}
                },
                Inline::FootnoteRef { target } => self.references.push((at.to_owned(), target, true)),
                _ => {}
            }
            if let Some(children) = inline.children() {
                self.inlines(at, children, depth + 1);
            }
        }
    }
}

/// Every grid slot must be covered by exactly one cell once spans are applied.
pub fn table_shape(rows: &[Vec<Cell>]) -> Result<usize, String> {
    let Some(first) = rows.first() else {
        return Err("table has no rows".into());
    };
    let mut width = 0usize;
    for cell in first {
        width = width.saturating_add(cell.col_span as usize);
    }
    if width == 0 || width > MAX_TABLE_COLUMNS {
        return Err(format!("table must have 1-{MAX_TABLE_COLUMNS} columns"));
    }
    let mut carried: HashMap<usize, u32> = HashMap::new();
    for (r, row) in rows.iter().enumerate() {
        let mut next: HashMap<usize, u32> = HashMap::new();
        let mut col = 0usize;
        let mut cells = row.iter();
        loop {
            while let Some(left) = carried.get(&col) {
                if *left > 1 {
                    next.insert(col, left - 1);
                }
                col += 1;
            }
            let Some(cell) = cells.next() else { break };
            if cell.col_span == 0 || cell.row_span == 0 {
                return Err("cell spans must be at least 1".into());
            }
            if cell.row_span as usize > rows.len() - r {
                return Err(format!("row {r} spans past the end of the table"));
            }
            for _ in 0..cell.col_span {
                if col >= width || carried.contains_key(&col) {
                    return Err(format!("row {r} does not fit the {width}-column grid"));
                }
                if cell.row_span > 1 {
                    next.insert(col, cell.row_span - 1);
                }
                col += 1;
            }
        }
        if col != width {
            return Err(format!("row {r} covers {col} of {width} columns"));
        }
        carried = next;
    }
    Ok(width)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::*;

    fn book(blocks: Vec<Block>) -> Book {
        Book {
            schema_version: SCHEMA_VERSION.into(),
            id: new_id(),
            metadata: Metadata { title: "T".into(), language: "en".into(), ..Default::default() },
            sources: vec![],
            chapters: vec![Chapter {
                id: "c1".into(),
                title: "One".into(),
                part: None,
                blocks,
                provenance: vec![],
            }],
            assets: vec![],
            diagnostics: vec![],
        }
    }
    fn para(inlines: Vec<Inline>) -> Block {
        Block::new(BlockKind::Paragraph { inlines }, vec![])
    }
    fn cell(col_span: u32, row_span: u32) -> Cell {
        Cell { header: false, col_span, row_span, inlines: vec![] }
    }

    #[test]
    fn accepts_minimal_book_and_round_trips() {
        let b = book(vec![para(vec![Inline::text("héllo")])]);
        assert!(validate(&b).is_empty());
        let json = serde_json::to_string(&b).unwrap();
        assert_eq!(serde_json::from_str::<Book>(&json).unwrap(), b);
    }

    #[test]
    fn rejects_unsafe_links_and_dangling_references() {
        for href in ["javascript:alert(1)", "data:text/html,x", "#missing", "file:///etc/passwd", "//evil"] {
            let b = book(vec![para(vec![Inline::Link { href: href.into(), children: vec![] }])]);
            assert_eq!(validate(&b).len(), 1, "{href}");
        }
        let b = book(vec![para(vec![Inline::FootnoteRef { target: "c1".into() }])]);
        assert_eq!(validate(&b).len(), 1, "a chapter is not a footnote");
    }

    #[test]
    fn rejects_duplicate_ids_missing_alt_and_bad_version() {
        let mut b = book(vec![para(vec![]), para(vec![])]);
        b.chapters[0].blocks[1].id = b.chapters[0].blocks[0].id.clone();
        b.schema_version = "9.0.0".into();
        b.chapters[0].blocks.push(Block::new(
            BlockKind::Figure {
                asset_id: "none".into(),
                alt: String::new(),
                decorative: false,
                caption: vec![],
            },
            vec![],
        ));
        assert_eq!(validate(&b).len(), 4);
    }

    #[test]
    fn unknown_kinds_fail_instead_of_being_dropped() {
        let json = r#"{"id":"b","type":"hologram"}"#;
        assert!(serde_json::from_str::<Block>(json).is_err());
    }

    #[test]
    fn table_grid() {
        assert_eq!(table_shape(&[vec![cell(1, 2), cell(1, 1)], vec![cell(1, 1)]]), Ok(2));
        assert!(table_shape(&[vec![cell(1, 1), cell(1, 1)], vec![cell(1, 1)]]).is_err());
        assert!(table_shape(&[vec![cell(1, 3)]]).is_err());
        assert!(table_shape(&[vec![cell(u32::MAX, 1)]]).is_err());
    }

    #[test]
    fn deepest_valid_document_survives_json() {
        let mut inline = Inline::text("x");
        for _ in 0..MAX_INLINE_DEPTH {
            inline = Inline::Strong { children: vec![inline] };
        }
        let mut block = para(vec![inline]);
        for _ in 0..MAX_BLOCK_DEPTH {
            block = Block::new(
                BlockKind::List { ordered: false, start: 1, items: vec![ListItem { blocks: vec![block] }] },
                vec![],
            );
        }
        let b = book(vec![block]);
        assert_eq!(validate(&b), vec![]);
        let json = serde_json::to_string(&b).unwrap();
        assert_eq!(serde_json::from_str::<Book>(&json).unwrap(), b);
    }

    #[test]
    fn schema_file_is_current() {
        let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../schemas/mdm.schema.json");
        let current = serde_json::to_string_pretty(&json_schema()).unwrap() + "\n";
        if std::env::var_os("UPDATE_GOLDEN").is_some() {
            std::fs::write(path, &current).unwrap();
        }
        assert_eq!(
            std::fs::read_to_string(path).unwrap_or_default(),
            current,
            "run UPDATE_GOLDEN=1 cargo test"
        );
    }
}
