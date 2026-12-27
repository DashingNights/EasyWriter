//! The drawn charts: one picture of each kind and theme against the one kept in tests/fixtures (written by the gallery example
//! at scale 1 and looked at by a person), the real font's glyphs, and a PDF page.

use std::path::PathBuf;

use ew_chart::{Chart, ChartTheme, Grouping, Kind, draw};
use ew_doc::props::Rgb;
use ew_scene::kurbo::Size;
use ew_scene::{DisplayList, Draw, NoMedia, PaintOptions, decode_pixmap, render_list};

/// Excel's size for a new chart, as the gallery draws them.
const SIZE: Size = Size::new(360.0, 216.0);
/// A pixel differs when a channel is this far off, and a picture may have this share of its pixels differ: antialiasing
/// that moves with the rasteriser's version, not a bar, a line or a letter.
const CHANNEL: i32 = 24;
const SHARE: f64 = 0.003;

/// The gallery's file name of a kind's picture.
fn file_name(kind: Kind, theme: &str) -> String {
    let name: String = kind
        .name()
        .to_lowercase()
        .replace('%', "")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join("-");
    format!("{name}-{theme}.png")
}

fn fixtures() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests")
        .join("fixtures")
}

#[test]
fn each_kind_draws_as_its_kept_picture_in_both_themes() {
    let themes = [
        ("light", ChartTheme::LIGHT, Rgb(0xff, 0xff, 0xff)),
        ("dark", ChartTheme::DARK, Rgb(0x1a, 0x1a, 0x1a)),
    ];
    let mut off = Vec::new();
    for kind in Kind::ALL {
        for (name, theme, page) in &themes {
            let list = draw(&Chart::sample(kind), SIZE, theme);
            let on_page = DisplayList::new(list.w, list.h, Some(*page), list.layers().to_vec());
            let got = render_list(&on_page, &NoMedia, 1.0, &PaintOptions::default());
            let file = file_name(kind, name);
            let bytes =
                std::fs::read(fixtures().join(&file)).unwrap_or_else(|e| panic!("{file}: {e}"));
            let want = decode_pixmap(&bytes).unwrap_or_else(|| panic!("{file} decodes"));
            assert_eq!(
                (u32::from(want.width()), u32::from(want.height())),
                (got.width, got.height),
                "{file}: size"
            );
            let differ = want
                .data_as_u8_slice()
                .as_chunks::<4>()
                .0
                .iter()
                .zip(got.pixels.as_chunks::<4>().0)
                .filter(|(a, b)| {
                    a.iter()
                        .zip(b.iter())
                        .any(|(x, y)| (i32::from(*x) - i32::from(*y)).abs() > CHANNEL)
                })
                .count();
            let share = differ as f64 / f64::from(got.width * got.height);
            if share > SHARE {
                off.push(format!("{file}: {differ} pixels ({:.3}%)", share * 100.0));
            }
        }
    }
    assert!(
        off.is_empty(),
        "pictures that differ from their fixtures:\n{}",
        off.join("\n")
    );
}

#[test]
fn the_title_is_drawn_in_inter_semibold_and_the_axes_in_inter() {
    let list = draw(
        &Chart::sample(Kind::Column(Grouping::Standard)),
        SIZE,
        &ChartTheme::LIGHT,
    );
    let runs: Vec<(String, String, String)> = list.layers()[0]
        .items
        .iter()
        .filter_map(|d| match d {
            Draw::Glyphs { face, text, .. } => {
                Some((text.clone(), face.family.clone(), face.style.clone()))
            }
            _ => None,
        })
        .collect();
    let find = |t: &str| {
        runs.iter()
            .find(|r| r.0 == t)
            .unwrap_or_else(|| panic!("no run {t:?} in {runs:?}"))
    };
    let title = find("Clustered Column");
    assert_eq!(
        (title.1.as_str(), title.2.as_str()),
        ("Inter", "SemiBold"),
        "the title"
    );
    let tick = find("400");
    assert_eq!(
        (tick.1.as_str(), tick.2.as_str()),
        ("Inter", "Regular"),
        "a tick"
    );
    assert_eq!(list.paper, None, "no paper: the card draws itself");
    assert_eq!((list.w, list.h), (360.0, 216.0));
}

#[test]
fn a_chart_makes_a_pdf_page_through_export_lists() {
    let lists: Vec<DisplayList> = [Kind::Pie, Kind::Line(ew_chart::Markers::Shown)]
        .into_iter()
        .map(|k| draw(&Chart::sample(k), SIZE, &ChartTheme::LIGHT))
        .collect();
    let pdf = ew_pdf::export_lists(&lists, &NoMedia).expect("a PDF of two charts");
    assert!(pdf.starts_with(b"%PDF"), "a PDF");
}

#[test]
fn a_label_inter_lacks_is_drawn_in_a_font_that_has_it() {
    // Inter lacks the full block U+2588, which the compiled-in JetBrains Mono has.
    const HOLED: &str = "a\u{2588}b";
    let mut chart = Chart::sample(Kind::Column(Grouping::Standard));
    chart.title = Some(HOLED.to_owned());
    chart.axes.value.title = Some(HOLED.to_owned());
    let list = draw(&chart, SIZE, &ChartTheme::LIGHT);
    let items = &list.layers()[0].items;
    let (mut title, mut turned): (Vec<&Draw>, Vec<&Draw>) = (Vec::new(), Vec::new());
    for item in items {
        match item {
            Draw::Glyphs { size: 12.0, .. } => title.push(item),
            Draw::Turned { items, .. } => turned.extend(items),
            _ => {}
        }
    }
    for (what, runs, style) in [
        ("title", title, "SemiBold"),
        ("axis title", turned, "Regular"),
    ] {
        let mut shown = String::new();
        let mut pens = Vec::new();
        for run in runs {
            let Draw::Glyphs {
                face, glyphs, text, ..
            } = run
            else {
                panic!("the {what} is text: {run:?}");
            };
            assert!(
                glyphs.iter().all(|g| g.0 != 0),
                "the {what}'s {text:?} is drawn in {face:?} with a missing glyph"
            );
            if text.contains(['a', 'b']) {
                assert_eq!(
                    (face.family.as_str(), face.style.as_str()),
                    ("Inter", style),
                    "the {what}'s {text:?}"
                );
            }
            shown.push_str(text);
            pens.extend(glyphs.iter().map(|g| g.1));
        }
        assert_eq!(shown, HOLED, "the {what}");
        assert!(pens.is_sorted_by(|a, b| a < b), "the pens rise: {pens:?}");
    }
}
