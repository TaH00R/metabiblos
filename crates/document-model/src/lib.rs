//! Metabiblos Document Model (MDM): the canonical, UI- and IO-independent representation of a book.

mod text;
mod types;
mod validate;

pub use text::*;
pub use types::*;
pub use validate::*;

pub const SCHEMA_VERSION: &str = "0.1.0";

pub fn new_id() -> String {
    uuid::Uuid::new_v4().to_string()
}

pub fn sha256_hex(bytes: &[u8]) -> String {
    use sha2::Digest;
    sha2::Sha256::digest(bytes).iter().map(|b| format!("{b:02x}")).collect()
}

/// Current UTC time in ISO 8601 with second precision.
pub fn now_iso() -> String {
    let format = time::macros::format_description!("[year]-[month]-[day]T[hour]:[minute]:[second]Z");
    time::OffsetDateTime::now_utc().format(&format).unwrap_or_else(|_| "1970-01-01T00:00:00Z".into())
}

pub fn json_schema() -> serde_json::Value {
    serde_json::to_value(schemars::schema_for!(Book)).unwrap_or_default()
}
