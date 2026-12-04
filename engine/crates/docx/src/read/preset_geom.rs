//! EasyWriter: DrawingML preset shapes (ECMA-376 Part 1 §20.1.10.56) drawn from their definitions, the shape pool's
//! vendored `presetShapeDefinitions.xml` (src/vendor/ooxml-presets, Apache POI's copy of the spec's file, Apache-2.0).
//! EasyWriter drew the presets it has no shape kind for as the nearest kind (snipped corners, hexagons, cubes, folded
//! corners as rectangles, plaques as rounded rectangles); these become freeforms of the preset's own paths, with the
//! shape's adjust values, and are written back as the preset.
//! The definitions and their engine are ew-shape's; this module keeps what reads a file.

use ew_doc::freeform::Freeform;

use crate::units::int;
use crate::xml::El;

/// The presets EasyWriter's own shape kinds draw exactly; every other preset is drawn from its definition. The
/// triangle, the four block arrows and the five-point star match their kinds only at their default adjust values.
pub fn drawn_by_kind(prst: &str, adjusted: bool) -> bool {
    let canonical = matches!(
        prst,
        "triangle" | "rightArrow" | "leftArrow" | "upArrow" | "downArrow" | "star5"
    );
    (canonical && !adjusted)
        || matches!(
            prst,
            "rect"
                | "roundRect"
                | "ellipse"
                | "flowChartOr"
                | "rtTriangle"
                | "diamond"
                | "line"
                | "lineInv"
                | "straightConnector1"
                | "bentConnector2"
                | "bentConnector3"
                | "bentConnector4"
                | "bentConnector5"
                | "curvedConnector2"
                | "curvedConnector3"
                | "curvedConnector4"
                | "curvedConnector5"
                | "heart"
        )
}

/// The adjust values of `a:prstGeom` (`a:avLst/a:gd`, `val n`), as written.
pub fn adjusts(geom: &El) -> Vec<(String, i64)> {
    geom.child("a:avLst")
        .into_iter()
        .flat_map(|l| l.children("a:gd"))
        .filter_map(|g| {
            let v = g.attr("fmla")?.trim().strip_prefix("val")?.trim();
            Some((g.attr("name")?.to_string(), int(v)?))
        })
        .take(16)
        .collect()
}

/// Preset `prst` with adjust values `adj` on a `w` × `h` point shape, as a freeform; `None` for a preset the
/// definitions don't hold.
pub fn preset_freeform(prst: &str, adj: &[(String, i64)], w: f32, h: f32) -> Option<Freeform> {
    ew_shape::legacy_freeform(prst, adj, w, h)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_kinds_draw_their_presets_at_the_default_adjust_values() {
        assert!(drawn_by_kind("rect", false) && !drawn_by_kind("octagon", false));
        assert!(drawn_by_kind("star5", false) && !drawn_by_kind("star5", true));
    }
}
