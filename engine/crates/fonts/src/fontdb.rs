//! Font database: bundled OFL fonts, user fonts, the installed system fonts (cataloged the first
//! time a lookup needs them, native only), outline cache.

use std::collections::HashMap;
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, RwLock};

use kurbo::BezPath;
use skrifa::instance::{Location, LocationRef, Size};
use skrifa::outline::{
    DrawSettings, Engine, Hinting, HintingInstance, HintingOptions, OutlinePen, Target,
};
use skrifa::raw::FileRef;
use skrifa::string::StringId;
use skrifa::{GlyphId, MetadataProvider};

pub(crate) mod user;
pub use user::{
    FONT_FILE_EXTS, FontFormat, Installed, MAX_FONT_FILE_BYTES, UserFont, UserFontError,
    decode_font_file, is_font_file_name, sniff,
};

mod catalog;
mod changes;
pub(crate) use changes::note_used;
pub use changes::{FALLBACK_USE, MissingFamily, track_families};
mod face;
mod fallback;
mod fallback_data;
#[cfg(not(target_arch = "wasm32"))]
mod installed_fonts;
#[cfg(not(target_arch = "wasm32"))]
pub(crate) use installed_fonts::InstalledFonts;
mod lookup;
#[cfg(not(target_arch = "wasm32"))]
pub(crate) use lookup::closest_style;
mod names;
mod scope;
pub(crate) use scope::note_named;
pub use scope::{
    drop_font_scope, enter_font_scope, font_scope_count, font_scope_grew, font_scope_names,
    set_script_fonts,
};

use face::{BUNDLED, FontBytes};
pub use face::{FALLBACK_FAMILY, FaceRef, FontFace, Source, bundled};
#[cfg(not(target_arch = "wasm32"))]
use fallback_data::{CoverageIndex, SysFallback};
use fallback_data::{FallbackCache, RunFallbackCache};
#[cfg(test)]
use fallback_data::{RUN_FALLBACK_CACHE_CHARS, coverage_ranges, ranges_hold};
#[cfg(not(target_arch = "wasm32"))]
use names::CatalogEntry;
#[cfg(not(target_arch = "wasm32"))]
pub(crate) use names::face_names;
pub use names::{LocalName, base_style, name_language_matches, system_font_dirs};
use names::{MAX_FILE_FACES, enumerate_faces, make_face};
#[cfg(test)]
use names::{file_face_names, font_faces, mini_font, name};
#[cfg(test)]
pub(crate) use names::{last_resort_face, legacy_family};

/// Process-wide font database.
pub struct FontDb {
    faces: RwLock<Vec<Arc<FontFace>>>,
    outlines: Mutex<HashMap<(u32, u32), Arc<BezPath>>>,
    /// Fallback faces found per (character, excluded face, bold, italic), valid while their [`fallback_data::Stamp`] holds:
    /// the font generation and the catalog scan natively with the system fallback on, else the loaded face count. Layout asks
    /// once per uncovered character, and a search walks many faces, so without this text in a script the requested font lacks
    /// (Thai, #59) got slower with every font loaded.
    fallbacks: RwLock<FallbackCache>,
    run_fallbacks: RwLock<RunFallbackCache>,
    #[cfg(not(target_arch = "wasm32"))]
    catalog: RwLock<Vec<CatalogEntry>>,
    /// Fonts the user added at run time, and the folder they are stored in (#582).
    user: RwLock<user::UserFonts>,
    /// Bumped whenever user fonts are added or removed ([`FontDb::generation`]).
    generation: AtomicU64,
    /// Which families changed at which generation, and which lookups missed (EasyWriter patch).
    changes: Mutex<changes::Changes>,
    /// The folders the system font scan reads (the platform's font folders for [`FontDb::global`]).
    #[cfg_attr(target_arch = "wasm32", allow(dead_code))]
    font_dirs: Vec<std::path::PathBuf>,
    /// Set once the font folders have been scanned. Lookups by family name wait for the first
    /// scan, so what they find doesn't depend on what ran before them.
    #[cfg(not(target_arch = "wasm32"))]
    cataloged: std::sync::OnceLock<()>,
    /// Held while an installed family's files load, so two lookups don't load it twice.
    #[cfg(not(target_arch = "wasm32"))]
    loading: Mutex<()>,
    /// The names (in lower case) [`FontDb::face`] has loaded every installed family of, or found none for, each with the
    /// catalog scan it read: a lookup of a name in it is a hash lookup. A name goes in only once its families' faces are in.
    #[cfg(not(target_arch = "wasm32"))]
    materialised: RwLock<HashMap<String, u32>>,
    /// Whether the system fallback is on: natively, a fallback then chooses from the installed fonts.
    #[cfg(not(target_arch = "wasm32"))]
    sys: Mutex<SysFallback>,
    /// The characters each installed font file maps, read the first time a fallback search needs that file, and the files
    /// loaded. Held while a search finds its next file (reading it under the lock, so two searches never read a file twice),
    /// never while a family loads (lock order: `loading`, then `coverage`, then the faces lock).
    #[cfg(not(target_arch = "wasm32"))]
    coverage: Mutex<CoverageIndex>,
    /// Counts the font folder scans, so the coverage index notices a rescan.
    #[cfg(not(target_arch = "wasm32"))]
    catalog_gen: AtomicU32,
}

/// The process-wide database ([`FontDb::global`], [`FontDb::init_global`]).
static GLOBAL: std::sync::OnceLock<FontDb> = std::sync::OnceLock::new();

impl FontDb {
    /// A database holding the bundled fonts, then the craft-fonts Japanese faces (Mincho first,
    /// so they are the fallback for Japanese text after the requested and bundled fonts), then the
    /// other craft-fonts faces: Simplified Chinese, for the ideographs the Japanese fonts lack, and
    /// Arabic, so Arabic and Persian text draws without system fonts (#1652) (all empty without
    /// `CRAFT_FONTS_DIR`), whose system font scan reads `font_dirs`.
    pub fn with_font_dirs(font_dirs: Vec<std::path::PathBuf>) -> Self {
        let mut faces = Vec::new();
        let others = crate::CRAFT_FONTS
            .iter()
            .filter(|f| !f.scripts.contains(&"Jpan"));
        let craft = crate::japanese_document_fonts()
            .into_iter()
            .chain(others)
            .map(|f| f.bytes);
        for data in BUNDLED.iter().copied().chain(craft) {
            for f in enumerate_faces(data, MAX_FILE_FACES) {
                if let Some(mut face) = make_face(
                    FontBytes::Static(data),
                    Source::BuiltIn,
                    f.index,
                    f.family,
                    f.style,
                    f.legacy,
                    f.coords,
                ) {
                    face.local_names = f.local;
                    faces.push(Arc::new(face));
                }
            }
        }
        Self {
            faces: RwLock::new(faces),
            outlines: Mutex::new(HashMap::new()),
            fallbacks: RwLock::new(FallbackCache::default()),
            run_fallbacks: RwLock::new(RunFallbackCache::default()),
            #[cfg(not(target_arch = "wasm32"))]
            catalog: RwLock::new(Vec::new()),
            user: RwLock::new(user::UserFonts::default()),
            generation: AtomicU64::new(0),
            changes: Mutex::new(changes::Changes::default()),
            font_dirs,
            #[cfg(not(target_arch = "wasm32"))]
            cataloged: std::sync::OnceLock::new(),
            #[cfg(not(target_arch = "wasm32"))]
            loading: Mutex::new(()),
            #[cfg(not(target_arch = "wasm32"))]
            materialised: RwLock::new(HashMap::new()),
            #[cfg(not(target_arch = "wasm32"))]
            sys: Mutex::new(SysFallback { enabled: true }),
            #[cfg(not(target_arch = "wasm32"))]
            coverage: Mutex::new(CoverageIndex::default()),
            #[cfg(not(target_arch = "wasm32"))]
            catalog_gen: AtomicU32::new(0),
        }
    }

    /// Enable or disable the system-font fallback (native only; on by default): on, a character the requested font lacks
    /// falls back to the installed fonts (docs/plans/engine/font-resolution.md); off, to the loaded faces.
    pub fn set_system_fallback(&self, on: bool) {
        #[cfg(not(target_arch = "wasm32"))]
        {
            self.sys
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .enabled = on;
        }
        // Misses remembered while it was off may be found now.
        *self
            .fallbacks
            .write()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = FallbackCache::default();
        *self
            .run_fallbacks
            .write()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = RunFallbackCache::default();
        #[cfg(target_arch = "wasm32")]
        let _ = on;
    }

    /// Process-wide database: the bundled fonts, then the installed system fonts, cataloged the
    /// first time a lookup by family name needs them (or ahead of time by
    /// [`FontDb::scan_in_background`]).
    pub fn global() -> &'static FontDb {
        GLOBAL.get_or_init(|| FontDb::with_font_dirs(system_font_dirs()))
    }

    /// Makes the process-wide database read `font_dirs` instead of the system's font folders, and fall back for missing
    /// characters only to loaded faces when `font_dirs` is empty: a process that lays documents out as a device without
    /// installed fonts would (the driver's `SUPER_DRIVER_NO_SYSTEM_FONTS`, the cross-device tests). Only before the first
    /// [`FontDb::global`]: false, and nothing changes, after it.
    pub fn init_global(font_dirs: Vec<std::path::PathBuf>) -> bool {
        let none = font_dirs.is_empty();
        let set = GLOBAL.set(FontDb::with_font_dirs(font_dirs)).is_ok();
        if set && none {
            Self::global().set_system_fallback(false);
        }
        set
    }

    fn read_faces(&self) -> std::sync::RwLockReadGuard<'_, Vec<Arc<FontFace>>> {
        self.faces
            .read()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// The system font catalog, scanned first if it hasn't been yet.
    #[cfg(not(target_arch = "wasm32"))]
    fn read_catalog(&self) -> std::sync::RwLockReadGuard<'_, Vec<CatalogEntry>> {
        self.ensure_catalog();
        self.catalog
            .read()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }
}

#[cfg(test)]
pub(crate) mod tests;
