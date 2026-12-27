//! EasyWriter document model.
//!
//! A [`Document`] holds the main story (`body`) and secondary stories (`parts`: headers,
//! footers, notes, comments, text boxes). A story is a list of [`Block`]s: paragraphs, tables and
//! containers (quotes, code blocks and boxes); table cells and container regions hold block lists
//! of their own. Blocks are `Arc`-shared, so cloning a document is
//! cheap (undo snapshots, handing a frozen copy to the renderer) and edits copy only what they
//! touch (`Arc::make_mut`).
//!
//! Positions ([`Pos`]) name a story, a [`Path`] to a paragraph and a byte offset in it. Paths
//! compare in document order.
#![deny(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::unimplemented,
    clippy::todo,
    clippy::unreachable
)]

pub mod adjust;
pub mod app;
pub mod bidi;
pub mod binding;
mod blob;
pub use blob::{BlobRef, blob_hex};
mod byte_store;
pub use byte_store::current_key;
pub mod cfb_file;
pub mod cfb_guard;
pub mod chart;
mod cjk_numbers;
pub mod cluster;
pub mod collate;
pub mod connector;
pub mod container;
pub mod control;
pub mod couple;
pub mod edit;
pub mod effects;
pub mod encoding;
pub mod eq;
pub mod fields;
pub mod fill;
pub mod freeform;
pub mod graphic;
pub mod ime_text;
pub mod legacy_form;
pub mod line_dash;
pub mod link;
pub mod locale_number;
pub mod mail_merge;
pub mod math;
pub mod math_edit;
pub mod math_latex;
pub mod math_linear;
pub mod math_symbols;
pub mod numbering;
pub mod numfmt;
pub mod para;
pub mod people;
pub mod post;
pub mod props;
pub mod resolve;
pub mod section;
pub mod shape;
pub mod smart_art;
pub mod story;
pub mod styles;
pub mod symbol_fonts;
pub mod table;
pub mod wordart;
pub mod wrap;

use std::collections::BTreeMap;
use std::sync::Arc;

use serde::{Deserialize, Serialize};

pub use control::{ContentControl, ControlKind, ControlLock, ControlRange, ControlWrap};
pub use fields::FieldRange;
pub use numbering::{ListKind, Numbering};
pub use para::{InlineObject, Paragraph, Run};
pub use props::{
    Align, CharProps, Color, ColorMap, ColorMod, ColorMods, FontName, FontScript, Ink, ModOp,
    ParaProps, Rgb, TextColor, ThemeColor, ThemeFaces, ThemeFont, ThemeScope, ThemeSlot,
};
pub use section::SectionProps;
pub use styles::{Style, StyleKind, StyleSheet};
pub use table::{Cell, Row, Table};

mod review;

pub use review::{
    AUTO_TEXT_GALLERY, BuildingBlock, Comment, QUICK_PARTS_GALLERY, Revision, RevisionKind,
    add_revision_to,
};

mod block;
mod compare;
mod document;
mod error;
mod ids;
mod ids_source;
mod parts;
mod position;
mod schema;
mod settings;
mod tagged;
mod text_walk;

pub use block::{Block, Blocks, BoxBudget, MAX_TEXT_BOX_DEPTH};
pub use compare::para_block;
pub use container::{Container, ContainerRole};
use document::MediaIndex;
pub use error::{DocError, Result};
pub use ids::{Change, Changes, Id, Ids, max_id};
pub use ids_source::{
    COUNTER_BITS, ClientNo, FileNumbers, IdCounter, IdNumber, IdSource, IdSpan, LAST_NUMBER,
    LEASE_CAP, OVERDRAFT_TOP, ObjId, REFILL_BELOW,
};
pub use parts::{
    DrawingText, MAX_LINKED_BOXES, MAX_TEXT_BOX_INSET, NoteSeparators, Part, PartKind, PermRange,
    TEXT_BOX_INSET, TextBody, TextColumns, free_id,
};
pub use position::{Path, Pos, StoryRef};
pub use schema::{READS_AS_IS_SINCE, SCHEMA, SCHEMA_VERSION, refusal, write_block};
pub use settings::{
    COMPAT_MODE_CURRENT, CoreProps, CustomProp, DEFAULT_GRID, DEFAULT_HYPHENATION_ZONE, GridShow,
    Kinsoku, LEGACY_COMPAT_MODE, MultiplePages, PagePicture, PageRule, Settings, SizeLadder,
    Source, THEME_COLORS, Watermark, WatermarkPicture, Zoom, ZoomFit,
};
pub use text_walk::count_words;
pub(crate) use text_walk::{PARA_WALK_DEPTH, walk_between};

/// A document.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Document {
    /// EasyWriter: the stored form's name and version at the model's root (`schema.rs`). A model read from WordCraft's form has
    /// neither (empty and 0) until [`Document::upgrade`]; a save always writes the current ones.
    #[serde(default, serialize_with = "schema::write_schema")]
    pub schema: String,
    #[serde(default, rename = "version", serialize_with = "schema::write_version")]
    pub schema_version: u32,
    pub body: Blocks,
    /// Properties of the last section (OOXML's body-level `w:sectPr`).
    pub last_section: SectionProps,
    pub parts: BTreeMap<u32, Part>,
    /// Shared like the blocks (EasyWriter, engine-edit-cost): an undo step's copy of the document shares them, and a command
    /// that changes them copies them first ([`Document::styles_mut`], [`Document::numbering_mut`]).
    pub styles: Arc<StyleSheet>,
    pub numbering: Arc<Numbering>,
    pub comments: BTreeMap<u32, Comment>,
    /// Tracked-change records by key. `CharProps::ins` and `del`, `PropChange::rev` and `NumChange::rev` name a key. Keyed like
    /// `comments`, so two people adding records at once never share one (collab design 2.1, "Revisions").
    #[serde(deserialize_with = "review::read_revisions")]
    pub revisions: BTreeMap<u32, Revision>,
    pub settings: Settings,
    pub core: CoreProps,
    /// Bibliography sources (References › Manage Sources).
    pub sources: Vec<Source>,
    /// Custom document properties, in file order.
    pub custom_props: Vec<CustomProp>,
    /// The document's own footnote separators and continuation notice.
    #[serde(skip_serializing_if = "NoteSeparators::is_empty")]
    pub footnote_separators: NoteSeparators,
    /// The document's own endnote separators and continuation notice.
    #[serde(skip_serializing_if = "NoteSeparators::is_empty")]
    pub endnote_separators: NoteSeparators,
    /// Embedded media (images) by key. Native JSON writes each as base64 (`byte_store.rs`).
    #[serde(skip_serializing_if = "BTreeMap::is_empty", with = "byte_store")]
    pub media: BTreeMap<String, Arc<Vec<u8>>>,
    /// Source-format parts we keep verbatim for round-trip (e.g. custom XML), by part name.
    #[serde(skip_serializing_if = "BTreeMap::is_empty", with = "byte_store")]
    pub passthrough: BTreeMap<String, Arc<Vec<u8>>>,
    /// The document's own building blocks (its glossary document), in file order.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub glossary: Vec<BuildingBlock>,
    /// Lookup cache for [`Document::add_media`]; not part of the document (never saved, ignored
    /// by `==`).
    #[serde(skip)]
    media_index: MediaIndex,
    /// Live co-editing: the ids this copy makes new things with (collab design 2.1). Shared by every copy of the document;
    /// not part of it (never saved, ignored by `==`).
    #[serde(skip)]
    id_source: IdSource,
}

impl Document {
    /// Replaces every theme colour and font the document holds (in its page fill, styles and defaults, table style
    /// parts, list levels, and every paragraph mark, run and object of each story) by what it is under its own
    /// settings' theme; whether any was found.
    pub fn fix_theme(&mut self) -> bool {
        let mut page_fill = self.settings.page_fill.take();
        let scope = self.settings.theme_scope();
        let mut changed = page_fill.as_mut().is_some_and(|f| f.fix(scope));
        let styles = Arc::make_mut(&mut self.styles);
        changed |= styles.default_chr.fix(scope);
        for s in &mut styles.styles {
            changed |= s.chr.fix(scope);
            if let Some(t) = &mut s.table {
                changed |= t.fix_theme(scope);
            }
        }
        let numbering = Arc::make_mut(&mut self.numbering);
        let levels = numbering.abstracts.iter_mut().flat_map(|a| &mut a.levels);
        let overrides = numbering
            .nums
            .iter_mut()
            .flat_map(|n| n.level_overrides.iter_mut().map(|(_, l)| l));
        for l in levels.chain(overrides) {
            changed |= l.chr.fix(scope);
        }
        let separators = [&mut self.footnote_separators, &mut self.endnote_separators]
            .into_iter()
            .flat_map(|s| {
                [
                    &mut s.separator,
                    &mut s.continuation_separator,
                    &mut s.continuation_notice,
                ]
            })
            .flatten();
        let stories = std::iter::once(&mut self.body)
            .chain(self.parts.values_mut().map(|p| &mut p.blocks))
            .chain(self.glossary.iter_mut().map(|g| &mut g.blocks))
            .chain(separators);
        for b in stories.flatten() {
            edit::each_para_mut(Arc::make_mut(b), 0, &mut |p| {
                changed |= p.mark.fix(scope);
                for r in &mut p.runs {
                    changed |= r.props.fix(scope);
                }
                for o in &mut p.objects {
                    changed |= o.fix_theme(scope);
                }
            });
        }
        self.settings.page_fill = page_fill;
        changed
    }
}

#[cfg(test)]
mod test_log;
#[cfg(test)]
mod tests;
