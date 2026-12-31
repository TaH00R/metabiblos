use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Book {
    pub schema_version: String,
    pub id: String,
    pub metadata: Metadata,
    #[serde(default)]
    pub sources: Vec<Source>,
    pub chapters: Vec<Chapter>,
    #[serde(default)]
    pub assets: Vec<Asset>,
    #[serde(default)]
    pub diagnostics: Vec<Diagnostic>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Metadata {
    pub title: String,
    #[serde(default)]
    pub language: String,
    #[serde(default)]
    pub authors: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub publisher: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rights: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum SourceKind {
    Markdown,
    Text,
    Epub,
    Pdf,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Source {
    pub id: String,
    pub kind: SourceKind,
    pub sha256: String,
    pub filename: String,
    pub size: u64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Chapter {
    pub id: String,
    pub title: String,
    /// Title of the part of the book that begins with this chapter.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub part: Option<String>,
    pub blocks: Vec<Block>,
    #[serde(default)]
    pub provenance: Vec<Provenance>,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum Origin {
    #[default]
    Imported,
    /// Imported, then changed by a person. The source text stays available through earlier
    /// revisions and the retained source file.
    Edited,
    /// Written in the Studio; has no source.
    Authored,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct Block {
    pub id: String,
    #[serde(flatten)]
    pub kind: BlockKind,
    #[serde(default)]
    pub origin: Origin,
    #[serde(default)]
    pub provenance: Vec<Provenance>,
}

/// Pictures of formulas are stored at this many pixels per em of the surrounding text, so they can
/// be shown at the size of the text around them.
pub const EQUATION_PIXELS_PER_EM: u32 = 36;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "type", rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum BlockKind {
    Paragraph {
        inlines: Vec<Inline>,
    },
    Heading {
        level: u8,
        inlines: Vec<Inline>,
    },
    Quote {
        blocks: Vec<Block>,
    },
    List {
        ordered: bool,
        #[serde(default = "one")]
        start: u64,
        items: Vec<ListItem>,
    },
    Code {
        #[serde(default)]
        language: String,
        text: String,
    },
    /// TeX source, or a picture of the formula as printed when the source has no TeX.
    Equation {
        latex: String,
        #[serde(default)]
        display: bool,
        /// Picture at [`EQUATION_PIXELS_PER_EM`]. Shown instead of `latex`.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        asset_id: Option<String>,
        /// The formula in words or plain symbols. Required with a picture.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        alt: Option<String>,
    },
    Figure {
        asset_id: String,
        /// Empty only when the image is decorative.
        alt: String,
        #[serde(default)]
        decorative: bool,
        #[serde(default)]
        caption: Vec<Inline>,
    },
    Table {
        #[serde(default)]
        caption: Vec<Inline>,
        rows: Vec<Vec<Cell>>,
    },
    Footnote {
        label: String,
        blocks: Vec<Block>,
    },
    ThematicBreak,
    Section {
        title: String,
        blocks: Vec<Block>,
    },
    /// A source page that could not be reconstructed as text. Never presented as converted content.
    PageFallback {
        page: u32,
        reason: String,
    },
}

fn one() -> u64 {
    1
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ListItem {
    pub blocks: Vec<Block>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Cell {
    #[serde(default)]
    pub header: bool,
    #[serde(default = "one32")]
    pub col_span: u32,
    #[serde(default = "one32")]
    pub row_span: u32,
    pub inlines: Vec<Inline>,
}

fn one32() -> u32 {
    1
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "type", rename_all = "camelCase", rename_all_fields = "camelCase", deny_unknown_fields)]
pub enum Inline {
    Text {
        value: String,
    },
    Emphasis {
        children: Vec<Inline>,
    },
    Strong {
        children: Vec<Inline>,
    },
    Strikethrough {
        children: Vec<Inline>,
    },
    Superscript {
        children: Vec<Inline>,
    },
    Subscript {
        children: Vec<Inline>,
    },
    Code {
        value: String,
    },
    /// `href` is http(s), mailto, tel, or `#<chapter or block id>`.
    Link {
        href: String,
        children: Vec<Inline>,
    },
    Math {
        latex: String,
    },
    /// `target` is the ID of a footnote block.
    FootnoteRef {
        target: String,
    },
    LineBreak,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Asset {
    pub id: String,
    pub sha256: String,
    pub mime: String,
    pub size: u64,
    /// Always `assets/<sha256>.<ext>`.
    pub path: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub width: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub height: Option<u32>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Provenance {
    pub source_id: String,
    /// 1-based page (PDF).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub page: Option<u32>,
    /// `[left, top, right, bottom]`, normalized 0-1, origin top left (PDF).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bbox: Option<[f64; 4]>,
    /// Package-relative path (EPUB).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    /// Source element ID (EPUB).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub anchor: Option<String>,
    /// UTF-8 byte offsets `[start, end)` (text formats).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub byte_range: Option<[u64; 2]>,
    pub method: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub confidence: Option<f64>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum Severity {
    Info,
    Warning,
    Error,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Diagnostic {
    pub code: String,
    pub severity: Severity,
    pub message: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub suggestion: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub block_id: Option<String>,
}

impl Chapter {
    pub fn new(id: String, title: impl Into<String>, provenance: Vec<Provenance>) -> Self {
        Self { id, title: title.into(), part: None, blocks: vec![], provenance }
    }
}

impl Block {
    pub fn new(kind: BlockKind, provenance: Vec<Provenance>) -> Self {
        Self { id: crate::new_id(), kind, origin: Origin::Imported, provenance }
    }

    /// Nested block groups, in reading order.
    pub fn child_groups(&self) -> Vec<&Vec<Block>> {
        match &self.kind {
            BlockKind::Quote { blocks }
            | BlockKind::Footnote { blocks, .. }
            | BlockKind::Section { blocks, .. } => vec![blocks],
            BlockKind::List { items, .. } => items.iter().map(|i| &i.blocks).collect(),
            _ => vec![],
        }
    }

    pub fn child_groups_mut(&mut self) -> Vec<&mut Vec<Block>> {
        match &mut self.kind {
            BlockKind::Quote { blocks }
            | BlockKind::Footnote { blocks, .. }
            | BlockKind::Section { blocks, .. } => vec![blocks],
            BlockKind::List { items, .. } => items.iter_mut().map(|i| &mut i.blocks).collect(),
            _ => vec![],
        }
    }

    /// Inline runs directly owned by this block.
    pub fn inline_groups(&self) -> Vec<&Vec<Inline>> {
        match &self.kind {
            BlockKind::Paragraph { inlines } | BlockKind::Heading { inlines, .. } => vec![inlines],
            BlockKind::Figure { caption, .. } => vec![caption],
            BlockKind::Table { caption, rows } => {
                std::iter::once(caption).chain(rows.iter().flatten().map(|c| &c.inlines)).collect()
            }
            _ => vec![],
        }
    }

    pub fn inline_groups_mut(&mut self) -> Vec<&mut Vec<Inline>> {
        match &mut self.kind {
            BlockKind::Paragraph { inlines } | BlockKind::Heading { inlines, .. } => vec![inlines],
            BlockKind::Figure { caption, .. } => vec![caption],
            BlockKind::Table { caption, rows } => {
                std::iter::once(caption).chain(rows.iter_mut().flatten().map(|c| &mut c.inlines)).collect()
            }
            _ => vec![],
        }
    }
}

impl Inline {
    pub fn text(value: impl Into<String>) -> Self {
        Self::Text { value: value.into() }
    }

    pub fn children(&self) -> Option<&Vec<Inline>> {
        match self {
            Self::Emphasis { children }
            | Self::Strong { children }
            | Self::Strikethrough { children }
            | Self::Superscript { children }
            | Self::Subscript { children }
            | Self::Link { children, .. } => Some(children),
            _ => None,
        }
    }

    pub fn children_mut(&mut self) -> Option<&mut Vec<Inline>> {
        match self {
            Self::Emphasis { children }
            | Self::Strong { children }
            | Self::Strikethrough { children }
            | Self::Superscript { children }
            | Self::Subscript { children }
            | Self::Link { children, .. } => Some(children),
            _ => None,
        }
    }
}
