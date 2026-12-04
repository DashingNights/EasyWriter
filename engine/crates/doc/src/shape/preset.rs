//! DrawingML preset names, and the table between them and the kinds the painter draws natively.

use std::fmt;

use serde::{Deserialize, Serialize};

use crate::para::ShapeKind;

/// A DrawingML preset name (`a:prstGeom/@prst`): 1 to 40 ASCII letters and digits. Not checked against the list of presets:
/// an unknown name is kept and drawn as ew-docx draws it (a rectangle).
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(try_from = "String")]
pub struct PresetName(String);

/// Longest preset name kept.
const MAX_NAME: usize = 40;

impl PresetName {
    /// `s` as a preset name, or `None` when it is not 1 to 40 ASCII letters and digits.
    pub fn new(s: &str) -> Option<PresetName> {
        let ok = (1..=MAX_NAME).contains(&s.len()) && s.bytes().all(|b| b.is_ascii_alphanumeric());
        ok.then(|| PresetName(s.to_string()))
    }
    /// The name as written.
    pub fn as_str(&self) -> &str {
        &self.0
    }
    /// `rect`, the preset of every text placeholder and text box.
    pub fn rect() -> PresetName {
        PresetName("rect".to_string())
    }
    /// A name from [`preset_of`]'s table, which are all preset names.
    pub(super) fn named(name: &'static str) -> PresetName {
        PresetName(name.to_string())
    }
}

/// A string that is no [`PresetName`], handed back.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
#[error("`{0}` is not a preset shape name (1 to 40 letters and digits)")]
pub struct PresetNameError(pub String);

impl TryFrom<String> for PresetName {
    type Error = PresetNameError;
    fn try_from(s: String) -> Result<PresetName, PresetNameError> {
        match PresetName::new(&s) {
            Some(name) => Ok(name),
            None => Err(PresetNameError(s)),
        }
    }
}

impl fmt::Display for PresetName {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// The shape kind drawn for DrawingML preset geometry `prst` (ECMA-376 Part 1 §20.1.10.56). Presets EasyWriter has no
/// shape for are drawn as the nearest one it has: callouts as the box, round or cloud they point from, flowchart boxes as
/// rectangles.
pub fn preset_kind(prst: &str) -> ShapeKind {
    match prst {
        "roundRect"
        | "round1Rect"
        | "round2SameRect"
        | "round2DiagRect"
        | "snipRoundRect"
        | "wedgeRoundRectCallout"
        | "flowChartAlternateProcess"
        | "flowChartTerminator"
        | "plaque" => ShapeKind::RoundedRectangle,
        "ellipse"
        | "wedgeEllipseCallout"
        | "cloudCallout"
        | "cloud"
        | "flowChartConnector"
        | "donut"
        | "flowChartOnlineStorage" => ShapeKind::Ellipse,
        "flowChartOr" => ShapeKind::FlowchartOr,
        "triangle" | "flowChartExtract" | "flowChartMerge" => ShapeKind::Triangle,
        "rtTriangle" => ShapeKind::RightTriangle,
        "diamond" | "flowChartDecision" => ShapeKind::Diamond,
        "line" | "lineInv" => ShapeKind::Line,
        "straightConnector1" => ShapeKind::StraightConnector,
        "bentConnector2" | "bentConnector3" | "bentConnector4" | "bentConnector5" => {
            ShapeKind::ElbowConnector
        }
        "curvedConnector2" | "curvedConnector3" | "curvedConnector4" | "curvedConnector5" => {
            ShapeKind::CurvedConnector
        }
        "rightArrow" | "leftRightArrow" | "upDownArrow" | "notchedRightArrow"
        | "stripedRightArrow" => ShapeKind::Arrow,
        "leftArrow" => ShapeKind::ArrowLeft,
        "upArrow" => ShapeKind::ArrowUp,
        "downArrow" => ShapeKind::ArrowDown,
        "star4" | "star5" | "star6" | "star7" | "star8" | "star10" | "star12" | "star16"
        | "star24" | "star32" => ShapeKind::Star,
        "heart" => ShapeKind::Heart,
        _ => ShapeKind::Rectangle,
    }
}

/// The preset name the docx writer writes for a shape drawn as `kind` (`a:prstGeom/@prst`).
pub fn preset_of(kind: ShapeKind) -> &'static str {
    match kind {
        ShapeKind::Rectangle | ShapeKind::TextBox | ShapeKind::Freeform => "rect",
        ShapeKind::RoundedRectangle => "roundRect",
        ShapeKind::Ellipse => "ellipse",
        ShapeKind::FlowchartOr => "flowChartOr",
        ShapeKind::Triangle => "triangle",
        ShapeKind::RightTriangle => "rtTriangle",
        ShapeKind::Diamond => "diamond",
        ShapeKind::Line => "line",
        ShapeKind::StraightConnector => "straightConnector1",
        ShapeKind::ElbowConnector => "bentConnector3",
        ShapeKind::CurvedConnector => "curvedConnector3",
        ShapeKind::Arrow => "rightArrow",
        ShapeKind::ArrowLeft => "leftArrow",
        ShapeKind::ArrowUp => "upArrow",
        ShapeKind::ArrowDown => "downArrow",
        ShapeKind::Star => "star5",
        ShapeKind::Heart => "heart",
    }
}
