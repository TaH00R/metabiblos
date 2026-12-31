use std::{collections::HashMap, time::Duration};

use web_time::Instant;

use base64::Engine;
use metabiblos_model::*;

use crate::{ParseOutput, ParseRequest};

#[derive(Debug, Clone, Copy)]
pub struct Limits {
    pub input_bytes: u64,
    pub expanded_bytes: u64,
    pub entries: usize,
    pub image_bytes: u64,
    pub image_pixels: u64,
    pub pages: usize,
    /// Time the caller allows for the whole import. Optional work stops before it runs out.
    pub time: Duration,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            input_bytes: 50 << 20,
            expanded_bytes: 250 << 20,
            entries: 5_000,
            image_bytes: 20 << 20,
            image_pixels: 40_000_000,
            pages: 5_000,
            time: Duration::from_secs(60),
        }
    }
}

#[derive(Debug, Clone, thiserror::Error)]
#[error("{message}")]
pub struct ParseError {
    pub code: &'static str,
    pub message: String,
}

impl ParseError {
    pub fn new(code: &'static str, message: impl Into<String>) -> Self {
        Self { code, message: message.into() }
    }
}

/// Supplies images referenced by relative path. Implementations own the path policy.
pub trait AssetResolver {
    fn load(&self, relative: &str, max_bytes: u64) -> Result<Vec<u8>, String>;
}

pub(crate) struct Importer<'a> {
    pub limits: Limits,
    pub source: Source,
    pub filename: &'a str,
    started: Instant,
    resolver: Option<&'a dyn AssetResolver>,
    progress: &'a mut dyn FnMut(&str, f32),
    assets: Vec<(Asset, Vec<u8>)>,
    by_hash: HashMap<String, String>,
    diagnostics: Vec<Diagnostic>,
    /// (code, message) pairs already reported, with repeat counts.
    seen: HashMap<(String, String), usize>,
}

impl<'a> Importer<'a> {
    pub fn new(request: &ParseRequest<'a>, kind: SourceKind, progress: &'a mut dyn FnMut(&str, f32)) -> Self {
        Self {
            limits: request.limits,
            source: Source {
                id: new_id(),
                kind,
                sha256: sha256_hex(request.bytes),
                filename: request.filename.rsplit(['/', '\\']).next().unwrap_or_default().to_owned(),
                size: request.bytes.len() as u64,
            },
            filename: request.filename,
            started: Instant::now(),
            resolver: request.resolver,
            progress,
            assets: vec![],
            by_hash: HashMap::new(),
            diagnostics: vec![],
            seen: HashMap::new(),
        }
    }

    /// When optional work has to stop so that the rest still fits in the time limit.
    pub fn soft_deadline(&self) -> Instant {
        self.started + self.limits.time.mul_f64(0.8)
    }

    pub fn progress(&mut self, phase: &str, fraction: f32) {
        (self.progress)(phase, fraction);
    }

    /// Repeats of the same diagnostic are folded into one entry with a count.
    pub fn report(&mut self, severity: Severity, code: &str, message: impl Into<String>, suggestion: &str) {
        let message = message.into();
        if let Some(count) = self.seen.get_mut(&(code.to_owned(), message.clone())) {
            *count += 1;
            return;
        }
        self.seen.insert((code.to_owned(), message.clone()), 1);
        self.diagnostics.push(Diagnostic {
            code: code.into(),
            severity,
            message,
            suggestion: (!suggestion.is_empty()).then(|| suggestion.to_owned()),
            source_id: Some(self.source.id.clone()),
            block_id: None,
        });
    }

    pub fn warn(&mut self, code: &str, message: impl Into<String>, suggestion: &str) {
        self.report(Severity::Warning, code, message, suggestion);
    }

    pub fn native(&self) -> Provenance {
        Provenance { source_id: self.source.id.clone(), method: "native".into(), ..Default::default() }
    }

    /// Loads an image for a non-container source: `data:` URIs or the caller's resolver.
    pub fn load_image(&mut self, src: &str) -> Option<String> {
        if let Some(rest) = src.strip_prefix("data:") {
            let Some((_, data)) = rest.split_once(";base64,") else {
                self.warn("IMAGE_UNREADABLE", "An embedded image uses an unsupported data URI.", "");
                return None;
            };
            let clean: String = data.chars().filter(|c| !c.is_whitespace()).collect();
            return match base64::engine::general_purpose::STANDARD.decode(clean) {
                Ok(bytes) => self.add_image("embedded image", bytes),
                Err(_) => {
                    self.warn("IMAGE_UNREADABLE", "An embedded image has invalid base64 data.", "");
                    None
                }
            };
        }
        if src.contains("://") || src.starts_with("//") {
            self.warn(
                "REMOTE_IMAGE_SKIPPED",
                format!("Remote image was not downloaded: {}", clip(src)),
                "Save the image next to the source file and import again.",
            );
            return None;
        }
        let path = percent_decode(src);
        match self.resolver.map(|r| r.load(&path, self.limits.image_bytes)) {
            Some(Ok(bytes)) => self.add_image(&path, bytes),
            Some(Err(reason)) => {
                self.warn("IMAGE_MISSING", format!("Image {} was not included: {reason}", clip(src)), "");
                None
            }
            None => {
                self.warn(
                    "IMAGE_MISSING",
                    format!("Image {} is a separate file and was not uploaded.", clip(src)),
                    "Import with the CLI, which can read images beside the document, or use an EPUB.",
                );
                None
            }
        }
    }

    /// Validates and registers image bytes. Returns the asset ID, or `None` with a diagnostic.
    pub fn add_image(&mut self, name: &str, bytes: Vec<u8>) -> Option<String> {
        let hash = sha256_hex(&bytes);
        if let Some(id) = self.by_hash.get(&hash) {
            return Some(id.clone());
        }
        let name = clip(name);
        if bytes.len() as u64 > self.limits.image_bytes {
            self.warn(
                "IMAGE_TOO_LARGE",
                format!("{name} exceeds the image size limit and was left out."),
                "",
            );
            return None;
        }
        let mime = match image::guess_format(&bytes) {
            Ok(image::ImageFormat::Png) => "image/png",
            Ok(image::ImageFormat::Jpeg) => "image/jpeg",
            Ok(image::ImageFormat::Gif) => "image/gif",
            Ok(image::ImageFormat::WebP) => "image/webp",
            _ => {
                self.warn(
                    "IMAGE_UNSUPPORTED",
                    format!("{name} is not a PNG, JPEG, GIF or WebP image and was left out."),
                    "SVG is excluded because it can carry scripts. Convert it to PNG.",
                );
                return None;
            }
        };
        let size = image::ImageReader::new(std::io::Cursor::new(&bytes))
            .with_guessed_format()
            .ok()
            .and_then(|r| r.into_dimensions().ok());
        let Some((width, height)) = size else {
            self.warn("IMAGE_UNREADABLE", format!("{name} is damaged and was left out."), "");
            return None;
        };
        if u64::from(width) * u64::from(height) > self.limits.image_pixels {
            self.warn("IMAGE_TOO_LARGE", format!("{name} is {width}x{height} pixels and was left out."), "");
            return None;
        }
        let asset = Asset {
            id: new_id(),
            path: format!("assets/{hash}.{}", extension_for(mime)?),
            sha256: hash.clone(),
            mime: mime.into(),
            size: bytes.len() as u64,
            width: Some(width),
            height: Some(height),
        };
        let id = asset.id.clone();
        self.by_hash.insert(hash, id.clone());
        self.assets.push((asset, bytes));
        Some(id)
    }

    /// Builds a figure, never leaving alt text silently empty.
    pub fn figure(&mut self, asset_id: String, alt: Option<&str>, caption: Vec<Inline>) -> BlockKind {
        let decorative = alt.is_some_and(|a| a.trim().is_empty()) && caption.is_empty();
        let mut text = alt.unwrap_or_default().trim().to_owned();
        if text.is_empty() && !decorative {
            self.warn(
                "MISSING_ALT_TEXT",
                "An image has no description in the source.",
                "Describe it in the editor, or mark it decorative.",
            );
            text = "Image without description".into();
        }
        BlockKind::Figure { asset_id, alt: text, decorative, caption }
    }

    pub fn finish(mut self, metadata: Metadata, chapters: Vec<Chapter>) -> Result<ParseOutput, ParseError> {
        if chapters.iter().all(|c| c.blocks.is_empty()) {
            return Err(ParseError::new("NO_CONTENT", "No readable content was found in this file."));
        }
        for d in &mut self.diagnostics {
            let count = self.seen.get(&(d.code.clone(), d.message.clone())).copied().unwrap_or(1);
            if count > 1 {
                d.message = format!("{} ({count} times)", d.message);
            }
        }
        let book = Book {
            schema_version: SCHEMA_VERSION.into(),
            id: new_id(),
            metadata,
            sources: vec![self.source],
            chapters,
            assets: self.assets.iter().map(|(a, _)| a.clone()).collect(),
            diagnostics: self.diagnostics,
        };
        Ok(ParseOutput { book, assets: self.assets })
    }
}

/// Shortens untrusted strings before they are put in a message.
pub(crate) fn clip(s: &str) -> String {
    let clean: String = s.chars().filter(|c| !c.is_control()).take(81).collect();
    if clean.chars().count() > 80 { clean.chars().take(80).chain(['…']).collect() } else { clean }
}

pub(crate) fn percent_decode(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        let hex = |b: u8| (b as char).to_digit(16);
        if bytes[i] == b'%'
            && let (Some(a), Some(b)) =
                (bytes.get(i + 1).copied().and_then(hex), bytes.get(i + 2).copied().and_then(hex))
        {
            out.push((a * 16 + b) as u8);
            i += 3;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

pub(crate) fn utf8(bytes: &[u8]) -> Result<&str, ParseError> {
    std::str::from_utf8(bytes).map_err(|e| {
        ParseError::new(
            "INVALID_ENCODING",
            format!(
                "The file is not valid UTF-8 (first problem at byte {}). Re-save it as UTF-8.",
                e.valid_up_to()
            ),
        )
    })
}
