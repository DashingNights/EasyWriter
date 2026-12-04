use super::face::{FALLBACK_FAMILY, FontFace, Source};
use super::scope::{Eligible, reachable};
use super::{Arc, HashMap};
#[cfg(not(target_arch = "wasm32"))]
use super::{FileRef, MetadataProvider};

#[cfg(not(target_arch = "wasm32"))]
#[derive(Default)]
pub(super) struct SysFallback {
    pub(super) enabled: bool,
}

/// Installed font files larger than this are not searched for fallback characters.
#[cfg(not(target_arch = "wasm32"))]
const SYS_FALLBACK_MAX_FILE: u64 = 40 << 20;

/// Which characters each cataloged font file maps (#605). Before it, every distinct character no
/// loaded font covered read and parsed every installed font file again: 500 distinct Tangut
/// characters froze the app for most of a minute. Now each file is read once, when a search
/// first gets to it, and later searches answer from its ranges, reading only a file that matches.
#[cfg(not(target_arch = "wasm32"))]
#[derive(Default)]
pub(super) struct CoverageIndex {
    /// The catalog scan the file list was taken from (`None` until the first search).
    pub(super) generation: Option<u32>,
    /// The cataloged font files, sorted.
    pub(super) files: Vec<IndexedFile>,
    /// Font files read to index them, each at most once (materialising a family reads its files apart from this count).
    pub(super) reads: usize,
    /// Files whose faces are loaded ([`FontDb::load_cataloged`], also for a fallback search's family), whether or not they
    /// are indexed yet, each marked only once its faces are in: none loads a second time.
    pub(super) loaded: std::collections::HashSet<std::path::PathBuf>,
}

#[cfg(not(target_arch = "wasm32"))]
pub(super) struct IndexedFile {
    pub(super) path: std::path::PathBuf,
    /// The code points the file's faces map, as sorted, disjoint inclusive ranges (`None` until
    /// the file is read; empty when it can't be read or is too large).
    pub(super) ranges: Option<Box<[(u32, u32)]>>,
}

/// Does `ranges` (sorted, disjoint, inclusive) hold `cp`?
#[cfg(not(target_arch = "wasm32"))]
pub(super) fn ranges_hold(ranges: &[(u32, u32)], cp: u32) -> bool {
    let i = ranges.partition_point(|r| r.1 < cp);
    ranges.get(i).is_some_and(|r| r.0 <= cp)
}

/// The code points mapped by the faces of `data` (a font file or collection), as sorted,
/// disjoint, inclusive ranges. Bounded however damaged the file: at most 256 faces, a budget of
/// mappings read across them, and a cap on the ranges kept.
#[cfg(not(target_arch = "wasm32"))]
pub(super) fn coverage_ranges(data: &[u8]) -> Box<[(u32, u32)]> {
    const MAX_FACES: u32 = 256;
    const MAX_MAPPINGS: usize = 4 * 0x11_0000;
    const MAX_RANGES: usize = 1 << 17;
    fn compact(r: &mut Vec<(u32, u32)>) {
        r.sort_unstable();
        let mut out: Vec<(u32, u32)> = Vec::with_capacity(r.len());
        for &(s, e) in r.iter() {
            match out.last_mut() {
                Some(last) if s <= last.1.saturating_add(1) => last.1 = last.1.max(e),
                _ => out.push((s, e)),
            }
        }
        *r = out;
    }
    let count = match FileRef::new(data) {
        Ok(FileRef::Font(_)) => 1,
        Ok(FileRef::Collection(c)) => c.len().min(MAX_FACES),
        Err(_) => 0,
    };
    let mut ranges: Vec<(u32, u32)> = Vec::new();
    let mut budget = MAX_MAPPINGS;
    'faces: for i in 0..count {
        let Ok(f) = skrifa::FontRef::from_index(data, i) else {
            continue;
        };
        for (cp, _) in f.charmap().mappings() {
            budget = match budget.checked_sub(1) {
                Some(b) => b,
                None => break 'faces,
            };
            match ranges.last_mut() {
                Some(last) if last.1.checked_add(1) == Some(cp) => last.1 = cp,
                Some(last) if last.0 <= cp && cp <= last.1 => {}
                _ => {
                    if ranges.len() >= MAX_RANGES {
                        compact(&mut ranges);
                        if ranges.len() >= MAX_RANGES {
                            break 'faces;
                        }
                    }
                    ranges.push((cp, cp));
                }
            }
        }
    }
    compact(&mut ranges);
    ranges.into_boxed_slice()
}

/// An installed font file's bytes, `None` when it can't be read or is larger than
/// [`SYS_FALLBACK_MAX_FILE`] (also when it grew past that since it was cataloged).
#[cfg(not(target_arch = "wasm32"))]
pub(super) fn read_fallback_file(path: &std::path::Path) -> Option<Vec<u8>> {
    use std::io::Read;
    let file = std::fs::File::open(path).ok()?;
    if file.metadata().ok()?.len() > SYS_FALLBACK_MAX_FILE {
        return None;
    }
    let mut data = Vec::new();
    file.take(SYS_FALLBACK_MAX_FILE + 1)
        .read_to_end(&mut data)
        .ok()?;
    (data.len() as u64 <= SYS_FALLBACK_MAX_FILE).then_some(data)
}

/// What a cached fallback answer stays valid for: the inputs the search that chose it read.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Stamp {
    /// Over the installed set (native with the system fallback on): the font generation, which every given or user font moves,
    /// and the catalog scan. Materialising an installed family moves neither, and changes no answer.
    #[cfg_attr(
        target_arch = "wasm32",
        expect(dead_code, reason = "the web has no installed fonts")
    )]
    Installed { generation: u64, scan: u32 },
    /// Over the loaded faces: their count, and the font scope the search ran in (scope.rs), `None` without one.
    Loaded {
        faces: usize,
        scope: Option<(u64, u32)>,
    },
}

/// What a fallback for one character is keyed by: the character, the excluded face, bold, italic. Over the loaded faces bold
/// and italic are false: the entry is the base face, and the bold and italic step runs after it.
pub(super) type FallbackKey = (char, u32, bool, bool);

#[derive(Default)]
pub(super) struct FallbackCache {
    /// What the entries were chosen under, `None` before the first.
    pub(super) stamp: Option<Stamp>,
    pub(super) map: HashMap<FallbackKey, Option<Arc<FontFace>>>,
}

/// What a run-level fallback lookup is keyed by: sorted, deduplicated chars, excluded face, bold, italic.
pub(super) type RunFallbackKey = (Vec<char>, u32, bool, bool);

/// [`FontDb::fallback_for_run`] results: (sorted, deduplicated chars, excluded face, bold,
/// italic) → face, valid while the [`Stamp`] is `stamp`.
#[derive(Default)]
pub(super) struct RunFallbackCache {
    pub(super) stamp: Option<Stamp>,
    /// Chars held in the keys (bounds memory: hostile runs can be long).
    pub(super) chars: usize,
    pub(super) map: HashMap<RunFallbackKey, Option<Arc<FontFace>>>,
}

/// Most cached run-level fallbacks, and most chars in their keys, before the cache is reset.
pub(super) const RUN_FALLBACK_CACHE_MAX: usize = 4096;

pub(super) const RUN_FALLBACK_CACHE_CHARS: usize = 1 << 20;

/// Loaded faces other than `exclude`, in fallback order: the `preferred` families first
/// ([`crate::candidates::preferred_families`]: for right-to-left text the fonts made for the script, so a word isn't split
/// across fonts, which breaks Arabic joining); for a complex-script character `complex` (Thai, Myanmar…) faces with OpenType
/// layout tables, the script's own families first, as the per-character fallback ranks them; then the fallback family,
/// upright, nearest to regular weight; ties by [`loaded_tie`]. With a fallback scope `ok` (scope.rs), only the faces it
/// reaches.
pub(super) fn fallback_order<'a>(
    faces: &'a [Arc<FontFace>],
    exclude: u32,
    preferred: &[&str],
    complex: Option<char>,
    ok: Option<&Eligible>,
) -> Vec<&'a Arc<FontFace>> {
    let mut order: Vec<&Arc<FontFace>> = reachable(faces, ok).filter(|f| f.id != exclude).collect();
    let rank = |f: &FontFace| {
        preferred
            .iter()
            .position(|n| f.family.eq_ignore_ascii_case(n))
            .unwrap_or(preferred.len())
    };
    let shaping = |f: &FontFace| match complex {
        Some(c) => (!f.has_layout_tables(), crate::fallback_rank(c, &f.family)),
        None => (false, 0),
    };
    order.sort_by_cached_key(|f| {
        (
            rank(f),
            shaping(f),
            !f.family.eq_ignore_ascii_case(FALLBACK_FAMILY),
            f.italic,
            (f.weight - 400.0).abs() as i32,
            loaded_tie(f, ok),
        )
    });
    order
}

/// The last key of a fallback order over loaded faces, so that no tie breaks by load order: in a font scope its class and the
/// name ([`Eligible::tie`]); without one, built-in faces first in their own order (they always load first), then the others
/// by family and style.
pub(super) fn loaded_tie(f: &FontFace, ok: Option<&Eligible>) -> (u8, String, String) {
    match ok {
        Some(e) => e.tie(f),
        None if f.source == Source::BuiltIn => (0, String::new(), String::new()),
        None => (1, f.family.to_lowercase(), f.style.to_lowercase()),
    }
}

pub(super) const FALLBACK_CACHE_MAX: usize = 20_000;
