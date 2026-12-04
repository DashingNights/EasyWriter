//! Writes one picture of every boilerplate in both themes: `cargo run -p ew-chart --example gallery -- <folder> <scale>`.
//! At scale 1 they are the test fixtures (tests/fixtures); at 2 they are the pictures a person reads. Each picture is the chart
//! at Excel's default size (360 by 216 pt) on its theme's page (`--background` of the sheet: white, and #1a1a1a in the dark).

use std::path::PathBuf;

use ew_chart::{Chart, ChartTheme, Kind, draw};
use ew_doc::props::Rgb;
use ew_scene::kurbo::Size;
use ew_scene::{DisplayList, NoMedia, PaintOptions, render_list};

/// Excel's size for a new chart (the probe's `width` and `height`).
const SIZE: Size = Size::new(360.0, 216.0);

/// The file name of a kind's picture: its name in lower case with dashes, then the theme.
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

fn main() {
    let mut args = std::env::args().skip(1);
    let Some(folder) = args.next().map(PathBuf::from) else {
        eprintln!("usage: gallery <folder> [scale]");
        std::process::exit(2);
    };
    let scale: f32 = args.next().and_then(|s| s.parse().ok()).unwrap_or(1.0);
    if let Err(e) = std::fs::create_dir_all(&folder) {
        eprintln!("cannot make {}: {e}", folder.display());
        std::process::exit(1);
    }
    let themes = [
        ("light", ChartTheme::LIGHT, Rgb(0xff, 0xff, 0xff)),
        ("dark", ChartTheme::DARK, Rgb(0x1a, 0x1a, 0x1a)),
    ];
    for kind in Kind::ALL {
        for (name, theme, page) in &themes {
            let list = draw(&Chart::sample(kind), SIZE, theme);
            let on_page = DisplayList::new(list.w, list.h, Some(*page), list.layers().to_vec());
            let png = render_list(&on_page, &NoMedia, scale, &PaintOptions::default()).to_png();
            let path = folder.join(file_name(kind, name));
            if let Err(e) = std::fs::write(&path, png) {
                eprintln!("cannot write {}: {e}", path.display());
                std::process::exit(1);
            }
        }
    }
    println!(
        "wrote {} pictures to {}",
        Kind::ALL.len() * themes.len(),
        folder.display()
    );
}
