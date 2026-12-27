//! engine-gaps-shapes (docs/plans/engine/stage2b.md): shape fills (picture, texture, pattern), patterned outlines, the
//! page's fill effects, the Layout dialog's float settings, Regroup, the text wrapping break, frames, Add Text and the
//! document's equation options, each through its command and back through a Word file where it is saved.

use super::select::all_objects;
use super::*;
use ew_doc::fill::Fill;
use ew_doc::{Path, ThemeScope};

/// A 4 by 2 PNG (the harness's sample picture).
const PNG: &str = "iVBORw0KGgoAAAANSUhEUgAAAAQAAAACCAIAAADwyuo0AAAAEElEQVR4nGM4YGAARwzIHAB5mgkBGtifxgAAAABJRU5ErkJggg==";

fn with_shape() -> Session {
    let mut s = Session::new(ew_doc::Document::new());
    s.run(
        "document.setText",
        &json!({"text": "one two three four five six seven eight nine ten\nsecond\nthird"}),
    )
    .unwrap();
    s.sel = Selection::caret(s.doc.start_of(StoryRef::Body));
    s.run(
        "insert.shape",
        &json!({"kind": "rectangle", "width": 100, "height": 60}),
    )
    .unwrap();
    s
}

fn shape_fill(s: &Session) -> Option<Fill> {
    match selected(s) {
        Some((_, InlineObject::Shape { shape, .. })) => {
            ew_doc::shape::top_paint(&shape.fills).cloned()
        }
        _ => None,
    }
}

fn round_trip(s: &Session) -> ew_doc::Document {
    ew_docx::read(&ew_docx::write(&s.doc).unwrap()).unwrap()
}

fn first_shape(d: &ew_doc::Document) -> InlineObject {
    let p = d
        .body
        .iter()
        .find_map(|b| b.as_para().filter(|p| !p.objects.is_empty()))
        .unwrap();
    p.objects[0].clone()
}

#[test]
fn picture_texture_and_pattern_fills_are_set_read_and_saved() {
    let mut s = with_shape();
    s.run(
        "shape.fill",
        &json!({"picture": {"data": PNG, "tile": true}}),
    )
    .unwrap();
    let Some(Fill::Picture(p)) = shape_fill(&s) else {
        panic!("{:?}", shape_fill(&s))
    };
    assert!(
        p.tile && p.size == [3.0, 1.5] && s.doc.media.contains_key(&p.media),
        "{p:?}"
    );
    let got = s.run("object.get", &json!({})).unwrap();
    assert_eq!(got["shape"]["fill"]["picture"]["tile"], true, "{got}");
    // Saved as a texture fill and read back as one, the shape still a shape.
    let InlineObject::Shape { shape, .. } = first_shape(&round_trip(&s)) else {
        panic!("not a shape")
    };
    let Some(Fill::Picture(back)) = ew_doc::shape::top_paint(&shape.fills) else {
        panic!("not a picture-filled shape")
    };
    assert!(back.tile);

    s.run(
        "shape.fill",
        &json!({"pattern": {"preset": "dkDnDiag", "fg": "C00000", "bg": "FFFF00"}}),
    )
    .unwrap();
    let got = s.run("object.get", &json!({})).unwrap();
    assert_eq!(
        got["shape"]["fill"]["pattern"],
        json!({"preset": "dkDnDiag", "fg": "C00000", "bg": "FFFF00"}),
        "{got}"
    );
    let InlineObject::Shape { shape, .. } = first_shape(&round_trip(&s)) else {
        panic!("not a shape")
    };
    let Some(Fill::Pattern(p)) = ew_doc::shape::top_paint(&shape.fills) else {
        panic!("not a pattern fill")
    };
    assert_eq!(
        (
            p.preset.as_str(),
            p.fg.resolved(ThemeScope::OFFICE).hex(),
            p.bg.resolved(ThemeScope::OFFICE).hex()
        ),
        ("dkDnDiag", "C00000".to_string(), "FFFF00".to_string())
    );
    // Drawn as a pattern paint over the shape.
    let page = s.layout().pages[0].clone();
    let list = ew_doc_layout::display::page_list(&s.doc, &page, &Default::default());
    assert!(
        format!("{list:?}").contains("Pattern"),
        "the shape paints its pattern"
    );
    assert!(
        s.run("shape.fill", &json!({"pattern": {"preset": "nope"}}))
            .is_err()
    );
}

#[test]
fn a_patterned_outline_is_set_and_saved() {
    let mut s = with_shape();
    s.run(
        "shape.outline",
        &json!({"pattern": {"preset": "pct50", "fg": "0000FF", "bg": "FFFFFF"}, "width": 4}),
    )
    .unwrap();
    let got = s.run("object.get", &json!({})).unwrap();
    assert_eq!(
        (
            got["shape"]["outline"]["pattern"]["preset"].clone(),
            got["shape"]["outline"]["color"].clone()
        ),
        (json!("pct50"), json!("0000FF")),
        "{got}"
    );
    let InlineObject::Shape { shape, .. } = first_shape(&round_trip(&s)) else {
        panic!()
    };
    let paint = ew_doc::shape::top_paint(&shape.stroke.paints);
    assert!(
        matches!(paint, Some(Fill::Pattern(_)))
            && paint.map(|f| f.main_color().resolved(ThemeScope::OFFICE).hex())
                == Some("0000FF".into())
    );
    // A plain colour replaces it.
    s.run("shape.outline", &json!({"color": "00FF00"})).unwrap();
    assert_eq!(
        s.run("object.get", &json!({})).unwrap()["shape"]["outline"]["pattern"],
        Value::Null
    );
}

#[test]
fn page_fill_effects_replace_the_colour_and_round_trip() {
    let mut s = Session::new(ew_doc::Document::new());
    s.run("design.pageColor", &json!({"color": "FF0000"}))
        .unwrap();
    let grad = json!({"gradient": {"stops": [{"pos": 0, "color": "1B1F5E"}, {"pos": 50, "color": "7A2E8C"}, {"pos": 100, "color": "F07F3C"}], "type": "linear", "angle": 90}});
    s.run("design.pageFill", &grad).unwrap();
    assert_eq!(s.doc.settings.page_color, None);
    assert_eq!(
        s.run("design.pageFillInfo", &json!({})).unwrap()["gradient"]["stops"]
            .as_array()
            .map(Vec::len),
        Some(3)
    );
    let back = round_trip(&s);
    let Some(Fill::Gradient(g)) = back.settings.page_fill else {
        panic!("{:?}", back.settings.page_fill)
    };
    assert_eq!(g.stops.len(), 3);

    s.run(
        "design.pageFill",
        &json!({"pattern": {"preset": "ltUpDiag", "fg": "4472C4", "bg": "FFFFFF"}}),
    )
    .unwrap();
    let back = round_trip(&s);
    assert!(
        matches!(&back.settings.page_fill, Some(Fill::Pattern(p)) if p.preset == "ltUpDiag" && p.fg.resolved(ThemeScope::OFFICE).hex() == "4472C4"),
        "{:?}",
        back.settings.page_fill
    );

    s.run(
        "design.pageFill",
        &json!({"picture": {"data": PNG, "tile": true, "title": "papyrus"}}),
    )
    .unwrap();
    let info = s.run("design.pageFillInfo", &json!({})).unwrap();
    assert_eq!(
        (
            info["picture"]["tile"].clone(),
            info["picture"]["title"].clone()
        ),
        (json!(true), json!("papyrus")),
        "{info}"
    );
    assert!(s.doc.settings.page_fill.is_none());
    // A plain colour replaces any fill effect.
    s.run("design.pageColor", &json!({"color": "00FF00"}))
        .unwrap();
    assert_eq!(
        s.run("design.pageFillInfo", &json!({})).unwrap(),
        Value::Null
    );
}

#[test]
fn the_layout_dialogs_float_settings_apply_in_one_step() {
    let mut s = with_shape();
    s.run("arrange.wrap", &json!({"wrap": "square"})).unwrap();
    s.run(
        "arrange.float",
        &json!({"wrapText": "left", "dist": {"top": 6, "bottom": 12, "left": 18, "right": 18}, "h": {"rel": "page", "align": "right"},
            "v": {"rel": "margin", "offset": 72}, "layoutInCell": false}),
    )
    .unwrap();
    let o = s.run("object.get", &json!({})).unwrap();
    assert_eq!(o["wrapText"], "left");
    assert_eq!(
        o["position"],
        json!({"hRel": "page", "vRel": "margin", "x": 0.0, "y": 72.0, "hAlign": "right", "vAlign": null}),
        "{o}"
    );
    assert_eq!(
        o["dist"],
        json!({"left": 18.0, "right": 18.0, "top": 6.0, "bottom": 12.0})
    );
    s.run("edit.undo", &json!({})).unwrap();
    assert_eq!(
        s.run("object.get", &json!({})).unwrap()["wrapText"],
        "bothSides",
        "one undo step"
    );
    assert!(
        s.run("arrange.float", &json!({"h": {"rel": "nowhere"}}))
            .is_err()
    );
}

#[test]
fn regroup_puts_the_last_ungrouped_objects_together_again() {
    let mut s = Session::new(ew_doc::Document::new());
    s.run("document.setText", &json!({"text": "one\ntwo\nthree"}))
        .unwrap();
    s.sel = Selection::caret(s.doc.start_of(StoryRef::Body));
    s.run(
        "insert.shape",
        &json!({"kind": "rectangle", "width": 100, "height": 50}),
    )
    .unwrap();
    s.run("arrange.bounds", &json!({"page": 0, "x": 100, "y": 150}))
        .unwrap();
    s.run("select.collapse", &json!({"end": true})).unwrap();
    s.run(
        "insert.shape",
        &json!({"kind": "ellipse", "width": 60, "height": 40}),
    )
    .unwrap();
    s.run("arrange.bounds", &json!({"page": 0, "x": 300, "y": 200}))
        .unwrap();
    assert!(
        s.run("arrange.regroup", &json!({})).is_err(),
        "nothing ungrouped yet"
    );
    s.run("select.addObject", &json!({"index": 0})).unwrap();
    s.run("arrange.group", &json!({})).unwrap();
    s.run("arrange.ungroup", &json!({})).unwrap();
    // Select something else: Regroup still finds them.
    s.sel = Selection::caret(s.doc.start_of(StoryRef::Body));
    s.also_selected.clear();
    s.run("arrange.regroup", &json!({})).unwrap();
    let list = all_objects(&s);
    assert_eq!(list.len(), 1);
    assert!(matches!(&list[0].1, InlineObject::Group { float, .. } if float.regroup == 0));
}

/// `o` with its size and its placement in the text at `Float::default()`'s: what Group and Ungroup may change, taken
/// out so the rest compares whole.
fn unplaced(o: &InlineObject) -> InlineObject {
    let mut o = o.clone();
    o.set_size(0.0, 0.0);
    if let Some(f) = o.float_mut() {
        let Float {
            rot,
            flip_h,
            flip_v,
            alt,
            hidden,
            crop_shape,
            outline,
            fx,
            r#box,
            link,
            hyperlink,
            ..
        } = std::mem::take(f);
        *f = Float {
            rot,
            flip_h,
            flip_v,
            alt,
            hidden,
            crop_shape,
            outline,
            fx,
            r#box,
            link,
            hyperlink,
            ..Float::default()
        };
    }
    o
}

fn objects(s: &Session) -> Vec<InlineObject> {
    all_objects(s).into_iter().map(|(_, o)| o).collect()
}

fn assert_placed_only(now: &[InlineObject], was: &[InlineObject], step: &str) {
    assert_eq!(now.len(), was.len(), "{step}: the objects");
    for (i, (a, b)) in now.iter().zip(was).enumerate() {
        assert_eq!(unplaced(a), unplaced(b), "{step}: object {i}");
        let ((aw, ah, _), (bw, bh, _)) = (a.frame().unwrap(), b.frame().unwrap());
        assert!(
            (aw - bw).abs() < 0.01 && (ah - bh).abs() < 0.01,
            "{step}: object {i} is {aw} by {ah}, was {bw} by {bh}"
        );
    }
}

fn picture_look(
    o: &InlineObject,
) -> (
    Option<ew_doc::line_dash::Outline>,
    ew_doc::effects::ShapeEffects,
    Option<String>,
) {
    let f = o.frame().unwrap().2;
    (
        f.outline.clone(),
        f.fx,
        f.crop_shape.as_ref().map(|c| c.preset.clone()),
    )
}

fn assert_lookless(group: &InlineObject) {
    let f = group.frame().unwrap().2;
    assert!(
        f.outline.is_none()
            && f.crop_shape.is_none()
            && f.link.is_none()
            && f.r#box.is_none()
            && f.fx.is_empty(),
        "the group's own Float holds a member's look: {f:?}"
    );
}

/// A glowing rectangle and a picture with a border, effects and a crop shape, floated in that order, or the picture
/// first when `picture_first`.
fn a_shape_and_a_picture(picture_first: bool) -> Session {
    let shape = |s: &mut Session| {
        s.run(
            "insert.shape",
            &json!({"kind": "rectangle", "width": 100, "height": 50}),
        )
        .unwrap();
        s.run("shape.effects", &json!({"glow": 4})).unwrap();
    };
    let picture = |s: &mut Session| {
        s.run("insert.picture", &json!({"data": PNG, "width": 100}))
            .unwrap();
        s.run(
            "picture.format",
            &json!({"outline": {"color": "C00000", "width": 3}}),
        )
        .unwrap();
        s.run(
            "picture.format",
            &json!({"shadow": {"color": "000000", "transparency": 60, "blur": 4, "distance": 3, "angle": 45},
                "glow": {"color": "156082", "size": 8, "transparency": 60}}),
        )
        .unwrap();
        s.run("picture.cropToShape", &json!({"preset": "ellipse"}))
            .unwrap();
    };
    let mut s = Session::new(ew_doc::Document::new());
    s.run("document.setText", &json!({"text": "one\ntwo\nthree"}))
        .unwrap();
    s.sel = Selection::caret(s.doc.start_of(StoryRef::Body));
    if picture_first {
        picture(&mut s);
    } else {
        shape(&mut s);
    }
    s.run("arrange.bounds", &json!({"page": 0, "x": 100, "y": 150}))
        .unwrap();
    s.run("select.collapse", &json!({"end": true})).unwrap();
    if picture_first {
        shape(&mut s);
    } else {
        picture(&mut s);
    }
    s.run("arrange.bounds", &json!({"page": 0, "x": 300, "y": 200}))
        .unwrap();
    let list = objects(&s);
    let at = usize::from(!picture_first);
    assert!(
        list.len() == 2
            && matches!(list[at], InlineObject::Image { .. })
            && matches!(list[1 - at], InlineObject::Shape { .. }),
        "the picture and the shape in order: {list:?}"
    );
    let (outline, fx, crop) = picture_look(&list[at]);
    assert!(
        outline.is_some() && fx.glow.is_some() && fx.shadow.is_some(),
        "the picture's border and effects"
    );
    assert_eq!(crop.as_deref(), Some("ellipse"), "the picture's crop shape");
    s
}

#[test]
fn group_and_ungroup_keep_each_member_s_own_look() {
    let mut s = a_shape_and_a_picture(false);
    let was = objects(&s);
    let lone = picture_look(
        round_trip(&s)
            .body
            .iter()
            .filter_map(|b| b.as_para())
            .flat_map(|p| &p.objects)
            .find(|o| matches!(o, InlineObject::Image { .. }))
            .unwrap(),
    );
    assert!(
        lone.0.is_some() && lone.1.glow.is_some() && lone.2.as_deref() == Some("ellipse"),
        "the picture alone saves its border, glow and crop shape: {lone:?}"
    );
    s.run("select.addObject", &json!({"index": 0})).unwrap();
    s.run("arrange.group", &json!({})).unwrap();
    let grouped = objects(&s);
    let [InlineObject::Group { children, .. }] = grouped.as_slice() else {
        panic!("one group: {grouped:?}");
    };
    let members: Vec<InlineObject> = children.iter().map(|c| c.obj.clone()).collect();
    assert_placed_only(&members, &was, "grouped");
    assert_lookless(&grouped[0]);
    let saved = round_trip(&s);
    let member = saved
        .body
        .iter()
        .filter_map(|b| b.as_para())
        .flat_map(|p| &p.objects)
        .find_map(|o| match o {
            InlineObject::Group { children, .. } => children
                .iter()
                .find(|c| matches!(c.obj, InlineObject::Image { .. })),
            _ => None,
        })
        .expect("the saved group's picture");
    assert_eq!(
        picture_look(&member.obj),
        lone,
        "a grouped picture saves its look as it does alone"
    );
    s.run("arrange.ungroup", &json!({})).unwrap();
    let ungrouped = objects(&s);
    assert_placed_only(&ungrouped, &was, "ungrouped");
    s.run("edit.undo", &json!({})).unwrap();
    assert_eq!(objects(&s), grouped, "one undo takes Ungroup back");
    s.run("edit.undo", &json!({})).unwrap();
    assert_eq!(objects(&s), was, "a second undo takes Group back");
    s.run("edit.redo", &json!({})).unwrap();
    assert_eq!(objects(&s), grouped, "redo groups again");
    s.run("edit.redo", &json!({})).unwrap();
    assert_eq!(objects(&s), ungrouped, "a second redo ungroups again");
}

#[test]
fn a_group_and_its_members_take_no_other_member_s_look() {
    let mut s = a_shape_and_a_picture(true);
    let was = objects(&s);
    s.run("select.addObject", &json!({"index": 0})).unwrap();
    s.run("arrange.group", &json!({})).unwrap();
    let grouped = objects(&s);
    assert!(
        matches!(grouped.as_slice(), [InlineObject::Group { .. }]),
        "one group: {grouped:?}"
    );
    assert_lookless(&grouped[0]);
    s.run("arrange.ungroup", &json!({})).unwrap();
    assert_placed_only(&objects(&s), &was, "ungrouped");
}

#[test]
fn ungroup_keeps_a_hidden_member_hidden() {
    let mut s = Session::new(ew_doc::Document::new());
    s.run("document.setText", &json!({"text": "one\ntwo\nthree"}))
        .unwrap();
    s.sel = Selection::caret(s.doc.start_of(StoryRef::Body));
    s.run(
        "insert.shape",
        &json!({"kind": "rectangle", "width": 100, "height": 50}),
    )
    .unwrap();
    s.run("arrange.bounds", &json!({"page": 0, "x": 100, "y": 150}))
        .unwrap();
    s.run("select.collapse", &json!({"end": true})).unwrap();
    s.run(
        "insert.shape",
        &json!({"kind": "ellipse", "width": 60, "height": 40}),
    )
    .unwrap();
    s.run("arrange.bounds", &json!({"page": 0, "x": 300, "y": 200}))
        .unwrap();
    s.run("select.addObject", &json!({"index": 0})).unwrap();
    s.run("arrange.group", &json!({})).unwrap();
    s.doc
        .objects_mut(&|o| matches!(o, InlineObject::Group { .. }), &mut |o| {
            if let InlineObject::Group { children, .. } = o {
                children[1].obj.float_mut().unwrap().hidden = true;
            }
        });
    s.touch();
    s.run("arrange.ungroup", &json!({})).unwrap();
    let hidden: Vec<bool> = objects(&s)
        .iter()
        .map(|o| o.frame().unwrap().2.hidden)
        .collect();
    assert_eq!(
        hidden,
        [false, true],
        "the member hidden on its own stays hidden"
    );
}

#[test]
fn a_text_wrapping_break_starts_the_next_line_below_the_object() {
    let mut s = Session::new(ew_doc::Document::new());
    s.run(
        "document.setText",
        &json!({"text": "Before the break after the break"}),
    )
    .unwrap();
    s.sel = Selection::caret(s.doc.start_of(StoryRef::Body));
    s.run(
        "insert.shape",
        &json!({"kind": "rectangle", "width": 100, "height": 200}),
    )
    .unwrap();
    s.run("arrange.wrap", &json!({"wrap": "square"})).unwrap();
    // The caret after "Before the break".
    let at = Pos {
        story: StoryRef::Body,
        path: Path::top(0),
        off: OBJ_LEN + "Before the break".len(),
    };
    s.sel = Selection::caret(at);
    s.run("layout.break", &json!({"kind": "textWrapping"}))
        .unwrap();
    assert!(
        s.doc
            .plain_text(StoryRef::Body)
            .contains(ew_doc::para::TEXT_WRAP_BREAK)
    );
    let obj = s.layout().find_object(0, |_| true).unwrap();
    let lines = line_tops(&mut s);
    assert!(
        lines.len() >= 2 && lines[1] >= obj.rect.bottom() - 0.5,
        "the second line clears the shape: {lines:?} {:?}",
        obj.rect
    );
    // Saved as Word's break, read back as one.
    let back = round_trip(&s);
    assert!(
        back.para(StoryRef::Body, &Path::top(0))
            .unwrap()
            .text
            .contains(ew_doc::para::TEXT_WRAP_BREAK)
    );
}

const OBJ_LEN: usize = 3;

/// The tops of the first paragraph's lines on page 1.
fn line_tops(s: &mut Session) -> Vec<f32> {
    let layout = s.layout();
    let mut out = Vec::new();
    for item in &layout.pages[0].items {
        if let ew_doc_layout::Placed::Lines {
            y,
            para,
            l0,
            l1,
            story: StoryRef::Body,
            ..
        } = item
        {
            let base = para.lines.get(*l0).map_or(0.0, |l| l.top);
            out.extend(
                para.lines
                    .get(*l0..*l1)
                    .unwrap_or_default()
                    .iter()
                    .map(|l| y + l.top - base),
            );
        }
    }
    out
}

#[test]
fn insert_frame_and_convert_to_frame_make_framed_paragraphs() {
    let mut s = Session::new(ew_doc::Document::new());
    s.run("document.setText", &json!({"text": "framed\nnot framed"}))
        .unwrap();
    s.sel = Selection::caret(s.doc.start_of(StoryRef::Body));
    s.run("insert.frame", &json!({})).unwrap();
    let p0 = s.doc.para(StoryRef::Body, &Path::top(0)).unwrap();
    assert!(p0.props.frame.as_ref().is_some_and(|f| f.wrap == "around"));
    assert!(
        s.doc
            .para(StoryRef::Body, &Path::top(1))
            .unwrap()
            .props
            .frame
            .is_none()
    );

    let mut s = Session::new(ew_doc::Document::new());
    s.run("document.setText", &json!({"text": "body"})).unwrap();
    s.sel = Selection::caret(s.doc.start_of(StoryRef::Body));
    s.run(
        "insert.textBox",
        &json!({"text": "in the box", "width": 150, "height": 80}),
    )
    .unwrap();
    s.run("arrange.wrap", &json!({"wrap": "square"})).ok();
    s.run("shape.toFrame", &json!({})).unwrap();
    assert!(all_objects(&s).is_empty(), "the box goes");
    let framed = s.doc.para(StoryRef::Body, &Path::top(0)).unwrap();
    assert_eq!(framed.text, "in the box");
    let f = framed.props.frame.clone().unwrap();
    assert_eq!(
        (f.w, f.h, f.h_anchor.as_str(), f.v_anchor.as_str()),
        (Some(150.0), Some(80.0), "page", "page")
    );
    // One undo step brings the box back.
    s.run("edit.undo", &json!({})).unwrap();
    assert_eq!(all_objects(&s).len(), 1);
}

#[test]
fn add_text_gives_a_shape_its_own_centred_text() {
    let mut s = with_shape();
    s.run("shape.addText", &json!({})).unwrap();
    let StoryRef::Part(id) = s.sel.focus.story else {
        panic!("the caret is not in the shape")
    };
    s.run("text.insert", &json!({"text": "Label"})).unwrap();
    assert_eq!(s.doc.plain_text(StoryRef::Part(id)).trim(), "Label");
    assert_eq!(s.doc.parts[&id].body.anchor, ew_doc::props::VAlign::Center);
    // Saved with its text; a rectangle holding text reads back as a text box (the reader's rule for `wps:txbx`).
    let InlineObject::Shape { story, .. } = first_shape(&round_trip(&s)) else {
        panic!()
    };
    assert!(story.is_some());
}

#[test]
fn equation_options_are_the_documents_and_saved() {
    let mut s = Session::new(ew_doc::Document::new());
    let d = s.run("equation.optionsInfo", &json!({})).unwrap();
    assert_eq!(
        (
            d["mathFont"].clone(),
            d["naryLim"].clone(),
            d["defJc"].clone()
        ),
        (json!("Cambria Math"), json!("undOvr"), json!("centerGroup"))
    );
    s.run("equation.options", &json!({"smallFrac": true, "naryLim": "subSup", "defJc": "left", "lMargin": 18, "wrapRight": true})).unwrap();
    let back = round_trip(&s).settings.math.unwrap();
    assert!(back.small_frac && back.wrap_right && back.l_margin == 18.0);
    assert_eq!(
        (back.nary_lim, back.def_jc),
        (ew_doc::math::LimLoc::SubSup, ew_doc::math::MathJc::Left)
    );
    assert!(s.run("equation.options", &json!({"nope": 1})).is_err());
    s.run("edit.undo", &json!({})).unwrap();
    assert!(s.doc.settings.math.is_none(), "one undo step");
}
