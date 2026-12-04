//! A shape object's own opacity draws its whole look and its text as one group, and the wrap polygons of shapes stored in
//! the old forms stay the ones their kind gave.

#[allow(unused_imports)]
use crate::*;
use serde_json::json;
use ew_doc::effects::{Shadow, ShapeEffects};
use ew_doc::para::{InlineObject, ShapeKind};
use ew_doc::{PartKind, Pos, para_block};

use crate::display::{DisplayOptions, Draw, page_display};

fn lay(doc: &Document) -> DocLayout {
    let mut c = LayoutCache::new();
    layout(doc, &mut c, &LayoutOptions::default())
}

/// A document whose first paragraph anchors a text box 200 by 100 at (100, 100) on the page, filled, outlined and
/// shadowed, at `opacity`, holding "Faded".
pub(super) fn faded(opacity: f32) -> Document {
    let mut d = Document::from_text("Anchor");
    let id = d.add_part(
        PartKind::TextBox,
        vec![para_block(Paragraph::with_text(
            "Faded",
            Default::default(),
        ))],
    );
    let effects = ShapeEffects {
        shadow: Some(Shadow::default()),
        ..ShapeEffects::default()
    };
    let o: InlineObject = serde_json::from_value(json!({"type": "shape", "kind": "textBox", "w": 200.0, "h": 100.0,
        "fill": [68, 114, 196], "stroke": [0, 0, 0], "stroke_width": 2.0, "story": id, "opacity": opacity,
        "effects": effects, "float": {"wrap": "inFrontOfText", "hRel": "page", "vRel": "page", "x": 100.0, "y": 100.0}}))
    .expect("a shape object");
    d.insert_object(&Pos::body(0, 0), o, &Default::default())
        .expect("the box goes in");
    d
}

/// Every draw of `items` with the opacities of the groups it is drawn in, at any depth.
fn walk<'a>(items: &'a [Draw], faded_by: f32, out: &mut Vec<(&'a Draw, f32)>) {
    for d in items {
        out.push((d, faded_by));
        match d {
            Draw::Group(g) => walk(&g.items, faded_by * g.opacity, out),
            Draw::Clip { items, .. } => walk(items, faded_by, out),
            Draw::Figure { draws, .. } => walk(draws, faded_by, out),
            _ => {}
        }
    }
}

fn faded_page(opacity: f32) -> Vec<Draw> {
    let d = faded(opacity);
    let l = lay(&d);
    page_display(&d, &l.pages[0], &DisplayOptions::default())
}

#[test]
fn a_shape_at_half_opacity_draws_its_look_and_its_text_in_one_group_at_half() {
    let list = faded_page(0.5);
    let groups: Vec<&ew_scene::Group> = list
        .iter()
        .filter_map(|d| match d {
            Draw::Group(g) if g.opacity == 0.5 => Some(&**g),
            _ => None,
        })
        .collect();
    let [group] = groups.as_slice() else {
        panic!("one group at 0.5 on the page: {list:#?}")
    };
    let mut inside = Vec::new();
    walk(&group.items, 1.0, &mut inside);
    let shape = inside.iter().find_map(|(d, _)| match d {
        Draw::Shape {
            fill,
            stroke,
            effects,
            ..
        } => Some((fill.is_some(), stroke.is_some(), effects.shadow.is_some())),
        _ => None,
    });
    assert_eq!(
        shape,
        Some((true, true, true)),
        "its fill, outline and shadow are in the group: {:#?}",
        group.items
    );
    let text = |d: &Draw| matches!(d, Draw::Glyphs { text, .. } if text.contains("Faded"));
    assert!(
        inside.iter().any(|(d, _)| text(d)),
        "its text is in the group: {:#?}",
        group.items
    );
    let mut all = Vec::new();
    walk(&list, 1.0, &mut all);
    let texts: Vec<f32> = all
        .iter()
        .filter(|(d, _)| text(d))
        .map(|(_, a)| *a)
        .collect();
    assert_eq!(texts, [0.5], "the text is drawn once, in the group");
}

#[test]
fn an_opaque_shape_draws_no_group() {
    let list = faded_page(1.0);
    assert!(
        !list
            .iter()
            .any(|d| matches!(d, Draw::Group(g) if g.opacity < 1.0)),
        "{list:#?}"
    );
}

#[test]
fn wrap_polygons_of_old_shapes_are_their_kinds() {
    let tight = json!({"wrap": "tight"});
    let wrapped = |kind: &str, extra: serde_json::Value| -> Option<Vec<(f32, f32)>> {
        let o: InlineObject =
            serde_json::from_value(json!({"type": "shape", "kind": kind, "w": 120.0, "h": 80.0,
            "fill": null, "stroke": null, "float": tight, "extra": extra}))
            .expect("a shape object");
        crate::contour::wrap_outline(&o, |_, _| None).map(|p| p.to_vec())
    };
    let rows = [
        ("star", json!({}), ShapeKind::Star, None),
        (
            "roundedRectangle",
            json!({"corner": 30000}),
            ShapeKind::RoundedRectangle,
            Some(30000),
        ),
        ("ellipse", json!({}), ShapeKind::Ellipse, None),
    ];
    for (name, extra, kind, corner) in rows {
        let want = ew_doc::wrap::shape_outline(kind, 120.0, 80.0, corner);
        assert!(want.is_some(), "{name} has an outline");
        assert_eq!(wrapped(name, extra), want, "{name}");
    }
}
