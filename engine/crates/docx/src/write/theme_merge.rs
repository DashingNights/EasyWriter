//! A theme part written back as the file wrote it, with the model's changes in it.
//!
//! The model owns a theme's name, its twelve colours and its two fonts (a document's `Settings` the Latin faces alone); a
//! theme part holds much more (the format scheme that style references point at, per-script fonts, system colours, object
//! defaults, `thm15:themeFamily`). A document's reader keeps the part's bytes under `THEME_ORIG` and a deck's on its master,
//! and [`merge`] writes them back with only the model's changed values in place.

use ew_doc::Settings;
use ew_doc::props::{Rgb, ThemeFaces};

use super::settings_merge::children;
use crate::xml::esc;

/// The byte span in `text` of the first direct child `name` of the element `root` that occupies `text[span.0..span.1]`.
/// Given the element's own span only, as `children` takes the last end tag of `root` it finds.
fn child(text: &str, span: (usize, usize), root: &str, name: &str) -> Option<(usize, usize)> {
    let (_, _, kids) = children(text.get(span.0..span.1)?, root)?;
    let kid = kids.iter().find(|c| c.name == name)?;
    Some((span.0 + kid.start, span.0 + kid.end))
}

/// The span of the element reached from the root `path[0]` through the rest of `path`, each a direct child of the one before.
fn at(text: &str, path: &[&str]) -> Option<(usize, usize)> {
    path.windows(2)
        .try_fold((0, text.len()), |span, pair| match pair {
            [root, name] => child(text, span, root, name),
            _ => None,
        })
}

/// What a model holds of a theme part: its name, its colours (dk1 lt1 dk2 lt2 accent1..6 hlink folHlink) and its fonts' faces.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ThemeValues<'a> {
    pub name: &'a str,
    pub colors: &'a [Rgb],
    pub major: ThemeFaces<'a>,
    pub minor: ThemeFaces<'a>,
}

impl<'a> ThemeValues<'a> {
    fn of(settings: &'a Settings) -> ThemeValues<'a> {
        let font = |latin: &'a str| ThemeFaces {
            latin,
            ..ThemeFaces::NONE
        };
        ThemeValues {
            name: &settings.theme_name,
            colors: &settings.theme_colors,
            major: font(&settings.major_font),
            minor: font(&settings.minor_font),
        }
    }
}

/// The kept theme part `original` with the values of `settings` that differ from what the reader reads it to
/// ([`crate::drawingml::Theme::apply_to`] over `Settings::default()`), as [`merge`] writes them.
pub(super) fn merge_settings(original: &[u8], settings: &Settings) -> Option<Vec<u8>> {
    let mut was = Settings::default();
    crate::drawingml::theme_of(&crate::xml::parse(original).ok()?).apply_to(&mut was);
    merge(original, &ThemeValues::of(&was), &ThemeValues::of(settings))
}

/// The kept theme part `original` with each value of `now` that differs from `was`, what the caller's reader reads the part
/// to, written in place, byte for byte otherwise; `None` when the scanner cannot place a change, for the writer to build the
/// part instead.
pub fn merge(original: &[u8], was: &ThemeValues, now: &ThemeValues) -> Option<Vec<u8>> {
    let text = std::str::from_utf8(original).ok()?;
    let mut edits: Vec<(usize, usize, String)> = Vec::new();

    if now.name != was.name {
        let open = text.find("<a:theme")?;
        let (open_end, _, _) = children(text, "a:theme")?;
        let name = esc(now.name);
        match text.get(open..open_end)?.find(" name=\"") {
            Some(i) => {
                let start = open + i + " name=\"".len();
                let end = start + text.get(start..)?.find('"')?;
                edits.push((start, end, name));
            }
            // A `name` the scanner did not find (single quotes, a line break before it) is not written twice.
            None if crate::xml::parse(original).ok()?.attr("name").is_some() => return None,
            None => edits.push((open_end - 1, open_end - 1, format!(" name=\"{name}\""))),
        }
    }

    for (i, slot) in crate::drawingml::THEME_SLOTS.iter().enumerate() {
        let Some(color) = now.colors.get(i) else {
            continue;
        };
        if Some(color) != was.colors.get(i) {
            let tag = format!("a:{slot}");
            let (start, end) = at(text, &["a:theme", "a:themeElements", "a:clrScheme", &tag])?;
            edits.push((
                start,
                end,
                format!("<{tag}><a:srgbClr val=\"{}\"/></{tag}>", color.hex()),
            ));
        }
    }

    for (font, now, was) in [
        ("a:majorFont", now.major, was.major),
        ("a:minorFont", now.minor, was.minor),
    ] {
        for (tag, now, was) in [
            ("a:latin", now.latin, was.latin),
            ("a:ea", now.ea, was.ea),
            ("a:cs", now.cs, was.cs),
        ] {
            if now != was {
                let path = ["a:theme", "a:themeElements", "a:fontScheme", font, tag];
                let (start, end) = at(text, &path)?;
                edits.push((start, end, format!("<{tag} typeface=\"{}\"/>", esc(now))));
            }
        }
    }

    if edits.is_empty() {
        return Some(original.to_vec());
    }
    edits.sort_by_key(|e| e.0);
    let mut out = String::with_capacity(text.len());
    let mut from = 0;
    for (start, end, with) in edits {
        out.push_str(text.get(from..start)?);
        out.push_str(&with);
        from = end;
    }
    out.push_str(text.get(from..)?);
    Some(out.into_bytes())
}
