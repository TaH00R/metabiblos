//! Durable projects. A project is a self-contained directory; `manifest.json` is the only commit
//! point, so an interrupted save leaves the previous revision in place.

mod library;
mod project;

pub use library::*;
pub use project::*;

#[derive(Debug, thiserror::Error)]
pub enum StoreError {
    #[error("There is no such project.")]
    NotFound,
    #[error("The book was changed elsewhere since it was loaded.")]
    Stale { current: String },
    #[error("The document is not valid: {0}")]
    Invalid(String),
    #[error("The project files are damaged: {0}")]
    Corrupt(String),
    #[error("{0} already exists.")]
    Exists(String),
    #[error("Storage error: {0}")]
    Io(#[from] std::io::Error),
    #[error("Library index error: {0}")]
    Sql(#[from] rusqlite::Error),
}
