use super::changes::FALLBACK_USE;
use super::face::{FALLBACK_FAMILY, FontFace};
use super::fallback_data::{
    FALLBACK_CACHE_MAX, FallbackKey, RUN_FALLBACK_CACHE_CHARS, RUN_FALLBACK_CACHE_MAX, Stamp,
    fallback_order, loaded_tie,
};
#[cfg(not(target_arch = "wasm32"))]
use super::installed_fonts::InstalledFonts;
use super::scope::{Eligible, reachable};
use super::{Arc, FontDb};
use crate::candidates::{CIRCLE, CIRCLE_FAMILY, preferred_families};
#[cfg(not(target_arch = "wasm32"))]
use crate::installed_fallback::{FallbackQuery, installed_fallback};

/// Which faces a fallback chooses from, and so what its cached answers stay valid for.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Route {
    /// Native with the system fallback on: the installed set and the app's script fonts (installed_fallback.rs), whatever
    /// is loaded. No font scope applies here.
    #[cfg(not(target_arch = "wasm32"))]
    Installed,
    /// The loaded faces: those a font scope reaches (`Some`, scope.rs), or, natively with the system fallback off and no
    /// scope, all of them.
    Loaded(Option<(u64, u32)>),
}

impl FontDb {
    /// The face a character the requested font lacks falls back to (see [`Self::fallback_styled`]).
    pub fn fallback_for(&self, c: char, exclude: u32) -> Option<Arc<FontFace>> {
        self.fallback_styled(c, exclude, false, false)
    }

    /// The face `c` falls back to when the face `exclude` lacks it, bold and/or italic of the chosen family where it has them
    /// (so bold Persian text in a font without Persian letters stays bold). Natively with the system fallback on, a function
    /// of the installed fonts and the app's script fonts, never of what loaded first (docs/plans/engine/font-resolution.md);
    /// in a font scope (the web, a driven desktop without system fonts), the loaded faces it reaches.
    pub fn fallback_styled(
        &self,
        c: char,
        exclude: u32,
        bold: bool,
        italic: bool,
    ) -> Option<Arc<FontFace>> {
        // A paragraph that falls back lays out again when any font arrives; a character nothing
        // covers asks the app for its script's font (EasyWriter patch, CHANGES.md).
        super::changes::note_used(FALLBACK_USE);
        let route = self.route();
        // Over the loaded faces the cache holds the base face, and the bold and italic step runs after it.
        let loaded = matches!(route, Route::Loaded(_));
        let key = if loaded {
            (c, exclude, false, false)
        } else {
            (c, exclude, bold, italic)
        };
        let Some(found) = self.cached_fallback(route, key) else {
            // A scoped document reports its scripts itself (scope.rs).
            if !matches!(route, Route::Loaded(Some(_))) {
                self.note_missing_script(c);
            }
            return None;
        };
        Some(if loaded {
            self.styled_by_name(found, &[c], exclude, bold, italic)
        } else {
            found
        })
    }

    /// Where fallbacks choose from now.
    fn route(&self) -> Route {
        #[cfg(not(target_arch = "wasm32"))]
        if self
            .sys
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .enabled
        {
            return Route::Installed;
        }
        Route::Loaded(self.scope_key())
    }

    /// What answers chosen on `route` now stay valid for.
    fn stamp(&self, route: Route) -> Stamp {
        match route {
            #[cfg(not(target_arch = "wasm32"))]
            Route::Installed => Stamp::Installed {
                generation: self.generation(),
                scan: self.catalog_gen.load(super::Ordering::Acquire),
            },
            Route::Loaded(scope) => Stamp::Loaded {
                faces: self.read_faces().len(),
                scope,
            },
        }
    }

    /// The installed fallback for `chars` (native, the system fallback on).
    #[cfg(not(target_arch = "wasm32"))]
    fn installed(
        &self,
        chars: &[char],
        exclude: u32,
        bold: bool,
        italic: bool,
    ) -> Option<Arc<FontFace>> {
        let query = FallbackQuery {
            chars,
            exclude,
            bold,
            italic,
        };
        installed_fallback(&InstalledFonts(self), &query)
    }

    /// The fallback search for `key`, cached while its [`Stamp`] holds.
    fn cached_fallback(&self, route: Route, key: FallbackKey) -> Option<Arc<FontFace>> {
        let stamp = self.stamp(route);
        {
            let cache = self
                .fallbacks
                .read()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            if cache.stamp == Some(stamp)
                && let Some(hit) = cache.map.get(&key)
            {
                return hit.clone();
            }
        }
        let found = match route {
            #[cfg(not(target_arch = "wasm32"))]
            Route::Installed => self.installed(&[key.0], key.1, key.2, key.3),
            Route::Loaded(_) => self.search_fallback(key.0, key.1),
        };
        // Fonts that changed during the search (another thread added some) may change the answer: it is returned but not kept.
        if self.stamp(route) != stamp {
            return found;
        }
        // ponytail: one cache for every scope, cleared when the worker turns to another session; a cache per scope if
        // switching between sessions shows up in the bench.
        let mut cache = self
            .fallbacks
            .write()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if cache.stamp != Some(stamp) || cache.map.len() >= FALLBACK_CACHE_MAX {
            cache.map.clear();
            cache.stamp = Some(stamp);
        }
        cache.map.insert(key, found.clone());
        found
    }

    /// The fallback face for `c` among the loaded faces (a font scope's, or all of them natively with the system fallback
    /// off).
    fn search_fallback(&self, c: char, exclude: u32) -> Option<Arc<FontFace>> {
        let ok = self.eligible(&[c]);
        if let Some(e) = &ok {
            self.report_scripts(&[c], e, exclude);
        }
        self.circle_fallback(c, exclude, ok.as_ref())
            .or_else(|| self.loaded_fallback(c, exclude, ok.as_ref()))
    }

    fn circle_fallback(
        &self,
        c: char,
        exclude: u32,
        ok: Option<&Eligible>,
    ) -> Option<Arc<FontFace>> {
        if c != CIRCLE {
            return None;
        }
        self.find(CIRCLE_FAMILY, "Regular")
            .filter(|f| f.id != exclude && f.covers(c) && ok.is_none_or(|e| e.class(f).is_some()))
    }

    /// The best loaded face covering `c` (of those a fallback scope `ok` reaches).
    fn loaded_fallback(
        &self,
        c: char,
        exclude: u32,
        ok: Option<&Eligible>,
    ) -> Option<Arc<FontFace>> {
        let faces = self.read_faces();
        let mut order: Vec<&Arc<FontFace>> =
            reachable(&faces, ok).filter(|f| f.id != exclude).collect();
        // Right-to-left letters prefer a font made for the script, so a word isn't split across
        // fonts (that breaks Arabic joining), and Han ideographs Word's font ([`preferred_families`]). Emoji prefer a
        // colour emoji font.
        let preferred = preferred_families(&[c]);
        let rank = |f: &FontFace| {
            if !preferred.is_empty() {
                preferred
                    .iter()
                    .position(|n| f.family.eq_ignore_ascii_case(n))
                    .unwrap_or(preferred.len())
            } else if crate::is_emoji(c) {
                crate::fallback_rank(c, &f.family)
            } else {
                0
            }
        };
        // Complex scripts (Myanmar, Khmer, Indic…): a font with OpenType layout tables, preferring
        // the script's own families, so syllables reorder and stack (#604).
        let complex = crate::needs_layout_tables(c);
        let shaping = |f: &FontFace| {
            if complex {
                (!f.has_layout_tables(), crate::fallback_rank(c, &f.family))
            } else {
                (false, 0)
            }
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
        order.into_iter().find(|f| f.covers(c)).cloned()
    }

    /// The bold and/or italic face of `base`'s family by name, when it maps `chars` and is not `exclude`; else `base`. The
    /// fallback over the loaded faces takes its style so (the installed fallback has its own step, installed_fallback.rs).
    fn styled_by_name(
        &self,
        base: Arc<FontFace>,
        chars: &[char],
        exclude: u32,
        bold: bool,
        italic: bool,
    ) -> Arc<FontFace> {
        let style = match (bold, italic) {
            (false, false) => return base,
            (true, true) => "Bold Italic",
            (true, false) => "Bold",
            (false, true) => "Italic",
        };
        let styled = self.face(&base.family, style);
        if styled.family.eq_ignore_ascii_case(&base.family)
            && chars.iter().all(|c| styled.covers(*c))
            && styled.id != exclude
        {
            styled
        } else {
            base
        }
    }

    /// One fallback face for a run: the first face in the fallback order that covers **every**
    /// given character, so a whole run draws in a single face instead of mixing faces character
    /// by character. East Asian runs: a bundled Japanese Mincho for JIS-covered ideographs beside
    /// a Simplified-Chinese sans for the rest. A missing Thai font (#1549): the Thai letters in
    /// one face and the Latin letters and digits beside them in another, at another size; a Thai
    /// face covers them all, so the run is given every character, Latin ones included.
    /// Complex-script characters prefer the script's own families with OpenType layout tables, as
    /// [`Self::fallback_for`] does, and natively with the system fallback on the face is a function of the installed fonts
    /// and the app's script fonts, as there. `None` when no single face covers them all, and the caller keeps the
    /// per-character fallback.
    ///
    /// Cached per (character set, excluded face, bold, italic) while the fonts it chose from stay the same, like
    /// [`Self::fallback_for`], so relayout doesn't repeat the search.
    pub fn fallback_for_run(
        &self,
        chars: &[char],
        exclude: u32,
        bold: bool,
        italic: bool,
    ) -> Option<Arc<FontFace>> {
        if chars.is_empty() {
            return None;
        }
        super::changes::note_used(FALLBACK_USE);
        let mut set: Vec<char> = chars.to_vec();
        set.sort_unstable();
        set.dedup();
        let key = (set, exclude, bold, italic);
        let route = self.route();
        let stamp = self.stamp(route);
        {
            let cache = self
                .run_fallbacks
                .read()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            if cache.stamp == Some(stamp)
                && let Some(hit) = cache.map.get(&key)
            {
                return hit.clone();
            }
        }
        let found = match route {
            #[cfg(not(target_arch = "wasm32"))]
            Route::Installed => self.installed(&key.0, exclude, bold, italic),
            Route::Loaded(_) => self.search_run(&key.0, exclude, bold, italic),
        };
        // As in `cached_fallback`: an answer chosen while fonts changed is not kept.
        if self.stamp(route) != stamp {
            return found;
        }
        let mut cache = self
            .run_fallbacks
            .write()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if cache.stamp != Some(stamp)
            || cache.map.len() >= RUN_FALLBACK_CACHE_MAX
            || cache.chars.saturating_add(key.0.len()) > RUN_FALLBACK_CACHE_CHARS
        {
            cache.map.clear();
            cache.stamp = Some(stamp);
            cache.chars = 0;
        }
        cache.chars = cache.chars.saturating_add(key.0.len());
        cache.map.insert(key, found.clone());
        found
    }

    /// The face for a run among the loaded faces (a font scope's, or all of them natively with the system fallback off).
    fn search_run(
        &self,
        chars: &[char],
        exclude: u32,
        bold: bool,
        italic: bool,
    ) -> Option<Arc<FontFace>> {
        let ok = self.eligible(chars);
        if let Some(e) = &ok {
            self.report_scripts(chars, e, exclude);
        }
        let base = self.loaded_covering(chars, exclude, ok.as_ref())?;
        Some(self.styled_by_name(base, chars, exclude, bold, italic))
    }

    /// The first loaded face in the fallback order that covers every char.
    fn loaded_covering(
        &self,
        chars: &[char],
        exclude: u32,
        ok: Option<&Eligible>,
    ) -> Option<Arc<FontFace>> {
        let faces = self.read_faces();
        let preferred = preferred_families(chars);
        // A complex-script character picks the families its script prefers (the lowest one: the
        // run's characters come sorted).
        let complex = chars
            .iter()
            .copied()
            .find(|c| crate::needs_layout_tables(*c));
        fallback_order(&faces, exclude, preferred, complex, ok)
            .into_iter()
            .find(|f| chars.iter().all(|c| f.covers(*c)))
            .cloned()
    }
}
