use super::{Deserialize, Rgb, Serialize, math, section, styles};
use crate::props::{ColorMap, ThemeFaces, ThemeScope};

/// A bibliography source.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
#[serde(default, rename_all = "camelCase")]
pub struct Source {
    /// Unique tag cited by CITATION fields.
    pub tag: String,
    /// book, bookSection, article (journal), periodical, conference, report, website, film, other
    pub kind: String,
    /// "Last, First; Last, First"
    pub author: String,
    pub title: String,
    pub year: String,
    pub publisher: String,
    pub city: String,
    pub journal: String,
    pub volume: String,
    pub pages: String,
    pub url: String,
    /// More bibliography fields (Create Source › Show All Bibliography Fields).
    pub editor: String,
    pub edition: String,
    pub issue: String,
    pub month: String,
    pub day: String,
    /// Date accessed (websites).
    pub accessed: String,
    pub doi: String,
}

/// A custom document property (File › Info › Properties › Custom). Citation managers keep
/// their per-document preferences here (Zotero: `ZOTERO_PREF_1`, `ZOTERO_PREF_2`…).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(default, rename_all = "camelCase")]
pub struct CustomProp {
    pub name: String,
    /// OOXML variant type: `lpwstr`, `i4`, `r8`, `bool`, `filetime`…, or `raw` when `value` is
    /// the property's XML content kept verbatim (vectors, blobs).
    pub kind: String,
    pub value: String,
}

/// Document properties (File › Info).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
#[serde(default, rename_all = "camelCase")]
pub struct CoreProps {
    pub title: String,
    pub subject: String,
    pub creator: String,
    pub keywords: String,
    pub description: String,
    pub category: String,
    pub last_modified_by: String,
    pub created: String,
    pub modified: String,
    pub revision: u32,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Settings {
    pub track_changes: bool,
    /// Record a tracked cut and paste of a sentence or paragraph as a move (Track moves); off
    /// when the file has `w:doNotTrackMoves` (ECMA-376 §17.15.1.29), and then it is an
    /// ordinary deletion and insertion.
    pub track_moves: bool,
    /// Default tab stop interval, points.
    pub default_tab: f32,
    pub even_odd_headers: bool,
    pub mirror_margins: bool,
    /// 2 pages per sheet (`w:printTwoOnOne`): each sheet holds two of the section's pages.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub two_on_one: bool,
    /// Book fold (`w:bookFoldPrinting`): the pages print as a booklet folded down the middle of each sheet.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub book_fold: bool,
    /// Sheets per booklet (`w:bookFoldPrintingSheets`): the pages a booklet holds, 0 for all of them.
    #[serde(skip_serializing_if = "is_zero")]
    pub book_fold_sheets: u32,
    /// Gutter position Top (`w:gutterAtTop`), which only Normal reads ([`Settings::gutter_down`]).
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub gutter_at_top: bool,
    /// Hide spelling errors in this document (`w:hideSpellingErrors`): the layout draws no spelling squiggles in this document;
    /// a spelling check still finds the errors.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub hide_spelling_errors: bool,
    /// Hide grammar errors in this document (`w:hideGrammaticalErrors`): the layout draws no grammar squiggles in this document;
    /// a grammar check still finds the errors.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub hide_grammatical_errors: bool,
    /// Style Pane Options' filter (`w:stylePaneFormatFilter`): Word's 16-bit set of what the Styles pane lists.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub style_pane_filter: Option<u16>,
    /// Style Pane Options' sort (`w:stylePaneSortMethod`'s `w:val`, as the file wrote it).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub style_pane_sort: Option<String>,
    pub auto_hyphenation: bool,
    /// Hyphenation zone (`w:hyphenationZone`), points: a line is hyphenated only when breaking
    /// it at a word boundary would leave more than this empty at its end.
    pub hyphenation_zone: f32,
    /// Words in capitals may be hyphenated (`w:doNotHyphenateCaps` turns it off).
    pub hyphenate_caps: bool,
    /// Most consecutive lines that may end with a hyphen (`w:consecutiveHyphenLimit`); 0 = no limit.
    pub consecutive_hyphen_limit: u32,
    pub page_color: Option<Rgb>,
    /// Picture or texture page background (Design › Page Color › Fill Effects), drawn over the colour.
    pub page_picture: Option<PagePicture>,
    /// EasyWriter engine-gaps-shapes: a gradient or pattern page background (Fill Effects' Gradient and Pattern tabs),
    /// drawn over the colour; a picture or texture one is [`Self::page_picture`].
    #[serde(skip_serializing_if = "Option::is_none")]
    pub page_fill: Option<crate::fill::Fill>,
    pub watermark: Option<Watermark>,
    /// Theme fonts (major = headings, minor = body).
    pub major_font: String,
    pub minor_font: String,
    /// Theme colours: dk1 lt1 dk2 lt2 accent1..6 hlink folHlink.
    pub theme_colors: Vec<Rgb>,
    pub theme_name: String,
    /// The theme colour each of bg1, tx1, bg2, tx2, the accents and the links stands for (`w:clrSchemeMapping`).
    #[serde(skip_serializing_if = "ColorMap::is_default")]
    pub color_map: ColorMap,
    /// The theme fonts' East Asian and complex script faces; empty for none.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub major_ea: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub major_cs: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub minor_ea: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub minor_cs: String,
    pub footnote_format: section::NumFormat,
    pub endnote_format: section::NumFormat,
    /// The document's footnote and endnote placement, start and restart (`w:footnotePr` /
    /// `w:endnotePr` in the settings); sections may override them.
    #[serde(skip_serializing_if = "section::NoteProps::is_empty")]
    pub footnote_pr: section::NoteProps,
    #[serde(skip_serializing_if = "section::NoteProps::is_empty")]
    pub endnote_pr: section::NoteProps,
    /// Restrict Editing, when enforced: `readOnly`, `comments`, `trackedChanges`, `forms`, or
    /// `none` when only formatting is restricted (`w:documentProtection w:edit`).
    pub protection: Option<String>,
    /// Restrict Editing limits formatting to the styles that aren't locked, and forbids direct
    /// formatting (`w:formatting="1"`).
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub protect_formatting: bool,
    /// The protection password's hash, as the file's `w:documentProtection` attributes
    /// (`w:algorithmName`, `w:hashValue`, `w:saltValue`, `w:spinCount`, or the older
    /// `w:cryptAlgorithmSid`, `w:hash`, `w:salt`…). Empty: no password.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub protect_hash: Vec<(String, String)>,
    /// Word compatibility mode the document is laid out in (`compatibilityMode`): 15 for Word
    /// 2013 and later, which places a table's border at the margin rather than its text and lets
    /// justified lines shrink their spaces to fit more text.
    pub compat_mode: u32,
    /// Fonts the document's font table classes as roman (serif, `w:family w:val="roman"`): Word
    /// draws one that isn't installed in a serif face.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub roman_fonts: Vec<String>,
    /// `w:doNotUseHTMLParagraphAutoSpacing`: the space between two paragraphs is the first's space
    /// after plus the second's space before, not the larger of the two.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub sum_paragraph_spacing: bool,
    /// `w:doNotExpandShiftReturn`: a justified line that ends in a manual line break keeps its
    /// natural spacing; by default Word stretches it to the margin like a wrapped line.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub do_not_expand_shift_return: bool,
    /// Keep contextual paragraph spacing inside legacy table cells (`allowSpaceOfSameStyleInTable`).
    /// Word ignores the layout override in compatibility mode 15, but the flag still round-trips.
    pub allow_space_of_same_style_in_table: bool,
    /// Drawing grid spacing in points, across and down (View › Gridlines); ECMA-376's default is 1/8 inch.
    pub grid_h: f32,
    pub grid_v: f32,
    /// EasyWriter engine-tools-2: the drawing grid's origin and the lines it shows (Grid and Guides); `None` is Word's
    /// default, from the margins with every line shown.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub grid_show: Option<GridShow>,
    /// Equation options (`m:mathPr`), when the document has them.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub math: Option<math::MathProps>,
    /// Citation and bibliography style (References › Style) by name, when the document
    /// records one (OOXML's `b:Sources/@StyleName`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bib_style: Option<String>,
    /// The template the document is attached to (Tools › Templates and Add-ins): the target of
    /// `w:attachedTemplate`'s relationship, a path or `file:` URL as the file gives it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub attached_template: Option<String>,
    /// Update the document's styles from the attached template when it is opened (`w:linkStyles`).
    pub link_styles: bool,
    /// The zoom the document was saved at (`w:zoom`), restored when it is opened; `None` for 100%
    /// without a fit mode.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub zoom: Option<Zoom>,
    /// Remove personal information when saving (`w:removePersonalInformation`, ECMA-376
    /// §17.15.1.70): the saved file names comment and revision authors "Author" and leaves out
    /// the document's creator and last-modified-by. The open document keeps its real values.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub remove_personal_info: bool,
    /// Remove date and time from annotations when saving (`w:removeDateAndTime`, §17.15.1.69):
    /// comments and tracked changes are saved without `w:date`.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub remove_date_time: bool,
    /// The mail merge this document is the main document of (`w:mailMerge`), with its recipient list (`mail_merge.rs`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mail_merge: Option<crate::mail_merge::MailMerge>,
    /// Draw › Format Background's rule or grid lines (EasyWriter's own, kept in the engine's form; the .docx keeps none, as the
    /// DOM editor's draft does).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub page_rule: Option<PageRule>,
    /// Legacy form fields drawn without their grey shading (`w:doNotShadeFormData`, Developer › Legacy Tools › Form Field
    /// Shading off).
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub no_form_shading: bool,
    /// EasyWriter post-schema: the document's editing profile (docs/plans/engine/stage3-forum.md section 2): `"post"` for a
    /// forum post ([`crate::post::PROFILE`]), `None` for a document. A post opens in web view, allows only its profile's blocks
    /// and marks, and is the only kind the post commands serve. Not in Word's file, which has no such notion.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub profile: Option<String>,
    /// Which breaks between two East Asian characters the layout allows, in every story.
    #[serde(skip_serializing_if = "Kinsoku::is_unicode")]
    pub kinsoku: Kinsoku,
    /// Paragraph styles that are outline levels, first to last. Empty: none, and no level rule runs.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub level_styles: Vec<String>,
    /// The sizes Grow Font and Shrink Font step through.
    #[serde(skip_serializing_if = "SizeLadder::is_word")]
    pub size_ladder: SizeLadder,
}

/// The East Asian line break level of a document: which of the breaks between two East Asian characters stand.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Kinsoku {
    /// Unicode's line breaks less the two built-in lists: what a document draws.
    #[default]
    Unicode,
    /// A break between any two East Asian characters, but before a character of the standard no-start list or after one
    /// of the no-end list.
    Standard,
    /// As `Standard`, and no line starts with a small kana or a prolonged sound mark either.
    Strict,
    /// As `Standard` with the file's own two lists: the characters no line starts with, and those no line ends with.
    Custom { no_start: String, no_end: String },
}

impl Kinsoku {
    /// Whether this is the default, Unicode's breaks.
    pub fn is_unicode(&self) -> bool {
        *self == Kinsoku::Unicode
    }
}

/// The sizes Grow Font and Shrink Font step through.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum SizeLadder {
    #[default]
    Word,
    PowerPoint,
}

impl SizeLadder {
    /// Whether this is the default, Word's sizes.
    pub fn is_word(&self) -> bool {
        *self == SizeLadder::Word
    }

    /// PowerPoint's Font Size list (PowerPoint for Microsoft 365's size box). super-core keeps the same list for the app; the
    /// engine does not depend on it, so each has a copy and app/core's test holds them to each other.
    pub const POWERPOINT_SIZES: [f64; 24] = [
        8., 9., 10., 10.5, 11., 12., 14., 16., 18., 20., 24., 28., 32., 36., 40., 44., 48., 54.,
        60., 66., 72., 80., 88., 96.,
    ];

    /// The largest size PowerPoint takes, in points.
    const POWERPOINT_MAX: f64 = 4000.0;

    /// PowerPoint's Increase Font Size: below 8, the next whole point (7.5 gives 8); from 8 below 96, the first value in
    /// [`SizeLadder::POWERPOINT_SIZES`] above it; from 96, the size times 1.2 rounded to a whole point, at most 4000 (96, 115,
    /// 138, 166, 199, ...; 3500 gives 4000). None at 4000.
    pub fn powerpoint_up(size: f64) -> Option<f64> {
        if size < 8.0 {
            Some(size.floor() + 1.0)
        } else if size < 96.0 {
            Self::POWERPOINT_SIZES
                .iter()
                .copied()
                .find(|value| *value > size)
        } else if size < Self::POWERPOINT_MAX {
            Some((size * 1.2).round().min(Self::POWERPOINT_MAX))
        } else {
            None
        }
    }

    /// PowerPoint's Decrease Font Size: above 96, the size divided by 1.2 rounded, but never below 96 (120 gives 100, 115 and
    /// 100 give 96); above 8 up to 96, the last value in [`SizeLadder::POWERPOINT_SIZES`] below it; from 8 down, the previous
    /// whole point, at least 1 (8 gives 7). None at 1.
    pub fn powerpoint_down(size: f64) -> Option<f64> {
        if size > 96.0 {
            Some((size / 1.2).round().max(96.0))
        } else if size > 8.0 {
            Self::POWERPOINT_SIZES
                .iter()
                .rev()
                .copied()
                .find(|value| *value < size)
        } else if size > 1.0 {
            Some((size.ceil() - 1.0).max(1.0))
        } else {
            None
        }
    }
}

fn is_zero(v: &u32) -> bool {
    *v == 0
}

/// Page Setup's Multiple pages: one value over the settings [`Settings::mirror_margins`], [`Settings::two_on_one`] and
/// [`Settings::book_fold`]. Commands name it `normal`, `mirror`, `twoOnOne` or `bookFold`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum MultiplePages {
    Normal,
    Mirror,
    TwoOnOne,
    BookFold,
}

impl Settings {
    /// The document's theme: its colours, colour map and font faces.
    pub fn theme_scope(&self) -> ThemeScope<'_> {
        ThemeScope {
            colors: &self.theme_colors,
            map: &self.color_map,
            major: ThemeFaces {
                latin: &self.major_font,
                ea: &self.major_ea,
                cs: &self.major_cs,
            },
            minor: ThemeFaces {
                latin: &self.minor_font,
                ea: &self.minor_ea,
                cs: &self.minor_cs,
            },
        }
    }
    /// The longest Styles pane sort value kept ([`Settings::style_pane_sort`]), in characters; Word writes four digits.
    pub const MAX_STYLE_PANE_SORT: usize = 16;

    /// The Multiple pages in force: of several flags on, Mirror margins, then 2 pages per sheet, then Book fold, as Word
    /// reads them.
    pub fn multiple_pages(&self) -> MultiplePages {
        if self.mirror_margins {
            MultiplePages::Mirror
        } else if self.two_on_one {
            MultiplePages::TwoOnOne
        } else if self.book_fold {
            MultiplePages::BookFold
        } else {
            MultiplePages::Normal
        }
    }

    /// Sets the one flag `pages` names and clears the other two; Sheets per booklet and the gutter position stay.
    pub fn set_multiple_pages(&mut self, pages: MultiplePages) {
        self.mirror_margins = pages == MultiplePages::Mirror;
        self.two_on_one = pages == MultiplePages::TwoOnOne;
        self.book_fold = pages == MultiplePages::BookFold;
    }

    /// Whether each sheet holds two pages (2 pages per sheet or Book fold), whose margins swap between the two.
    pub fn two_up(&self) -> bool {
        matches!(
            self.multiple_pages(),
            MultiplePages::TwoOnOne | MultiplePages::BookFold
        )
    }

    /// Whether a section's gutter counts in its height (true) or its width: `landscape` is the section's orientation and
    /// `first_landscape` the first section's. Under Normal the gutter is at the top when [`Settings::gutter_at_top`] is on
    /// and the section turns as the first one does; under two-up a portrait sheet's pages meet top to bottom.
    pub fn gutter_down(&self, landscape: bool, first_landscape: bool) -> bool {
        match self.multiple_pages() {
            MultiplePages::Normal => self.gutter_at_top && landscape == first_landscape,
            MultiplePages::Mirror => false,
            MultiplePages::TwoOnOne | MultiplePages::BookFold => !landscape,
        }
    }

    /// The place of paragraph style `style` in [`Settings::level_styles`]: the outline level a paragraph of that style is at.
    /// None for no style or one that is not a level style, and always in a document that lists none.
    pub fn level_of(&self, style: Option<&str>) -> Option<usize> {
        let style = style?;
        self.level_styles.iter().position(|s| s == style)
    }
}

/// Rule or grid lines on the page (Draw › Format Background): `kind` one of [`PageRule::KINDS`], or empty with only Apply to Full
/// Page chosen (Word keeps that choice for the next kind).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct PageRule {
    pub kind: String,
    /// Across the whole page; else inside the margins.
    pub full: bool,
}

impl PageRule {
    /// The kinds and their spacing in millimetres (the DOM editor's page-background/model.mjs RULES: Word's are unverified).
    pub const KINDS: [(&'static str, f32); 8] = [
        ("narrowRuled", 6.35),
        ("collegeRuled", 7.1),
        ("standardRuled", 8.0),
        ("wideRuled", 8.7),
        ("smallGrid", 3.2),
        ("mediumGrid", 6.4),
        ("largeGrid", 12.7),
        ("veryLargeGrid", 25.4),
    ];
    /// The line colour, a light blue like ruled paper (the DOM editor's RULE_COLOR).
    pub const COLOR: Rgb = Rgb(0xa9, 0xc4, 0xe2);

    /// The distance between lines in points, or None without a kind.
    pub fn spacing(&self) -> Option<f32> {
        Self::KINDS
            .iter()
            .find(|(k, _)| *k == self.kind)
            .map(|(_, mm)| mm * 72.0 / 25.4)
    }

    /// Lines both ways.
    pub fn grid(&self) -> bool {
        self.kind.ends_with("Grid")
    }
}

/// A saved zoom: a percentage, or a fit mode (the percentage it last came to).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Zoom {
    /// 10–500.
    pub percent: u32,
    pub fit: Option<ZoomFit>,
}

/// View › Zoom's fit modes a document can be saved in.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ZoomFit {
    OnePage,
    PageWidth,
    TextWidth,
}

/// Word's compatibility mode for documents that don't state one.
pub const LEGACY_COMPAT_MODE: u32 = 12;

/// The compatibility mode of documents created by Word 2013 and later, and by EasyWriter.
pub const COMPAT_MODE_CURRENT: u32 = 15;

/// Word's hyphenation zone when a document doesn't set one (0.25"), points.
pub const DEFAULT_HYPHENATION_ZONE: f32 = 18.0;

/// ECMA-376 §17.15.1.44/45: 180 twentieths of a point when a document doesn't say.
pub const DEFAULT_GRID: f32 = 9.0;

/// The drawing grid's origin and which of its lines show (Grid and Guides): `w:doNotUseMarginsForDrawingGridOrigin`,
/// `w:drawingGridHorizontalOrigin` and `w:drawingGridVerticalOrigin`, `w:displayHorizontalDrawingGridEvery` and
/// `w:displayVerticalDrawingGridEvery`.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct GridShow {
    /// The grid starts at the margins rather than at (`x`, `y`).
    pub use_margins: bool,
    /// The origin, points from the page's corner.
    pub x: f32,
    pub y: f32,
    /// Every how many grid spacings a horizontal line shows (0: none), and a vertical line.
    pub every_h: u32,
    pub every_v: u32,
}

impl Default for GridShow {
    fn default() -> Self {
        GridShow {
            use_margins: true,
            x: 72.0,
            y: 72.0,
            every_h: 1,
            every_v: 1,
        }
    }
}

/// A picture fill for the page background (`v:background/v:fill` with an image).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct PagePicture {
    /// Key into [`Document::media`].
    pub media: String,
    /// `v:fill/@type` (`tile`, `frame`, `tile`...); tiled when `tile`, stretched to the page otherwise.
    pub fill_type: String,
    /// `o:title` of the fill (texture name), kept for round trip.
    pub title: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Watermark {
    pub text: String,
    pub font: String,
    pub color: Rgb,
    pub diagonal: bool,
    pub semitransparent: bool,
    /// The shape's box (its `style` width and height, points), which the text is stretched to
    /// fill (`v:textpath fitshape`); `None`: the box Word's Design › Watermark gives
    /// ([`Watermark::frame`]).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub size: Option<[f32; 2]>,
    /// EasyWriter engine-gaps-rest: a picture watermark (Design › Watermark › Picture watermark), drawn in place of the text.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub picture: Option<WatermarkPicture>,
    /// EasyWriter engine-gaps-rest: the text's language (the dialog's Language, which picks Word's list of texts), written as
    /// the watermark run's `w:lang`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub lang: Option<String>,
}

/// EasyWriter engine-gaps-rest: a picture watermark, as Word writes it (a `v:shape` named `WordPictureWatermark...` with a
/// `v:imagedata` in every header, centred on the margins behind the text).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct WatermarkPicture {
    /// Key into [`Document::media`](crate::Document::media).
    pub media: String,
    /// The box it is drawn in, points.
    pub size: [f32; 2],
    /// Washout: Word's `gain="19661f" blacklevel="22938f"`, the picture faded.
    pub washout: bool,
    /// The dialog's Scale, percent of the picture's own size; `None`: Auto (fitted to the margins). Not in Word's file, which
    /// keeps only the box.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub scale: Option<f32>,
}

impl Default for WatermarkPicture {
    fn default() -> Self {
        WatermarkPicture {
            media: String::new(),
            size: [0.0, 0.0],
            washout: true,
            scale: None,
        }
    }
}

impl Default for Watermark {
    fn default() -> Self {
        Watermark {
            text: "DRAFT".into(),
            font: styles::BODY_FONT.into(),
            color: Rgb(0xc0, 0xc0, 0xc0),
            diagonal: true,
            semitransparent: true,
            size: None,
            picture: None,
            lang: None,
        }
    }
}

impl Watermark {
    /// The box the text fills on a page `page_w` × `page_h` (points): its own size, else half the
    /// page diagonal across (half the page width when not diagonal), as high as the text's length
    /// makes it. Centred on the margins and, when diagonal, turned 45° counterclockwise (Word's
    /// `rotation:315`).
    pub fn frame(&self, page_w: f32, page_h: f32) -> [f32; 2] {
        if let Some([w, h]) = self
            .size
            .filter(|[w, h]| w.is_finite() && h.is_finite() && *w > 0.0 && *h > 0.0)
        {
            return [w.min(4000.0), h.min(4000.0)];
        }
        let (pw, ph) = (
            ew_geom::finite(page_w).clamp(72.0, 4000.0),
            ew_geom::finite(page_h).clamp(72.0, 4000.0),
        );
        let across = if self.diagonal {
            (pw * pw + ph * ph).sqrt()
        } else {
            pw
        };
        let width = (across * 0.5).clamp(36.0, 2000.0);
        let chars = self.text.chars().take(200).count().max(1) as f32;
        [width, (width / (0.55 * chars)).clamp(12.0, 400.0)]
    }
}

/// Our default theme colours.
pub const THEME_COLORS: [Rgb; 12] = [
    Rgb(0x00, 0x00, 0x00),
    Rgb(0xff, 0xff, 0xff),
    Rgb(0x0e, 0x28, 0x41),
    Rgb(0xe8, 0xe8, 0xe8),
    Rgb(0x15, 0x60, 0x82),
    Rgb(0xe9, 0x71, 0x32),
    Rgb(0x19, 0x6b, 0x24),
    Rgb(0x0f, 0x9e, 0xd5),
    Rgb(0xa0, 0x2b, 0x93),
    Rgb(0x4e, 0xa7, 0x2e),
    Rgb(0x46, 0x78, 0x86),
    Rgb(0x96, 0x60, 0x7d),
];

impl Default for Settings {
    fn default() -> Self {
        Settings {
            track_changes: false,
            track_moves: true,
            default_tab: 36.0,
            even_odd_headers: false,
            mirror_margins: false,
            two_on_one: false,
            book_fold: false,
            book_fold_sheets: 0,
            gutter_at_top: false,
            hide_spelling_errors: false,
            hide_grammatical_errors: false,
            style_pane_filter: None,
            style_pane_sort: None,
            auto_hyphenation: false,
            hyphenation_zone: DEFAULT_HYPHENATION_ZONE,
            hyphenate_caps: true,
            consecutive_hyphen_limit: 0,
            page_color: None,
            page_picture: None,
            page_fill: None,
            watermark: None,
            major_font: styles::HEADING_FONT.into(),
            minor_font: styles::BODY_FONT.into(),
            theme_colors: THEME_COLORS.to_vec(),
            theme_name: "Craft".into(),
            color_map: ColorMap::DEFAULT,
            major_ea: String::new(),
            major_cs: String::new(),
            minor_ea: String::new(),
            minor_cs: String::new(),
            footnote_format: section::NumFormat::Decimal,
            endnote_format: section::NumFormat::LowerRoman,
            footnote_pr: section::NoteProps::default(),
            endnote_pr: section::NoteProps::default(),
            protection: None,
            protect_formatting: false,
            protect_hash: Vec::new(),
            compat_mode: COMPAT_MODE_CURRENT,
            roman_fonts: Vec::new(),
            sum_paragraph_spacing: false,
            do_not_expand_shift_return: false,
            allow_space_of_same_style_in_table: false,
            grid_h: DEFAULT_GRID,
            grid_v: DEFAULT_GRID,
            grid_show: None,
            math: None,
            bib_style: None,
            attached_template: None,
            link_styles: false,
            zoom: None,
            remove_personal_info: false,
            remove_date_time: false,
            mail_merge: None,
            page_rule: None,
            no_form_shading: false,
            profile: None,
            kinsoku: Kinsoku::Unicode,
            level_styles: Vec::new(),
            size_ladder: SizeLadder::Word,
        }
    }
}
