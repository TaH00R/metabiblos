//! MDM to semantic HTML. Every byte of book content is escaped here; the only script and style
//! that reach an export are the ones compiled into this crate.

mod export;
mod html;
mod theme;

pub use export::*;
pub use theme::*;

#[derive(Debug, thiserror::Error)]
pub enum RenderError {
    #[error("The theme is not usable: {0}")]
    Theme(String),
    #[error("Image {0} is missing from the project")]
    MissingAsset(String),
    #[error("The book is too large for a single HTML file ({0} MiB). Export a ZIP site instead.")]
    TooLarge(u64),
    #[error("Export check failed: {0}")]
    Integrity(String),
    #[error("Could not write the archive: {0}")]
    Zip(#[from] zip::result::ZipError),
    #[error("Could not write the export: {0}")]
    Io(#[from] std::io::Error),
}

impl RenderError {
    pub fn code(&self) -> &'static str {
        match self {
            Self::Theme(_) => "INVALID_THEME",
            Self::MissingAsset(_) => "MISSING_ASSET",
            Self::TooLarge(_) => "EXPORT_TOO_LARGE",
            Self::Integrity(_) | Self::Zip(_) | Self::Io(_) => "EXPORT_FAILED",
        }
    }
}
