//! Inti Cortex: format Markdown, indeks SQLite, pencarian, dan Inbox.
//!
//! Markdown adalah sumber data. SQLite hanya indeks yang bisa dibangun ulang
//! dengan [`Vault::reindex`].

mod error;
mod markdown;
mod model;
mod vault;

pub use error::Error;
pub use markdown::{
    format_document, format_inbox_item, is_valid_id, normalize_single_line, parse_document,
    parse_inbox_item, slugify, validate_id, MAX_DOC_BYTES, MAX_ID_LEN,
};
pub use model::{
    Config, DocType, Document, DocumentSummary, InboxItem, InboxListing, InitInfo, NewDocument,
    PairOutcome, ReindexReport, SearchHit, SkippedFile,
};
pub use vault::{
    init, load_config, pair_extension, validate_extension_id, Vault, DEFAULT_PORT, HOME_ENV,
    SEARCH_LIMIT,
};

use std::path::PathBuf;

/// Direktori vault default: `$CORTEX_HOME` jika diset, selain itu `~/.cortex`.
pub fn default_root() -> Result<PathBuf, Error> {
    if let Some(value) = std::env::var_os(HOME_ENV) {
        if !value.is_empty() {
            return Ok(PathBuf::from(value));
        }
    }
    let home = dirs::home_dir().ok_or(Error::HomeDirNotFound)?;
    Ok(home.join(".cortex"))
}
