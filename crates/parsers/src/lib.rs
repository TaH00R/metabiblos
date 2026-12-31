//! Parser adapters: untrusted bytes in, validated MDM plus asset bytes and diagnostics out.
//! Nothing here touches the network or the filesystem.

mod context;
mod epub;
mod html;
mod links;
mod markdown;
mod parallel;
mod pdf;
mod pdf_image;
mod pdf_math;
mod pdf_regions;
mod pdf_symbols;
mod pdf_text;
mod txt;
mod xml;

pub use context::{AssetResolver, Limits, ParseError};
pub use parallel::MAX_THREADS;

use context::Importer;
use metabiblos_model::{Asset, Book, SourceKind, validate};

pub struct ParseRequest<'a> {
    pub bytes: &'a [u8],
    pub filename: &'a str,
    pub limits: Limits,
    /// Looks up relative images for formats that are not containers.
    pub resolver: Option<&'a dyn AssetResolver>,
}

#[derive(Debug)]
pub struct ParseOutput {
    pub book: Book,
    pub assets: Vec<(Asset, Vec<u8>)>,
}

/// Identifies the format from content first; the file name only separates the text formats.
pub fn probe(bytes: &[u8], filename: &str) -> Result<SourceKind, ParseError> {
    let ext = filename.rsplit_once('.').map(|(_, e)| e.to_ascii_lowercase()).unwrap_or_default();
    if bytes.is_empty() {
        return Err(ParseError::new("EMPTY_INPUT", "The file is empty."));
    }
    if bytes[..bytes.len().min(1024)].windows(5).any(|w| w == b"%PDF-") {
        return Ok(SourceKind::Pdf);
    }
    if bytes.starts_with(b"PK\x03\x04") || bytes.starts_with(b"PK\x05\x06") {
        return match ext.as_str() {
            "docx" | "odt" | "xlsx" | "pptx" | "cbz" => Err(unsupported(&ext)),
            _ => Ok(SourceKind::Epub),
        };
    }
    if bytes.get(60..68) == Some(b"BOOKMOBI") {
        return Err(unsupported("mobi/azw"));
    }
    match ext.as_str() {
        "epub" => {
            Err(ParseError::new("MALFORMED_EPUB", "The file is named .epub but is not a ZIP container."))
        }
        // Some damaged files lost their first bytes but can still be recovered.
        "pdf" => Ok(SourceKind::Pdf),
        "md" | "markdown" | "mdown" => Ok(SourceKind::Markdown),
        "txt" | "text" => Ok(SourceKind::Text),
        _ => Err(unsupported(&ext)),
    }
}

fn unsupported(ext: &str) -> ParseError {
    ParseError::new(
        "UNSUPPORTED_FORMAT",
        format!("{ext:?} files are not supported yet. Supported: EPUB, Markdown, TXT and text-based PDF."),
    )
}

pub fn parse(request: &ParseRequest, progress: &mut dyn FnMut(&str, f32)) -> Result<ParseOutput, ParseError> {
    if request.bytes.len() as u64 > request.limits.input_bytes {
        return Err(ParseError::new(
            "INPUT_TOO_LARGE",
            format!("The file is larger than the {} MiB limit.", request.limits.input_bytes >> 20),
        ));
    }
    progress("probe", 0.0);
    let kind = probe(request.bytes, request.filename)?;
    let mut importer = Importer::new(request, kind, progress);
    let (metadata, chapters) = match kind {
        SourceKind::Markdown => markdown::parse(&mut importer, request.bytes)?,
        SourceKind::Text => txt::parse(&mut importer, request.bytes)?,
        SourceKind::Epub => epub::parse(&mut importer, request.bytes)?,
        SourceKind::Pdf => pdf::parse(&mut importer, request.bytes)?,
    };
    importer.progress("validate", 0.95);
    let output = importer.finish(metadata, chapters)?;
    if let Some(issue) = validate(&output.book).first() {
        return Err(ParseError::new("INVALID_MODEL", format!("Conversion broke a document rule: {issue}")));
    }
    Ok(output)
}

/// File name without directory or extension, used when a source has no title.
fn title_from(filename: &str) -> String {
    let name = filename.rsplit(['/', '\\']).next().unwrap_or(filename);
    let stem = name.rsplit_once('.').map_or(name, |(s, _)| s).trim();
    if stem.is_empty() { "Untitled".into() } else { stem.replace('_', " ") }
}
