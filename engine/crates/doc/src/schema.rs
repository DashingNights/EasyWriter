//! EasyWriter: the engine's stored form of a document (docs/plans/engine/viewport-design.md section 10). The model's JSON
//! carries `"schema": "easywriter.document"` and an integer `"version"` at its root, so the engine checks bytes that arrive
//! without the draft record (clipboard, tests). WordCraft's form at commit 1be606de, which the canvas editor stored before this,
//! has neither and reads as version 0.
//!
//! The rule for a change to the stored form (docs/plans/engine/model.md, 'Schema versions'): a field or variant added, renamed or
//! dropped, or a new meaning for a value an older build already reads (a new character in a run's text), bumps
//! [`SCHEMA_VERSION`] and form.mjs `VERSION` in the same change, with its line in [`Document::upgrade`] and model.md's table.
//! An older build then refuses the newer record with the reason instead of reading it without the new field and dropping it
//! at its next save. One bump per change that lands on word-parity: packages built side by side each add their fields under
//! the version they found, and the merge settles them under one (engine-schema-settle did so for wave B). `#[serde(default)]`
//! for an added field and `alias` for a renamed one let the structs read the older form; a step that needs more runs before
//! the stamp in `upgrade` and raises [`READS_AS_IS_SINCE`]. A field the stored form never writes (`#[serde(skip)]`) needs no
//! bump. test/engine-schema.test.mjs reads the form from these types (scripts/schema-fields.mjs: every type the Document
//! reaches, each field and variant with the serde settings that change what is written) and fails on a change without a
//! bump, the version's `fields.txt` (test/fixtures/engine-models/) and its "N to N+1" line below; a branch whose types
//! changed since it left word-parity needs a version above word-parity's there. A new field still goes into a sample, so
//! the samples' bytes show it read and written.
use super::{Deserialize, Document};

/// The stored form's name at the model's root.
pub const SCHEMA: &str = "easywriter.document";
/// The version this build writes and the newest it reads.
pub const SCHEMA_VERSION: u32 = 37;
/// The oldest version these structs read with serde's defaults and aliases alone, with no step in [`Document::upgrade`] that
/// changes what was read. A part of a document stored apart from its record (the undo history beside it, history_file.rs) is
/// read by the structs without `upgrade`, so it opens from this version up. A step that rewrites the read document raises
/// this to that step's version.
pub const READS_AS_IS_SINCE: u32 = 19;

// The root fields are written from the constants, whatever a document read from older bytes holds: these structs are the
// current version's form, so a save is always that form (`save('engine')` needs no check of its own).
pub(crate) fn write_schema<S: serde::Serializer>(
    _: &str,
    s: S,
) -> std::result::Result<S::Ok, S::Error> {
    s.serialize_str(SCHEMA)
}

pub(crate) fn write_version<S: serde::Serializer>(
    _: &u32,
    s: S,
) -> std::result::Result<S::Ok, S::Error> {
    s.serialize_u32(SCHEMA_VERSION)
}

/// Why a model whose root says `schema` and `version` cannot open in this build. Its save would drop what this build cannot
/// read, so a newer model is refused, as form.mjs `unreadable` refuses a newer record.
fn refusal_of(schema: &str, version: u64) -> Option<String> {
    if !schema.is_empty() && schema != SCHEMA {
        return Some("it was saved in a form this version of EasyWriter does not know".into());
    }
    (version > u64::from(SCHEMA_VERSION)).then(|| "a newer version of EasyWriter saved it".into())
}

/// The reason stored-form `bytes` the structs could not read cannot open, when their root gives one (another kind of model, or
/// a newer version whose fields this build does not know); None leaves the reader's own error.
pub fn refusal(bytes: &[u8]) -> Option<String> {
    #[derive(Deserialize)]
    struct Root {
        #[serde(default)]
        schema: String,
        #[serde(default)]
        version: u64,
    }
    let root: Root = serde_json::from_slice(bytes).ok()?;
    refusal_of(&root.schema, root.version)
}

impl Document {
    /// Brings a document read from the stored form to [`SCHEMA_VERSION`], or the reason it cannot open.
    pub fn upgrade(&mut self) -> std::result::Result<(), String> {
        if let Some(why) = refusal_of(&self.schema, u64::from(self.schema_version)) {
            return Err(why);
        }
        // The steps, oldest first, go here. Every step to 18 only adds fields that read as absent, so none of them needs code.
        // 0 to 1 is a relabel: the same fields, now with the root fields.
        // 1 to 2 adds stable ids and boxes (`ids.rs`, `para::ObjectBox`): the session gives every document it opens its ids
        // (`Ids::fill`), whatever it came from.
        // 2 to 3 adds a revision's suggestion group (`Revision::tag`, docs/plans/engine/stage2b.md decision 4).
        // 3 to 4 adds the document's mail merge (`Settings::mail_merge`, `mail_merge.rs`) and, under the same number while
        // wave B's packages built side by side, picture and pattern fills (`Fill::Picture`, `Fill::Pattern`) and the page's fill
        // effect (`Settings::page_fill`).
        // 4 to 5 (engine-schema-settle) settles the rest of wave B, which builds stamped 4 without knowing it: a picture's outline
        // and effects (`Float::outline`, `Float::fx`, `ShapeEffects`' inner shadow, reflection, bevel and 3-D rotation), the
        // regroup number (`Float::regroup`), a style's aliases and Hide (`Style::aliases`, `Style::hidden_always`), number forms,
        // spacing, stylistic sets, contextual alternates and Fit Text (`CharProps`), the rest of the equation options
        // (`MathProps`), Draw's rule and grid lines (`Settings::page_rule`), form field shading (`Settings::no_form_shading`)
        // and the text wrapping break in a run's text (U+000B, `TEXT_WRAP_BREAK`). Records at 4 load here (what they lack reads
        // as absent), and a build at 4 refuses a record at 5 instead of saving it without these.
        // 5 to 6 (engine-tools-2) adds the drawing grid's origin and every-n lines (`Settings::grid_show`) and a freeform's
        // Edit Points paths, its points with curve handles and point types (`ShapeExtra::edit_paths`, `freeform::EditPath`);
        // under the same number, built side by side, engine-gaps-rest's picture watermark and the watermark's language
        // (`Watermark::picture`, `Watermark::lang`). All read as absent from older records.
        // 6 to 7 (engine-pictures-2) adds a picture's colour and corrections (`Float::adjust`, `adjust::PictureAdjust`), the
        // picture Word 2010's corrections were drawn from (`Float::layer`), the picture Word showed when that is HD Photo
        // (`Float::word_copy`, `adjust::WordCopy`) and an SVG picture's PNG copy (`Float::fallback`). All read as absent from
        // older records, and a build at 6 refuses a record at 7 instead of saving it without them.
        // 7 to 8 (engine-rename) changes no field: the .docx reader's bookkeeping keys in `passthrough` (ew-docx's package.rs)
        // start `easywriter:` instead of `wordcraft:`, and byte_store.rs reads the old ones under the new names, so this step
        // needs no code. A build at 7 refuses a record at 8 instead of missing those keys (and a .docx save's kept parts).
        // 8 to 9 (engine-fixes-2-layout) changes no field: a freeform's Edit Points paths (`freeform::EditPath`,
        // `EditNode`, `NodeKind`) derive their form instead of writing it by hand, so the field list sees them. Serde writes
        // a coordinate from 1e-6 to under 1e-5 or from 1e13 to under 1e16 in the other notation, as the same number, so
        // this step needs no code.
        // 9 to 10 (engine-style-separator) adds `CharProps::spec_vanish` (`w:specVanish`), which on a hidden paragraph mark makes it a
        // style separator. It reads as absent from older records, and a build at 9 refuses a record at 10 instead of saving it
        // without its separators.
        // 10 to 11 (engine-picture-writer) changes no field: a picture's media key and what its bitmap is drawn from have one
        // owner with private fields (`para::Media`, `para::PictureFloat`, flattening the placement `Float`), in the same keys
        // and order, so this step needs no code. The settings and sources are a picture's own now: one a shape, chart or group
        // carried in its `float` (Group took a picture's whole frame) is not read.
        // 11 to 12 (ph-vertical-1) adds two `TextDirection` variants, `rotate90` and `asian270`, and a `TextVert` one, `eaVert`
        // (Word's Vertical in a text box). No field moves: older records cannot hold the new names, and a build at 11 refuses a
        // record at 12 instead of saving it without them. The sample `vertical-11.json` holds all three.
        // 12 to 13 (ph-charts-2) adds `ChartSpec::look`, a chart's look as one JSON object in text (`chart.rs`), written into
        // its chart part as `ew:look`. It reads as absent from older records, where the chart looks as it did.
        // 13 to 14 (engine-container) adds the container block (`Block::Container`, container.rs).
        // 14 to 15 (post-schema) adds the post profile (`Settings::profile`, `post.rs`) and, under the same number, a media
        // object's file (`ObjectBox::file`). Both read as absent from older records, and a build at 14 refuses a record at 15
        // instead of saving it without them.
        // 15 to 16 (ph-smartart-1) adds `SmartArtSpec::rtl` and `SmartArtItem::look`. Both read as absent from older records.
        // 16 to 17 (post-write) adds `Container::indent`, a container's table indent: a list item's child carries its level's,
        // so the post writer can tell it from a block after the list. It reads as absent (zero) from older records.
        // 17 to 18 keys tracked-change records (`Document::revisions` is a map; a list reads as keys 0 up). Serde reads both forms
        // (`review::read_revisions`), so [`READS_AS_IS_SINCE`] stays 0.
        // 18 to 19 adds `TableStyleParts::indent` (`w:tblInd`), and Super's built-in Table Grid is based on
        // Normal Table, which carries Word's own indent and cell margins. A document saved before keeps its tables' padding:
        // `StyleSheet::upgrade_table_styles` gives its two built-in styles, when both are still in the old shape, their new values.
        // That step rewrites what the structs read, so [`READS_AS_IS_SINCE`] is 19.
        if self.schema_version < 19 {
            std::sync::Arc::make_mut(&mut self.styles).upgrade_table_styles();
        }
        // 19 to 20 adds a text box's DrawingML text rules (`TextBody::drawing`), a list level's bullet size
        // (`Level::size_pct`) and the settings' East Asian line break level, outline level styles and size ladder
        // (`Settings::kinsoku`, `level_styles`, `size_ladder`). Each reads as absent from older records, so this step needs no
        // code and [`READS_AS_IS_SINCE`] stays 19.
        // 20 to 21 stores a shape object's look as the one shape model (`InlineObject::Shape::shape`, ew_doc::shape) with
        // an opacity of its own, in place of its `kind`, `fill`, `stroke`, `stroke_width`, `freeform`, `effects` and the look
        // keys of `extra`, and adds `ShapeExtra::text_box`. The object's reader builds the shape from the old keys
        // (`Shape::from_legacy`), so this step needs no code and [`READS_AS_IS_SINCE`] stays 19.
        // 21 to 22 adds a paint layer's bindings (`Layer::bind`, ew_doc::shape::Bind), left out when empty. They read as
        // absent from older records, so this step needs no code and [`READS_AS_IS_SINCE`] stays 19. A document never resolves
        // them and draws the layer's own paint.
        // 22 to 23 adds a paint layer's opacity (`Layer::opacity`, left out at 1), a picture fill's mode and tile scale
        // (`PictureFill::fit` and `scale`, left out at stretched and 1), and the angular and diamond gradients
        // (`GradientKind::Angular` and `Diamond`). The fields read as absent from older records, so this step needs no code
        // and [`READS_AS_IS_SINCE`] stays 19. A build of 22 refuses a record of 23, as it would read a new gradient as an
        // error and a mode, a scale or an opacity as a stretched opaque paint.
        // 23 to 24 adds a text frame's Lock anchor (`TextFrame::anchor_lock`) and the settings' Multiple pages, Sheets per
        // booklet, gutter position and Styles pane options (`Settings::two_on_one`, `book_fold`, `book_fold_sheets`,
        // `gutter_at_top`, `style_pane_filter`, `style_pane_sort`). Each reads as absent from older records, so this step
        // needs no code and [`READS_AS_IS_SINCE`] stays 19.
        // 24 to 25 stores a document's chart as Super's chart model (`Graphic::chart` holds a `ew_doc::chart::Chart`) in
        // place of `ChartSpec`. The graphic's reader maps the old form (`chart/stored.rs`), so this step needs no code and
        // [`READS_AS_IS_SINCE`] stays 19.
        // 25 to 26 adds a table row's tracked insertion and deletion (`RowProps::ins`, `del`) and a cell's tracked insertion,
        // deletion and merge change (`CellProps::ins`, `del`, `merge`, `CellMerge`). Each reads as absent from older records,
        // so this step needs no code and [`READS_AS_IS_SINCE`] stays 19. A build of 25 refuses a record of 26 instead of
        // saving it without them.
        // 26 to 27 adds a drawing's own link (`Float::hyperlink`), read as absent from older records, and gives a kept
        // object's relationship that is not external and whose target starts with `#` the meaning of a place in the document
        // (`EmbeddedRef::is_place`), which no older build wrote. This step needs no code and [`READS_AS_IS_SINCE`] stays 19. A
        // build of 26 refuses a record of 27 instead of saving it without them.
        // 27 to 28 adds a table cell's diagonal borders (`CellProps::diagonal_down`, `diagonal_up`). Each reads as
        // absent from older records, so this step needs no code and [`READS_AS_IS_SINCE`] stays 19. A build of 27
        // refuses a record of 28 instead of saving it without them.
        // 28 to 29 adds the document's hidden spelling and grammar marks (`Settings::hide_spelling_errors`,
        // `hide_grammatical_errors`), read as absent from older records, so this step needs no code and
        // [`READS_AS_IS_SINCE`] stays 19. A build of 28 refuses a record of 29 instead of saving it without them.
        // 29 to 30 adds a SmartArt graphic's style (`SmartArtSpec::style`), the organisation chart layout
        // (`SmartArtLayout::OrgChart`) and an item's assistant flag and branch layout (`SmartArtItem::assistant`, `hang`),
        // each read as absent from older records, so this step needs no code and [`READS_AS_IS_SINCE`] stays 19. A build of
        // 29 refuses a record of 30 instead of saving it without them.
        // 30 to 31 adds a SmartArt item's picture (`SmartArtItem::picture`), Recolor Pictures
        // (`SmartArtSpec::recolor_pictures`), the Picture Grid layout (`SmartArtLayout::PictureGrid`) and a graphic picture's crop
        // and recolour (`GraphicItem::Image`'s `crop`, `recolor`), each read as absent from older records, so this step needs no
        // code and [`READS_AS_IS_SINCE`] stays 19. A build of 30 refuses a record of 31 instead of saving it without them.
        // 31 to 32 adds the picture layouts Alternating Picture Blocks, Snapshot Picture List, Captioned Pictures and Bending
        // Picture Caption (`SmartArtLayout`'s new variants), which no older record names, so this step needs no code and
        // [`READS_AS_IS_SINCE`] stays 19. A build of 31 refuses a record of 32 instead of failing to read a layout it does not
        // know.
        // 32 to 33 adds a drawing's kept 3-D format (`Float::kept_look`: its `a:scene3d`, `a:sp3d` and `a:extLst` as
        // the file wrote them), which no older record holds, so this step needs no code and [`READS_AS_IS_SINCE`] stays
        // 19. A build of 32 refuses a record of 33 instead of reading it without the field and dropping it at its next
        // save.
        // 33 to 34 adds a text box's unwrapped lines (`DrawingText::no_wrap`, Wrap text in shape off), which no older
        // record holds and which reads as absent (wrapped), so this step needs no code and [`READS_AS_IS_SINCE`] stays
        // 19. A build of 33 refuses a record of 34 instead of reading it without the field and wrapping the text at its
        // next save.
        // 34 to 35 adds a run's mention (`CharProps::mention`, the member a comment's "@Ann Lee" names), which no older
        // record holds and which reads as absent, so this step needs no code and [`READS_AS_IS_SINCE`] stays 19. A build
        // of 34 refuses a record of 35 instead of reading it without the field and dropping the mention at its next save.
        // 35 to 36 lets a colour or a font name the theme (`TextColor::Theme`, `Color`, `FontName`) and adds the colour
        // map and the theme fonts' other scripts (`Settings::color_map`, `major_ea` and the rest) and
        // `StyleSheet::theme_named`. An older record holds plain values, which read as fixed colours and faces, and no new
        // field, which reads as absent, so this step needs no code and [`READS_AS_IS_SINCE`] stays 19. A build of 35
        // refuses a record of 36 instead of reading a theme reference it cannot hold.
        // 36 to 37 adds a picture paint's adjustments (`PictureFill::adjust`, left out at none), which no older record
        // holds and which reads as none, so this step needs no code and [`READS_AS_IS_SINCE`] stays 19. A build of 36
        // refuses a record of 37 instead of reading it without the field and dropping it at its next save.
        self.schema = SCHEMA.into();
        self.schema_version = SCHEMA_VERSION;
        Ok(())
    }

    /// The stored form: compact JSON, `serde_json::to_vec`'s bytes.
    pub fn to_json(&self) -> serde_json::Result<Vec<u8>> {
        let mut out = Vec::with_capacity(128);
        self.write_json(&mut out).map(|()| out)
    }

    /// The stored form appended to `out`, as `serde_json::to_writer` writes it.
    pub fn write_json(&self, out: &mut Vec<u8>) -> serde_json::Result<()> {
        serde_json::to_writer(out, self)
    }

    /// The styles, the numbering, the default tab stop, the footnote format and the East Asian line break level as compact JSON:
    /// what the layout cache keys its paragraph environment on.
    pub fn format_json(&self) -> String {
        serde_json::to_string(&(
            &self.styles,
            &self.numbering,
            self.settings.default_tab,
            &self.settings.footnote_format,
            &self.settings.kinsoku,
        ))
        .unwrap_or_default()
    }
}

// The engine's crates write the model's compact JSON through `to_json`, `write_json`, `format_json` and `write_block`. A
// release build compiles a generic into every crate that calls it (rustc shares generics between crates in debug builds only),
// so each crate that called serde_json on the model held its own copy of the model's serialiser (engine-size-2,
// docs/plans/engine/bench.log).

/// A block's stored form appended to `out`, as `serde_json::to_writer` writes it.
pub fn write_block(out: &mut Vec<u8>, b: &super::Block) -> serde_json::Result<()> {
    serde_json::to_writer(out, b)
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn writes_the_root_fields_first_and_reads_wordcrafts_form_as_version_0() {
        let json = serde_json::to_string(&Document::from_text("x")).unwrap();
        assert!(
            json.starts_with(&format!(
                r#"{{"schema":"easywriter.document","version":{SCHEMA_VERSION},"body":"#
            )),
            "{}",
            &json[..80]
        );
        // WordCraft's form at 1be606de: no root fields.
        let mut v: serde_json::Value = serde_json::from_str(&json).unwrap();
        v.as_object_mut()
            .unwrap()
            .retain(|k, _| k != "schema" && k != "version");
        let mut doc: Document = serde_json::from_value(v).unwrap();
        assert_eq!((doc.schema.as_str(), doc.schema_version), ("", 0));
        doc.upgrade().unwrap();
        assert_eq!(doc, Document::from_text("x"));
    }

    #[test]
    fn refuses_a_newer_version_and_another_schema() {
        let mut doc = Document::from_text("x");
        doc.schema_version = SCHEMA_VERSION + 1;
        assert_eq!(
            doc.upgrade().unwrap_err(),
            "a newer version of EasyWriter saved it"
        );
        let mut doc = Document::from_text("x");
        doc.schema = "easywriter.deck".into();
        assert!(doc.upgrade().unwrap_err().contains("does not know"));
        // Bytes the structs cannot read say why when their root does.
        let at = |v: u32| format!(r#"{{"schema":"easywriter.document","version":{v},"body":7}}"#);
        assert_eq!(
            refusal(at(SCHEMA_VERSION + 1).as_bytes()).unwrap(),
            "a newer version of EasyWriter saved it"
        );
        assert_eq!(refusal(at(SCHEMA_VERSION).as_bytes()), None);
        assert_eq!(refusal(b"not json"), None);
    }

    fn record(kind: &str, author: &str) -> String {
        format!(r#"{{"kind":"{kind}","author":"{author}","date":"2026-11-04T00:00:00Z"}}"#)
    }

    /// A document at `version` whose first run names record `ins`, with `revisions` as JSON.
    fn with_records(version: u32, revisions: &str, ins: u32) -> Vec<u8> {
        format!(
            r#"{{"schema":"easywriter.document","version":{version},"body":[{{"kind":"para","text":"ab","runs":[{{"len":2,"props":{{"ins":{ins}}}}}]}}],"revisions":{revisions}}}"#
        )
        .into_bytes()
    }

    fn saved(bytes: &[u8]) -> (Document, serde_json::Value) {
        let mut doc: Document = serde_json::from_slice(bytes).unwrap();
        doc.upgrade().unwrap();
        let out = doc.to_json().unwrap();
        let value = serde_json::from_slice(&out).unwrap();
        assert_eq!(
            doc,
            serde_json::from_slice::<Document>(&out).unwrap(),
            "what it saves reopens equal"
        );
        (doc, value)
    }

    /// 17 to 18 (collab 2.1, "Revisions"): the list the older form wrote reads as keys 0 up, and a save is a map.
    #[test]
    fn version_17_records_read_as_keys_from_0_and_save_as_a_map() {
        let list = format!("[{},{}]", record("insert", "Ann"), record("delete", "Bea"));
        let (doc, value) = saved(&with_records(17, &list, 1));
        assert_eq!(doc.schema_version, SCHEMA_VERSION);
        assert_eq!(value["version"], SCHEMA_VERSION);
        let records = value["revisions"].as_object().expect("a save writes a map");
        assert_eq!(records.keys().collect::<Vec<_>>(), ["0", "1"]);
        assert_eq!(
            (
                records["0"]["author"].as_str(),
                records["1"]["author"].as_str()
            ),
            (Some("Ann"), Some("Bea"))
        );
        assert_eq!(
            value["body"][0]["runs"][0]["props"]["ins"], 1,
            "the run keeps its number, which is now the second record's key"
        );
    }

    /// A map reads as it is, with the keys it has.
    #[test]
    fn a_map_of_records_keeps_its_keys() {
        let map = format!(
            r#"{{"100":{},"205":{}}}"#,
            record("insert", "Ann"),
            record("insert", "Bea")
        );
        let (_, value) = saved(&with_records(SCHEMA_VERSION, &map, 205));
        let records = value["revisions"].as_object().expect("a map");
        assert_eq!(records.keys().collect::<Vec<_>>(), ["100", "205"]);
        assert_eq!(records["205"]["author"], "Bea");
        assert_eq!(value["body"][0]["runs"][0]["props"]["ins"], 205);
    }
}
