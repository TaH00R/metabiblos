//! Project directories written and read by the command line. A project is self-contained, and appears
//! only once it is complete.

mod project;

pub use project::*;

#[derive(Debug, thiserror::Error)]
pub enum StoreError {
    #[error("There is no such project.")]
    NotFound,
    #[error("The document is not valid: {0}")]
    Invalid(String),
    #[error("The project files are damaged: {0}")]
    Corrupt(String),
    #[error("{0} already exists.")]
    Exists(String),
    #[error("Storage error: {0}")]
    Io(#[from] std::io::Error),
}
