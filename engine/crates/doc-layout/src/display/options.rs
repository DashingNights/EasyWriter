use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;

use ew_geom::Spin;

use super::page::MOVE_COLOR;
use super::{Document, Draw, Placed, Rgb, StoryRef};

/// Formatting marks shown even while Show/Hide ¶ is off (File › Options › Display, "Always show
/// these formatting marks"). Show/Hide ¶ on shows them all.
#[derive(
    Clone, Copy, Debug, Default, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize,
)]
#[serde(default, rename_all = "camelCase")]
pub struct FormattingMarks {
    /// Tab characters (→).
    pub tabs: bool,
    /// Spaces (·).
    pub spaces: bool,
    /// Paragraph marks (¶), line breaks, page, column and section breaks.
    pub paragraphs: bool,
    /// Hidden text (shown with its dotted underline instead of left out).
    pub hidden: bool,
}

impl FormattingMarks {
    pub const ALL: FormattingMarks = FormattingMarks {
        tabs: true,
        spaces: true,
        paragraphs: true,
        hidden: true,
    };

    /// The marks on screen: all of them with Show/Hide ¶ on, else the chosen ones.
    pub fn shown(self, show_all: bool) -> FormattingMarks {
        if show_all { FormattingMarks::ALL } else { self }
    }

    pub fn any(self) -> bool {
        self.tabs || self.spaces || self.paragraphs || self.hidden
    }
}

/// Field shading (File › Options › Advanced, per user as in Word): which fields are drawn on grey.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum FieldShading {
    #[default]
    Never,
    /// The fields the selection is in or touches.
    WhenSelected,
    Always,
}

/// The stretch `from..to` (byte offsets) of paragraph `path` in `story` drawn on field shading.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ShadedField {
    pub story: StoryRef,
    pub path: super::Path,
    pub from: usize,
    pub to: usize,
}

#[derive(Clone, Debug)]
pub struct DisplayOptions {
    /// Show formatting marks (¶): Show/Hide ¶, every mark.
    pub marks: bool,
    /// Marks shown while `marks` is off (File › Options › Display).
    pub always: FormattingMarks,
    /// Dim headers/footers (editing the body) or the body (editing a header/footer).
    pub dim_header: bool,
    pub dim_body: bool,
    /// Show tracked changes as markup (coloured, underlined/struck).
    pub markup: bool,
    /// Display for Review › Simple Markup (EasyWriter, stage2.md G43): with `markup` off, a red bar beside each changed line.
    pub simple_markup: bool,
    /// Display for Review › Original: with `markup` off, deleted text draws as plain text (the layout leaves insertions out).
    pub original: bool,
    /// Show on-screen-only marks: equation placeholders and prompts (never in print or PDF).
    pub placeholders: bool,
    /// Review › Hide Ink: leave ink strokes out (they stay in the document).
    pub hide_ink: bool,
    /// How tracked changes and comments are marked when `markup` is on (Track Changes Options).
    pub revisions: MarkupOptions,
    /// Leave this object out of the page: while it is dragged, the preview under the pointer
    /// stands in for it, so the page must not also show it where it was.
    pub hide_object: Option<ew_doc::Pos>,
    /// The stretches of paragraphs drawn on field shading's grey (File › Options › Advanced, Field shading), on screen only.
    pub shaded_fields: Vec<ShadedField>,
    /// The view's paint flags (doc-edit's `ViewState`, docs/plans/engine/stage2.md, the Stage 2.0 scaffold): what the
    /// stage-2 packages draw on screen when they are on. Nothing reads them yet; each package paints its own.
    pub xml_tags: bool,
    pub show_bookmarks: bool,
    pub crop_marks: bool,
    pub text_boundaries: bool,
    pub edit_regions: bool,
    /// View › Gridlines: the drawing grid over the text area (on screen only).
    pub gridlines: bool,
    /// Off: the body is left out while a header or footer is edited (Show Document Text).
    pub show_document_text: bool,
    /// Mailings › Highlight Merge Fields: merge fields on Word's grey field shading.
    pub merge_fields: bool,
    /// An assistant's suggestion (a revision with a tag) draws in the suggestion look: the screen's only (doc-edit's
    /// `display_options`). Print, PDF and picture exports draw it as the tracked change it is.
    pub suggestions: bool,
    /// The smart canvases' finished draws: a box with an entry paints them in place of its fallback picture.
    pub boxes: BoxDraws,
    /// The spin the whole page is drawn inside: a board item's turn and flips, which its stamp gives the page's draws as one
    /// group. Every item on the page is drawn inside it, so a shadow that keeps its direction on the page is turned back by it
    /// as well. The identity for a page of a document or a deck.
    pub page_spin: Spin,
}

/// Finished draws of EasyWriter's own objects by the drawing's stable id, made outside the layout (a smart canvas's items, which
/// the host stamps from the box's board form), and the pictures they name. None: no box has draws, so every box paints its
/// fallback picture.
#[derive(Clone, Debug, Default)]
pub struct BoxDraws(pub Option<Arc<BoxSet>>);

/// The boxes [`BoxDraws`] holds.
#[derive(Default)]
pub struct BoxSet {
    pub placed: HashMap<u32, Arc<BoxPlaced>>,
    /// The bytes of the pictures the draws name, by key. A board's key is the SHA-256 of the bytes, so a key the document's media
    /// holds too names the same bytes.
    pub media: BTreeMap<String, Arc<Vec<u8>>>,
}

impl std::fmt::Debug for BoxSet {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("BoxSet")
            .field("placed", &self.placed)
            .field("media", &self.media.keys().collect::<Vec<_>>())
            .finish()
    }
}

/// One box's draws: in the frame's points, (0, 0) its top left, `w` by `h` the frame, which the box's rect is filled with.
#[derive(Debug)]
pub struct BoxPlaced {
    pub w: f32,
    pub h: f32,
    pub draws: Vec<Draw>,
    /// For the new canvas of a pair, its items that changed against the old canvas, drawn while the markup
    /// shows the insertion.
    pub marks: Vec<BoxMark>,
}

/// An item of a pair's new canvas that changed against the old canvas, in the frame's points.
#[derive(Debug)]
pub struct BoxMark {
    pub kind: BoxMarkKind,
    pub rect: super::Rect,
    /// A removed item's draws, in the frame's points.
    pub ghost: Vec<Draw>,
}

impl BoxMark {
    /// A mark of `kind` on the item whose box in the frame is `x`, `y`, `w` by `h` points.
    pub fn new(kind: BoxMarkKind, [x, y, w, h]: [f32; 4], ghost: Vec<Draw>) -> BoxMark {
        BoxMark {
            kind,
            rect: super::Rect::new(x, y, w, h),
            ghost,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BoxMarkKind {
    Added,
    Changed,
    Removed,
}

impl BoxDraws {
    /// The draws of the box whose drawing has stable id `id`.
    pub fn get(&self, id: u32) -> Option<&BoxPlaced> {
        self.0.as_ref()?.placed.get(&id).map(Arc::as_ref)
    }
}

impl ew_scene::Media for BoxDraws {
    fn bytes(&self, key: &str) -> Option<&Arc<Vec<u8>>> {
        self.0.as_ref()?.media.get(key)
    }
}

/// A document's pictures, then its smart canvases' ([`BoxDraws`]): what pages holding a canvas are painted and printed with.
pub struct WithBoxes<M> {
    pub doc: M,
    pub boxes: BoxDraws,
}

impl<M: ew_scene::Media> ew_scene::Media for WithBoxes<M> {
    fn bytes(&self, key: &str) -> Option<&Arc<Vec<u8>>> {
        self.doc.bytes(key).or_else(|| self.boxes.bytes(key))
    }
}

impl Default for DisplayOptions {
    fn default() -> Self {
        DisplayOptions {
            marks: false,
            always: FormattingMarks::default(),
            dim_header: true,
            dim_body: false,
            markup: true,
            simple_markup: false,
            original: false,
            placeholders: false,
            hide_ink: false,
            revisions: MarkupOptions::default(),
            hide_object: None,
            shaded_fields: Vec::new(),
            xml_tags: false,
            show_bookmarks: false,
            crop_marks: false,
            text_boundaries: false,
            edit_regions: false,
            gridlines: false,
            show_document_text: true,
            merge_fields: false,
            suggestions: false,
            boxes: BoxDraws::default(),
            page_spin: Spin::default(),
        }
    }
}

/// An object left out of a page's drawing ([`DisplayOptions::hide_object`]).
pub(super) struct Hidden {
    /// Where it is, as the page's items name it ([`crate::BlockIds::layout_pos`]).
    object: ew_doc::Pos,
    /// The text box stories it shows (its own and its group members', resolved to the story each
    /// one shows): a box's text is drawn as lines of its story, so it goes with the box.
    boxes: Vec<u32>,
}

impl Hidden {
    /// The object at `object` and the text box stories whose lines belong to it.
    pub(super) fn new(doc: &Document, ids: &crate::BlockIds, object: &ew_doc::Pos) -> Hidden {
        let boxes = doc
            .para(object.story, &object.path)
            .and_then(|p| p.object_at(object.off))
            .map(|o| {
                o.text_boxes()
                    .into_iter()
                    .map(|id| {
                        doc.text_box_chain(id)
                            .and_then(|c| c.first().copied())
                            .unwrap_or(id)
                    })
                    .collect()
            })
            .unwrap_or_default();
        Hidden {
            object: ids.layout_pos(object).unwrap_or_else(|| object.clone()),
            boxes,
        }
    }

    pub(super) fn hides(&self, it: &Placed) -> bool {
        let me = &self.object;
        match it {
            Placed::Object {
                story, path, off, ..
            }
            | Placed::Image {
                story, path, off, ..
            }
            | Placed::Graphic {
                story, path, off, ..
            } => *story == me.story && *path == me.path && *off == me.off,
            Placed::Shape {
                object: Some(pos), ..
            } => pos == me,
            Placed::Lines {
                story: StoryRef::Part(id),
                ..
            } => self.boxes.contains(id),
            _ => false,
        }
    }
}

/// An option list with stable names for commands and saved preferences.
macro_rules! named {
    ($(#[$m:meta])* $name:ident { $($(#[$vm:meta])* $v:ident = $s:literal),+ $(,)? }) => {
        $(#[$m])*
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default, serde::Serialize, serde::Deserialize)]
        #[serde(rename_all = "camelCase")]
        pub enum $name { $($(#[$vm])* $v),+ }
        impl $name {
            /// Every choice with its name, in menu order.
            pub const ALL: &'static [($name, &'static str)] = &[$(($name::$v, $s)),+];
            pub fn name(self) -> &'static str {
                Self::ALL.iter().find(|(v, _)| *v == self).map(|(_, s)| *s).unwrap_or("")
            }
            pub fn parse(s: &str) -> Option<Self> {
                Self::ALL.iter().find(|(_, n)| *n == s).map(|(v, _)| *v)
            }
        }
    };
}

named! {
    /// How inserted text is marked.
    InsertMark {
        #[default]
        Underline = "underline",
        DoubleUnderline = "doubleUnderline",
        Bold = "bold",
        Italic = "italic",
        Strikethrough = "strikethrough",
        ColorOnly = "colorOnly",
        None = "none",
    }
}

named! {
    /// How deleted text is marked.
    DeleteMark {
        #[default]
        Strikethrough = "strikethrough",
        DoubleStrikethrough = "doubleStrikethrough",
        Hidden = "hidden",
        Caret = "caret",
        Hash = "hash",
        Underline = "underline",
        ColorOnly = "colorOnly",
        /// No mark (an ordinary deletion keeps its colour; moved-away text is plain, as in Word).
        None = "none",
        Bold = "bold",
        Italic = "italic",
        DoubleUnderline = "doubleUnderline",
    }
}

named! {
    /// Where the bar beside changed lines goes.
    ChangeBar {
        #[default]
        Outside = "outside",
        Left = "left",
        Right = "right",
        None = "none",
    }
}

named! {
    /// Track Changes Options' table cell highlighting colour, as Word's `WdCellColor` names them.
    CellColor {
        #[default]
        ByAuthor = "byAuthor",
        None = "none",
        Pink = "pink",
        LightBlue = "lightBlue",
        LightYellow = "lightYellow",
        LightPurple = "lightPurple",
        LightOrange = "lightOrange",
        LightGreen = "lightGreen",
        LightGray = "lightGray",
    }
}

impl CellColor {
    /// The named colour's fill; None for by author, which takes the author's colour, and for no highlighting.
    pub fn rgb(self) -> Option<Rgb> {
        match self {
            CellColor::ByAuthor | CellColor::None => None,
            CellColor::Pink => Some(Rgb(0xff, 0xcc, 0xe5)),
            CellColor::LightBlue => Some(Rgb(0xcc, 0xe5, 0xff)),
            CellColor::LightYellow => Some(Rgb(0xff, 0xf5, 0xb3)),
            CellColor::LightPurple => Some(Rgb(0xe5, 0xcc, 0xff)),
            CellColor::LightOrange => Some(Rgb(0xff, 0xe0, 0xb3)),
            CellColor::LightGreen => Some(Rgb(0xcc, 0xf2, 0xcc)),
            CellColor::LightGray => Some(Rgb(0xe6, 0xe6, 0xe6)),
        }
    }
}

named! {
    /// What the markup area beside the page shows.
    BalloonMode {
        /// Deletions, formatting and comments in balloons; insertions stay inline. Where the
        /// editor shows balloons, deleted body text leaves the layout (`deletions_in_balloons`)
        /// and the editor draws a "Deleted: …" balloon at its place; elsewhere (no markup area,
        /// PDF, and headers, footers, notes and text boxes, which get no balloons) it is drawn
        /// inline as in `CommentsAndFormatting`.
        Revisions = "revisions",
        /// Everything inline, no markup area.
        Inline = "inline",
        #[default]
        CommentsAndFormatting = "commentsAndFormatting",
    }
}

named! {
    /// How comments are shown beside the page.
    CommentDisplay {
        /// Every comment in the margin, as in Word.
        #[default]
        Margin = "margin",
        /// Only the comment of the text under the caret (or the clicked one) floats beside the page.
        Selected = "selected",
    }
}

/// Track Changes Options: what markup shows and how revisions are drawn. A per-user preference,
/// as in Word (saved with the interface settings, not the document).
#[derive(Clone, Debug, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct MarkupOptions {
    pub comments: bool,
    pub ink: bool,
    pub insertions_deletions: bool,
    pub formatting: bool,
    pub balloons: BalloonMode,
    pub comment_display: CommentDisplay,
    pub insert_mark: InsertMark,
    /// `None` = by author.
    pub insert_color: Option<Rgb>,
    pub delete_mark: DeleteMark,
    /// `None` = by author.
    pub delete_color: Option<Rgb>,
    pub changed_lines: ChangeBar,
    /// `None` = automatic (dark grey).
    pub changed_lines_color: Option<Rgb>,
    /// Record formatting changes while tracking.
    pub track_formatting: bool,
    /// How the place moved text was taken from is marked (Moves › Moved from).
    pub move_from_mark: DeleteMark,
    /// `None` = by author.
    pub move_from_color: Option<Rgb>,
    /// How moved text is marked where it went (Moves › Moved to).
    pub move_to_mark: InsertMark,
    /// `None` = by author.
    pub move_to_color: Option<Rgb>,
    /// Inserted cells (Word's `Options.InsertedCellColor`).
    pub inserted_cell_color: CellColor,
    /// Deleted cells (Word's `Options.DeletedCellColor`).
    pub deleted_cell_color: CellColor,
    /// Merged cells (Word's `Options.MergedCellColor`).
    pub merged_cell_color: CellColor,
    /// Split cells (Word's `Options.SplitCellColor`): Word draws it only in a document Compare made.
    pub split_cell_color: CellColor,
    /// EasyWriter (stage2.md G25): Show Markup › Specific People, the reviewers whose changes show; `None` shows everyone's.
    /// A hidden reviewer's insertions are drawn as plain text and their deletions left out, as if accepted.
    pub people: Option<Vec<String>>,
}

impl Default for MarkupOptions {
    fn default() -> Self {
        MarkupOptions {
            comments: true,
            ink: true,
            insertions_deletions: true,
            formatting: true,
            balloons: BalloonMode::default(),
            comment_display: CommentDisplay::default(),
            insert_mark: InsertMark::default(),
            insert_color: None,
            delete_mark: DeleteMark::default(),
            delete_color: None,
            changed_lines: ChangeBar::default(),
            changed_lines_color: None,
            track_formatting: true,
            move_from_mark: DeleteMark::DoubleStrikethrough,
            move_from_color: Some(MOVE_COLOR),
            move_to_mark: InsertMark::DoubleUnderline,
            move_to_color: Some(MOVE_COLOR),
            inserted_cell_color: CellColor::LightBlue,
            deleted_cell_color: CellColor::Pink,
            merged_cell_color: CellColor::LightYellow,
            split_cell_color: CellColor::LightOrange,
            people: None,
        }
    }
}

impl MarkupOptions {
    /// Whether a tracked deletion takes no room with markup shown: insertions and deletions
    /// aren't shown, or its mark is Hidden. Text a move took away (`moved_from`) follows Moved
    /// from, other deletions follow Deletions, so Deletions = Hidden leaves moved-away text shown
    /// (Word for Mac's behaviour for that combination is unverified: this is the one place to
    /// change it).
    pub fn hides_deletion(&self, moved_from: bool) -> bool {
        let mark = if moved_from {
            self.move_from_mark
        } else {
            self.delete_mark
        };
        !self.insertions_deletions || mark == DeleteMark::Hidden
    }

    /// The deletions the layout leaves out with markup shown ([`crate::LayoutOptions::hide_marked`]).
    pub fn hidden_deletions(&self) -> crate::HideDeleted {
        crate::HideDeleted {
            plain: self.hides_deletion(false),
            moved_from: self.hides_deletion(true),
            people: self.people.as_deref().map(Into::into),
            inserted: false,
        }
    }

    /// Whether revision `rev`'s changes show under Specific People.
    pub fn shows(&self, doc: &ew_doc::Document, rev: u32) -> bool {
        crate::shows_author(self.people.as_deref(), doc, rev)
    }
}
