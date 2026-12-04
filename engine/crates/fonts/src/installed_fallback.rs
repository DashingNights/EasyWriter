//! The native fallback (docs/plans/engine/font-resolution.md, "Structure" 3): the face for (characters, excluded face, bold,
//! italic) is a function of the installed set and the app's script fonts, and nothing else. It reads its query, the candidate
//! order (candidates.rs) and [`InstalledFonts`], which says nothing of what is loaded. It sits outside the `fontdb` module on
//! purpose, where the loaded faces cannot be iterated.

use std::sync::Arc;

use crate::candidates::{self, CandidateOrder, SYSTEM_FALLBACKS};
use crate::fontdb::{FontFace, InstalledFonts, closest_style};

/// A fallback's question: a face that maps every one of `chars`, other than the face `exclude`, bold and italic as asked.
pub(crate) struct FallbackQuery<'a> {
    pub(crate) chars: &'a [char],
    pub(crate) exclude: u32,
    pub(crate) bold: bool,
    pub(crate) italic: bool,
}

/// Which faces a pass of tiers 2.1 to 2.5 accepts.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Shaping {
    /// Only faces with a GSUB table: the first pass for a complex script, so syllables reorder and stack.
    Gsub,
    /// Any face.
    Any,
}

/// The fallback face for `query`, or `None` when no installed face and no script font maps its characters. In order: the
/// head families (tier 1); the script's families, the built-in faces, the user's families, the system list and every other
/// installed family (tiers 2.1 to 2.5, faces with GSUB first for a complex script); the app's script fonts among the fetched
/// faces (tier 3). Then the bold and italic step, within the found face's family.
pub(crate) fn installed_fallback(
    fonts: &InstalledFonts<'_>,
    query: &FallbackQuery<'_>,
) -> Option<Arc<FontFace>> {
    let order = candidates::candidate_order(query.chars);
    if let Some(base) = from_installed(fonts, query, &order) {
        let family = fonts.family(&base.family);
        return Some(styled(query, base, &family));
    }
    // Tier 3: asked last, so a face that is not installed answers only where every installed one failed. Its bold and
    // italic come from the fetched faces of its family.
    let script = fonts.script_fonts(query.chars);
    let mut names: Vec<&str> = script.iter().map(|f| f.family.as_str()).collect();
    names.dedup_by(|a, b| a.eq_ignore_ascii_case(b));
    names.into_iter().find_map(|name| {
        let family: Vec<Arc<FontFace>> = script
            .iter()
            .filter(|f| f.family.eq_ignore_ascii_case(name))
            .cloned()
            .collect();
        let base = first_accepted(&family, query, Shaping::Any)?;
        Some(styled(query, base, &family))
    })
}

/// Tiers 1 and 2: the first accepted installed face.
fn from_installed(
    fonts: &InstalledFonts<'_>,
    query: &FallbackQuery<'_>,
    order: &CandidateOrder,
) -> Option<Arc<FontFace>> {
    for name in &order.head {
        if let Some(face) = first_accepted(&fonts.family(name), query, Shaping::Any) {
            return Some(face);
        }
    }
    let passes: &[Shaping] = if order.complex {
        &[Shaping::Gsub, Shaping::Any]
    } else {
        &[Shaping::Any]
    };
    passes
        .iter()
        .find_map(|shaping| second_tier(fonts, query, order, *shaping))
}

/// Tiers 2.1 to 2.5, taking the faces `shaping` accepts.
fn second_tier(
    fonts: &InstalledFonts<'_>,
    query: &FallbackQuery<'_>,
    order: &CandidateOrder,
    shaping: Shaping,
) -> Option<Arc<FontFace>> {
    let mut take = |name: &str| first_accepted(&fonts.family(name), query, shaping);
    let found = order
        .script
        .iter()
        .find_map(|name| take(name))
        .or_else(|| {
            let word = order.script_name.as_deref()?;
            fonts
                .families_named(word)
                .iter()
                .find_map(|name| take(name))
        })
        .or_else(|| {
            fonts
                .built_in()
                .into_iter()
                .find(|f| accepts(f, query, shaping))
        })
        .or_else(|| fonts.user_families().iter().find_map(|name| take(name)));
    if found.is_some() || !order.search_installed {
        return found;
    }
    SYSTEM_FALLBACKS
        .iter()
        .find_map(|name| take(name))
        .or_else(|| fonts.others(query.chars, &mut take))
}

/// The first face of one family's `faces` that `query` and `shaping` accept, upright before italic, nearest to weight 400
/// first, then by style name.
fn first_accepted(
    faces: &[Arc<FontFace>],
    query: &FallbackQuery<'_>,
    shaping: Shaping,
) -> Option<Arc<FontFace>> {
    let mut order: Vec<&Arc<FontFace>> = faces.iter().collect();
    order.sort_by(|a, b| {
        a.italic
            .cmp(&b.italic)
            .then(
                (a.weight - 400.0)
                    .abs()
                    .total_cmp(&(b.weight - 400.0).abs()),
            )
            .then_with(|| a.style.to_lowercase().cmp(&b.style.to_lowercase()))
    });
    order
        .into_iter()
        .find(|f| accepts(f, query, shaping))
        .cloned()
}

/// Is `face` an answer to `query`: not the excluded face, not an instance a lookup made at run time (its style holds `{`),
/// with a GSUB table where `shaping` asks for one, and mapping every character?
fn accepts(face: &FontFace, query: &FallbackQuery<'_>, shaping: Shaping) -> bool {
    face.id() != query.exclude
        && !face.style.contains('{')
        && (shaping == Shaping::Any || face.has_layout_tables())
        && query.chars.iter().all(|c| face.covers(*c))
}

/// The bold and italic step: the face of `family` (the base face's) closest to the style asked for, when it maps the
/// characters and is not the excluded face; else `base`.
fn styled(
    query: &FallbackQuery<'_>,
    base: Arc<FontFace>,
    family: &[Arc<FontFace>],
) -> Arc<FontFace> {
    let style = match (query.bold, query.italic) {
        (false, false) => return base,
        (true, true) => "Bold Italic",
        (true, false) => "Bold",
        (false, true) => "Italic",
    };
    let faces: Vec<&Arc<FontFace>> = family.iter().collect();
    match closest_style(&faces, style) {
        Some(f) if f.id() != query.exclude && query.chars.iter().all(|c| f.covers(*c)) => f.clone(),
        _ => base,
    }
}
