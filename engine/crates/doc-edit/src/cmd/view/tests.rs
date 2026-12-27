//! EasyWriter engine-gaps-views: Web Layout, Draft, Read Mode and Immersive Reader flow to the room `view.window` gives them,
//! and the Reader's Text Spacing and Syllables change only how the text is laid out on screen.
use super::*;
use ew_doc_layout::DocLayout;

fn doc() -> Session {
    let mut s = Session::new(ew_doc::Document::new());
    s.run("text.insert", &json!({"text": "Reading comfortably needs words with several syllables, separated generously. ".repeat(40)})).unwrap();
    s
}

fn run(s: &mut Session, id: &str, v: Value) -> Value {
    s.run(id, &v).unwrap_or_else(|e| panic!("{id}: {e}"))
}

/// The first page's lines of body text.
fn lines(l: &DocLayout) -> usize {
    l.pages[0]
        .items
        .iter()
        .map(|it| {
            if let ew_doc_layout::Placed::Lines { l0, l1, .. } = it {
                l1 - l0
            } else {
                0
            }
        })
        .sum()
}

/// The page's text column with the continuous views' margins.
fn text_column(s: &Session) -> f32 {
    s.doc.sections()[0].1.text_width() + 2.0 * s.view.web_margin
}

#[test]
fn web_layout_and_draft_flow_to_the_window_they_are_given() {
    let mut s = doc();
    run(
        &mut s,
        "view.window",
        json!({"web": 900, "read": [300, 400]}),
    );
    run(&mut s, "view.webLayout", json!({}));
    assert_eq!(s.layout().pages.len(), 1, "Web Layout has no page breaks");
    assert_eq!(s.layout().pages[0].w, 900.0);
    run(&mut s, "view.window", json!({"web": 600}));
    assert_eq!(
        s.layout().pages[0].w,
        600.0,
        "a narrower window lays it out again"
    );
    run(&mut s, "view.draft", json!({}));
    assert_eq!(
        s.layout().pages[0].w,
        text_column(&s),
        "Draft breaks lines as the printed page does"
    );
    run(&mut s, "view.window", json!({"wrap": true}));
    assert_eq!(
        s.layout().pages[0].w,
        600.0,
        "with wrap to window, Draft flows to the window"
    );
    let st = s.registry.get("view.draft").unwrap().state.unwrap()(&s);
    assert_eq!(st.0, json!(true));
    for bad in [
        json!({"web": "wide"}),
        json!({"read": [300]}),
        json!({"reader": -1}),
        json!({"web": f64::NAN}),
    ] {
        assert!(
            s.run("view.window", &bad).is_err() || bad["web"].is_null(),
            "{bad}"
        );
    }
}

#[test]
fn the_window_margin_is_the_room_round_the_text() {
    let mut s = doc();
    assert_eq!(s.view.web_margin, 18.0, "Word's Web Layout margin");
    run(&mut s, "view.webLayout", json!({}));
    run(&mut s, "view.window", json!({"margin": 40}));
    let w = s.layout().pages[0].w;
    let x = s.layout().pages[0].items.iter().find_map(|it| {
        if let ew_doc_layout::Placed::Lines { x, .. } = it {
            Some(*x)
        } else {
            None
        }
    });
    assert_eq!(
        (x, w),
        (Some(40.0), 800.0),
        "the text starts a margin in, the page keeps the window's width"
    );
    let r = run(&mut s, "view.window", json!({"margin": 500}));
    assert_eq!(
        r["margin"],
        json!(144.0),
        "a margin past two inches is clamped"
    );
    assert!(s.run("view.window", &json!({"margin": "wide"})).is_err());
}

#[test]
fn a_post_opens_in_web_layout_and_wears_its_theme() {
    let mut d = ew_doc::Document::new();
    d.settings.profile = Some(ew_doc::post::PROFILE.into());
    let mut s = Session::new(d);
    assert_eq!(
        (s.view.mode, s.view.read_mode),
        (ViewMode::Web, false),
        "a post opens as the forum shows it"
    );
    assert_eq!(
        Session::new(ew_doc::Document::new()).view.mode,
        ViewMode::Print,
        "a document opens in Print Layout"
    );
    let r = run(&mut s, "view.postTheme", json!({"light": true}));
    assert_eq!((r["light"].clone(), s.view.post_theme), (json!(true), true));
    run(&mut s, "view.postTheme", json!({}));
    assert!(!s.view.post_theme, "no value toggles it");
}

#[test]
fn read_mode_pages_to_the_screen_it_is_given() {
    let mut s = doc();
    run(&mut s, "view.readMode", json!({}));
    run(&mut s, "view.window", json!({"read": [260, 300]}));
    let l = s.layout();
    assert!(
        l.pages.len() > 1 && l.pages.iter().all(|p| p.w == 260.0 && p.h == 300.0),
        "{}",
        l.pages.len()
    );
    run(&mut s, "view.readerSpacing", json!({"value": true}));
    assert!(
        s.layout().pages.len() > l.pages.len() * 3 / 2,
        "Read Mode's Text Spacing spaces the text out too"
    );
    run(&mut s, "view.readPageColor", json!({"value": "sepia"}));
    let st = s.registry.get("view.readPageColor").unwrap().state.unwrap()(&s);
    assert_eq!(st.1, json!("sepia"));
}

#[test]
fn immersive_reader_is_a_column_with_its_own_text_options() {
    let mut s = doc();
    let original = s.doc.clone();
    run(&mut s, "view.window", json!({"web": 1200}));
    let r = run(&mut s, "view.immersiveReader", json!({}));
    assert_eq!(r["value"], json!(true));
    assert!(s.view.immersive && s.view.mode == ViewMode::Web);
    assert_eq!(
        s.layout().pages[0].w,
        text_column(&s),
        "Default keeps the page's text width"
    );
    run(&mut s, "view.window", json!({"reader": 300}));
    let plain = s.layout();
    assert_eq!(plain.pages[0].w, 300.0);
    run(&mut s, "view.readerSpacing", json!({}));
    let spaced = s.layout();
    assert!(
        lines(&spaced) > lines(&plain) && spaced.pages[0].h > plain.pages[0].h * 1.5,
        "{} {}",
        lines(&plain),
        lines(&spaced)
    );
    run(&mut s, "view.readerSpacing", json!({"value": false}));
    run(&mut s, "view.readerSyllables", json!({}));
    let split = s.layout();
    assert!(
        lines(&split) > lines(&plain),
        "the syllable dots take room: {} {}",
        lines(&plain),
        lines(&split)
    );
    let st = s
        .registry
        .get("view.immersiveReader")
        .unwrap()
        .state
        .unwrap()(&s);
    assert_eq!(
        st,
        (
            json!(true),
            json!({"spacing": false, "syllables": true, "reader": 300.0, "pageColor": "none", "lineFocus": 0})
        )
    );
    assert_eq!(s.doc, original, "the Reader leaves the document alone");
    run(&mut s, "view.webLayout", json!({}));
    assert!(!s.view.immersive, "another view ends the Reader");
    assert_eq!(s.layout().pages[0].w, 1200.0);
    run(&mut s, "view.immersiveReader", json!({"value": true}));
    run(&mut s, "view.immersiveReader", json!({"value": false}));
    assert!(!s.view.immersive && s.view.mode == ViewMode::Print);
    assert!(
        serde_json::to_value(&s.view)
            .unwrap()
            .get("immersive")
            .is_none(),
        "screen only, never saved"
    );
}

/// Super's document view lays the pages out in one row while `view.sideToSide`'s state holds, and Vertical's state is
/// the other way round; a zoom fit of its own (One Page) ends Side to Side, as the engine's `multi_page` says.
#[test]
fn side_to_side_and_vertical_state_the_page_movement() {
    let mut s = doc();
    let state = |s: &Session, id: &str| s.registry.get(id).unwrap().state.unwrap()(s).0;
    assert_eq!(
        (state(&s, "view.sideToSide"), state(&s, "view.vertical")),
        (json!(false), json!(true)),
        "a document opens with its pages top to bottom"
    );
    run(&mut s, "view.sideToSide", json!({}));
    assert_eq!(
        (state(&s, "view.sideToSide"), state(&s, "view.vertical")),
        (json!(true), json!(false))
    );
    run(&mut s, "view.vertical", json!({}));
    assert_eq!(state(&s, "view.sideToSide"), json!(false));
    run(&mut s, "view.sideToSide", json!({}));
    run(&mut s, "view.onePage", json!({}));
    assert_eq!(state(&s, "view.sideToSide"), json!(false));
}

/// "Page " and a PAGE field in the first paragraph, "Next" in the second.
fn with_a_field() -> Session {
    let mut s = Session::new(ew_doc::Document::from_text("Page \nNext"));
    s.sel = crate::Selection::caret(ew_doc::Pos::body(0, 5));
    run(
        &mut s,
        "insert.field",
        json!({"instr": "PAGE", "result": "1"}),
    );
    s
}

/// The (paragraph, from, to) of each shaded stretch.
fn pieces(s: &Session) -> Vec<(u32, usize, usize)> {
    shaded_fields(s)
        .into_iter()
        .map(|f| (f.path.0[0], f.from, f.to))
        .collect()
}

fn shading(s: &mut Session, value: &str) {
    run(s, "file.options", json!({"fieldShading": value}));
}

#[test]
fn field_shading_never_shades_nothing_and_always_every_field() {
    let mut s = with_a_field();
    shading(&mut s, "never");
    assert_eq!(pieces(&s), []);
    shading(&mut s, "always");
    assert_eq!(pieces(&s), [(0, 5, 8)], "the field's one object character");
}

#[test]
fn a_range_field_across_two_paragraphs_is_shaded_in_each() {
    use ew_doc::para::InlineObject;
    let mut d = ew_doc::Document::from_text("Page \nNext");
    let props = Default::default();
    d.insert_object(
        &ew_doc::Pos::body(0, 0),
        InlineObject::FieldStart {
            instr: "TOC".into(),
            locked: false,
            dirty: false,
        },
        &props,
    )
    .expect("the field starts");
    d.insert_object(&ew_doc::Pos::body(1, 4), InlineObject::FieldEnd, &props)
        .expect("the field ends");
    let mut s = Session::new(d);
    shading(&mut s, "always");
    assert_eq!(
        pieces(&s),
        [(0, 0, 8), (1, 0, 7)],
        "from its start to the first paragraph's end, then to its end"
    );
}

#[test]
fn when_selected_shades_the_field_the_caret_is_in_and_no_other() {
    let mut s = with_a_field();
    assert_eq!(
        s.prefs.field_shading,
        ew_doc_layout::display::FieldShading::WhenSelected,
        "Word's default"
    );
    s.sel = crate::Selection::caret(ew_doc::Pos::body(0, 6));
    assert_eq!(pieces(&s), [(0, 5, 8)]);
    s.sel = crate::Selection::caret(ew_doc::Pos::body(1, 0));
    assert_eq!(pieces(&s), []);
}

#[test]
fn file_options_sets_field_shading_and_refuses_a_value_it_does_not_know() {
    let mut s = with_a_field();
    let now = run(&mut s, "file.options", json!({"fieldShading": "always"}));
    assert_eq!(now["fieldShading"], json!("always"));
    assert_eq!(
        s.prefs.field_shading,
        ew_doc_layout::display::FieldShading::Always
    );
    assert!(
        s.run("file.options", &json!({"fieldShading": "sometimes"}))
            .is_err()
    );
    assert_eq!(
        s.prefs.field_shading,
        ew_doc_layout::display::FieldShading::Always,
        "a bad value changes nothing"
    );
}

#[test]
fn the_shaded_stretches_follow_an_edit_made_after_they_were_read() {
    let mut s = with_a_field();
    shading(&mut s, "always");
    assert_eq!(pieces(&s), [(0, 5, 8)]);
    s.sel = crate::Selection::caret(ew_doc::Pos::body(0, 0));
    run(&mut s, "text.insert", json!({"text": "x"}));
    assert_eq!(pieces(&s), [(0, 6, 9)], "the field moved one byte on");
}

/// Seven one-line paragraphs in the Reader, laid out, with the caret at the start of paragraph `block`.
fn reader_at(block: usize) -> Session {
    let mut s = Session::new(ew_doc::Document::from_text(
        "one\ntwo\nthree\nfour\nfive\nsix\nseven",
    ));
    run(&mut s, "view.immersiveReader", json!({"value": true}));
    s.layout();
    s.sel = crate::Selection::caret(ew_doc::Pos::body(block, 0));
    s
}

fn caret(s: &Session) -> ew_doc_layout::hit::Caret {
    s.last_layout()
        .expect("laid out")
        .caret(&s.sel.focus)
        .expect("the caret's line")
}

fn focus(s: &mut Session, lines: u8) -> Option<FocusBand> {
    run(s, "view.lineFocus", json!({ "value": lines }));
    line_focus_band(s)
}

fn near(a: f32, b: f32) -> bool {
    (a - b).abs() < 1e-3
}

#[test]
fn line_focus_leaves_one_three_or_five_lines_round_the_caret_undimmed() {
    let mut s = reader_at(2);
    let c = caret(&s);
    assert_eq!(focus(&mut s, 0), None, "no Line Focus, no band");
    assert_eq!(
        focus(&mut s, 1),
        Some(FocusBand {
            page: c.page,
            top: c.top,
            bottom: c.top + c.height
        }),
        "one line: the caret's"
    );
    let three = focus(&mut s, 3).expect("a band of three lines");
    assert!(
        three.page == c.page
            && near(three.top, c.top - c.height)
            && near(three.bottom, c.top + 2.0 * c.height),
        "three lines, the caret's in the middle: {three:?} {c:?}"
    );
    assert!(
        matches!(
            s.run("view.lineFocus", &json!({"value": 2})),
            Err(CmdError::Params(_))
        ),
        "two lines is no choice"
    );
    assert_eq!(s.view.line_focus, 3, "a refused value changes nothing");
    run(&mut s, "view.immersiveReader", json!({"value": false}));
    assert_eq!(line_focus_band(&s), None, "outside the Reader, no band");
}

#[test]
fn a_band_that_would_start_above_the_page_starts_at_its_top_and_keeps_its_height() {
    let mut s = reader_at(0);
    let c = caret(&s);
    assert!(
        c.top < 2.0 * c.height,
        "the first line is within two lines of the top: {c:?}"
    );
    let band = focus(&mut s, 5).expect("a band of five lines");
    assert!(
        near(band.top, (c.top - 2.0 * c.height).max(0.0)) && near(band.top, 0.0),
        "starts at the top: {band:?}"
    );
    assert!(
        near(band.bottom, 5.0 * c.height),
        "five lines high: {band:?}"
    );
}

#[test]
fn line_focus_dims_the_page_above_and_below_the_band_and_every_other_page_whole() {
    let rect = |d: &crate::render::Draw| match d {
        crate::render::Draw::Fill {
            rect,
            alpha,
            text_bg,
            ..
        } => {
            assert!(
                near(*alpha, 0.5) && *text_bg,
                "half black, painted toward black under Inverse"
            );
            (rect.x, rect.y, rect.w, rect.h)
        }
        other => panic!("a fill, not {other:?}"),
    };
    let band = FocusBand {
        page: 0,
        top: 10.0,
        bottom: 30.0,
    };
    let rects: Vec<(f32, f32, f32, f32)> = focus_dims(&band, 0, 100.0, 200.0)
        .iter()
        .map(rect)
        .collect();
    assert_eq!(
        rects,
        [(0.0, 0.0, 100.0, 10.0), (0.0, 30.0, 100.0, 170.0)],
        "above and below the band"
    );
    let other: Vec<(f32, f32, f32, f32)> = focus_dims(&band, 1, 100.0, 200.0)
        .iter()
        .map(rect)
        .collect();
    assert_eq!(
        other,
        [(0.0, 0.0, 100.0, 200.0)],
        "another page is dimmed whole"
    );
    let top = FocusBand {
        page: 0,
        top: 0.0,
        bottom: 30.0,
    };
    let below: Vec<(f32, f32, f32, f32)> =
        focus_dims(&top, 0, 100.0, 200.0).iter().map(rect).collect();
    assert_eq!(
        below,
        [(0.0, 30.0, 100.0, 170.0)],
        "nothing above a band at the top"
    );
}
