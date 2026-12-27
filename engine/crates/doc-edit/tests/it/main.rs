#[cfg(feature = "super-fixtures")]
mod citation_switches;
mod comment_ids;
mod date_fields;
// They use ew-doc-edit only.
#[cfg(feature = "super-fixtures")]
mod edit_path;
#[cfg(feature = "super-fixtures")]
mod find_more;
#[cfg(feature = "super-fixtures")]
mod incremental;
mod kept_content;
#[cfg(feature = "super-fixtures")]
mod level_styles;
mod live_changes;
mod macro_packages;
#[cfg(not(target_arch = "wasm32"))]
mod odt_sections;
#[cfg(feature = "super-fixtures")]
mod open;
mod page_names;
mod print_preview;
mod recovery_format;
mod refusal_texts;
#[cfg(not(target_arch = "wasm32"))]
mod rtf_sections;
#[cfg(not(target_arch = "wasm32"))]
mod safe_save;
#[path = "../../src/session/settle_bound.rs"]
mod settle_bound;
mod three_column_headers;

// For settle_bound.rs, which names it `super::Session` as the lib's copy does.
use ew_doc_edit::Session;
