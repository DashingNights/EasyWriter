//! ew-doc-layout's integration tests, one binary (docs/pipeline/worker-rules.md). tests/fixture_pages.rs stays its own.

#[cfg(feature = "super-fixtures")]
mod complex_lists;
mod fonts;
mod load_order;
mod parity_page;
#[cfg(feature = "super-fixtures")]
mod parity_text;
mod pinned_fonts;
#[cfg(feature = "super-fixtures")]
mod table_cell_margins;
#[cfg(feature = "super-fixtures")]
mod word_ref;
