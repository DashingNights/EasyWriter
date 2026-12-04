#[cfg(not(target_arch = "wasm32"))]
use super::Ordering;
use super::face::{FontBytes, FontFace, Source};
#[cfg(not(target_arch = "wasm32"))]
use super::names::{CatalogEntry, file_face_names, style_italic, style_weight};
use super::names::{
    LocalName, MAX_FAMILY_NAME, MAX_FILE_FACES, enumerate_faces, make_face, name_language_matches,
};
use super::{Arc, FontDb, HashMap};

impl FontDb {
    /// Family names available (loaded plus cataloged system fonts), sorted and deduplicated. Like
    /// Word's font list, this holds each face's legacy family name too ("Roboto Light", "Inter
    /// SemiBold"), which [`FontDb::face`] resolves to that face.
    pub fn families(&self) -> Vec<String> {
        let mut v: Vec<String> = self
            .read_faces()
            .iter()
            .flat_map(|f| [f.family.clone(), f.legacy_family.clone()])
            .collect();
        #[cfg(not(target_arch = "wasm32"))]
        v.extend(
            self.read_catalog()
                .iter()
                .flat_map(|c| [c.family.clone(), c.legacy.clone()]),
        );
        v.sort_by_key(|a| a.to_lowercase());
        v.dedup_by(|a, b| a.eq_ignore_ascii_case(b));
        v
    }

    /// The families with a MATH table, loaded (through `math::table`) or cataloged, sorted and without duplicates.
    pub fn math_families(&self) -> Vec<String> {
        let mut v: Vec<String> = self
            .read_faces()
            .iter()
            .filter(|f| crate::math::table(f).is_some())
            .map(|f| f.family.clone())
            .collect();
        #[cfg(not(target_arch = "wasm32"))]
        v.extend(
            self.read_catalog()
                .iter()
                .filter(|c| c.math)
                .map(|c| c.family.clone()),
        );
        v.sort_by_key(|a| a.to_lowercase());
        v.dedup_by(|a, b| a.eq_ignore_ascii_case(b));
        v
    }

    /// The installed Chinese, Japanese and Korean families (English names), for the Font dialog's
    /// Asian text font list.
    pub fn east_asian_families(&self) -> Vec<String> {
        let mut v: Vec<String> = self
            .read_faces()
            .iter()
            .filter(|f| f.is_east_asian())
            .map(|f| f.family.clone())
            .collect();
        #[cfg(not(target_arch = "wasm32"))]
        v.extend(
            self.read_catalog()
                .iter()
                .filter(|c| c.east_asian)
                .map(|c| c.family.clone()),
        );
        v.sort_by_key(|a| a.to_lowercase());
        v.dedup_by(|a, b| a.eq_ignore_ascii_case(b));
        v
    }

    /// Every family's name in the interface language `lang` (`zh-hans`, `zh-hant`, `ja`…), as
    /// (English name, localized name) pairs: SimSun is 宋体 in Simplified Chinese. Families without
    /// a name in that language are left out.
    pub fn localized_names(&self, lang: &str) -> Vec<(String, String)> {
        let mut v: Vec<(String, String)> = Vec::new();
        let mut add = |names: &[LocalName]| {
            for n in names
                .iter()
                .filter(|n| name_language_matches(lang, &n.lang))
            {
                if !v.iter().any(|(e, _)| e.eq_ignore_ascii_case(&n.english)) {
                    v.push((n.english.clone(), n.name.clone()));
                }
            }
        };
        for f in self.read_faces().iter() {
            add(&f.local_names);
        }
        #[cfg(not(target_arch = "wasm32"))]
        for c in self.read_catalog().iter() {
            add(&c.local);
        }
        v
    }

    /// [`FontDb::families`] as the font list shows them in the interface language `lang`: each
    /// family that has a name in that language by that name (宋体, 微软雅黑 in Simplified Chinese),
    /// the others by their English names. Lookups accept either name.
    pub fn families_in(&self, lang: &str) -> Vec<String> {
        let local: HashMap<String, String> = self
            .localized_names(lang)
            .into_iter()
            .map(|(e, l)| (e.to_lowercase(), l))
            .collect();
        let mut v: Vec<String> = self
            .families()
            .into_iter()
            .map(|f| local.get(&f.to_lowercase()).cloned().unwrap_or(f))
            .collect();
        v.sort_by_key(|a| a.to_lowercase());
        v.dedup_by(|a, b| a.eq_ignore_ascii_case(b));
        v
    }

    /// The English family a localized family name stands for (宋体 → SimSun), when no face has
    /// `family` as its English name. `None` for names no font has. Of several families with that name, loaded or installed,
    /// a built-in one, then the least English name in lower case: the answer never depends on which loaded first
    /// (docs/plans/engine/font-resolution.md, "Structure" 1).
    pub fn english_family(&self, family: &str) -> Option<String> {
        let hit = |names: &[LocalName]| {
            names
                .iter()
                .find(|n| n.name.eq_ignore_ascii_case(family))
                .map(|n| n.english.clone())
        };
        // (not built in, English name) of each face and installed font with the name.
        let found: Vec<(bool, String)> = self
            .read_faces()
            .iter()
            .filter_map(|f| hit(&f.local_names).map(|e| (f.source != Source::BuiltIn, e)))
            .collect();
        #[cfg(not(target_arch = "wasm32"))]
        let found: Vec<(bool, String)> = found
            .into_iter()
            .chain(
                self.read_catalog()
                    .iter()
                    .filter_map(|c| hit(&c.local).map(|e| (true, e))),
            )
            .collect();
        found
            .into_iter()
            .min_by_key(|(not_built_in, e)| (*not_built_in, e.to_lowercase()))
            .map(|(_, e)| e)
    }

    /// Style names available for `family` (Regular first, then by weight). For a legacy family
    /// name ("Roboto Light"), the styles of the faces it names ("Light", "Light Italic"); for a
    /// localized name (宋体), those of the family it names.
    pub fn styles(&self, family: &str) -> Vec<String> {
        let v = self.styles_named(family);
        match self.english_family(family) {
            Some(en) if v.is_empty() => self.styles_named(&en),
            _ => v,
        }
    }

    fn styles_named(&self, family: &str) -> Vec<String> {
        let mut v: Vec<(bool, f32, String)> = Vec::new();
        for legacy in [false, true] {
            let named = |typographic: &str, legacy_name: &str| {
                (if legacy { legacy_name } else { typographic }).eq_ignore_ascii_case(family)
            };
            v.extend(
                self.read_faces()
                    .iter()
                    .filter(|f| named(&f.family, &f.legacy_family) && !f.style.contains('{'))
                    .map(|f| (f.italic, f.weight, f.style.clone())),
            );
            #[cfg(not(target_arch = "wasm32"))]
            for c in self.read_catalog().iter() {
                if named(&c.family, &c.legacy)
                    && !v.iter().any(|(_, _, s)| s.eq_ignore_ascii_case(&c.style))
                {
                    v.push((
                        style_italic(&c.style),
                        style_weight(&c.style),
                        c.style.clone(),
                    ));
                }
            }
            if !v.is_empty() {
                break;
            }
        }
        v.sort_by(|a, b| a.0.cmp(&b.0).then(a.1.total_cmp(&b.1)).then(a.2.cmp(&b.2)));
        v.dedup_by(|a, b| a.2 == b.2);
        v.into_iter().map(|t| t.2).collect()
    }

    /// Add a user font (TTF/OTF/TTC bytes). Returns the number of faces added (0 if unparseable or
    /// every face was already present). Lookups made before it are forgotten
    /// ([`FontDb::generation`], [`FontDb::family_generation`]): in the browser fonts arrive after
    /// the first layout (EasyWriter patch).
    pub fn add_font(&self, bytes: Vec<u8>) -> usize {
        let added = self.add_noted(vec![(bytes, None)], Source::Fetched);
        if added > 0 {
            self.fonts_changed();
        }
        added
    }

    /// Add several font files (TTF, OTF or TTC bytes) as one change: the number of faces added. A family's styles arrive
    /// together, so no lookup in between resolves its bold to an emboldened regular and keeps that layout after the bold
    /// arrives: layout then never depends on the order a family's files came in.
    pub fn add_font_files(&self, files: Vec<Vec<u8>>) -> usize {
        let added = self.add_noted(
            files.into_iter().map(|bytes| (bytes, None)).collect(),
            Source::Fetched,
        );
        if added > 0 {
            self.fonts_changed();
        }
        added
    }

    /// Add one of the bundled font files that the .wasm leaves out and its host fetches (engine/assets/fonts): its faces are
    /// held as the native build's compiled-in ones are, so every document's fallback may use them as it may natively
    /// (`scope.rs` `Eligible::class`). The bytes live as long as the process, as compiled-in ones do. The number of faces added.
    pub fn add_bundled_font(&self, data: &'static [u8]) -> usize {
        let mut new = Vec::new();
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
                new.push(Arc::new(face));
            }
        }
        let (added, families) = self.insert_faces(new);
        self.note_families(added, families);
        if added > 0 {
            self.fonts_changed();
        }
        added
    }

    /// Add the faces of several given font files (`source` fetched or embedded) at once: lookups see all of them or none,
    /// never a family with only some of its styles (which would resolve, and be cached as, the wrong face). A file given a
    /// `name` its faces don't go by (a document's font table's, see [`FontDb::add_document_fonts`]) has them go by that name
    /// instead. Faces already present (same family and style) are skipped, and so is a face whose family and style an
    /// installed font has, loaded or not: installed beats given (docs/plans/engine/font-resolution.md, "Structure" 1). The
    /// families added change at the next `fonts_changed` ([`FontDb::family_generation`], EasyWriter patch). Returns how many
    /// faces were added.
    pub(super) fn add_noted(&self, files: Vec<(Vec<u8>, Option<String>)>, source: Source) -> usize {
        let new = faces_of(files, source);
        #[cfg(not(target_arch = "wasm32"))]
        let new = self.without_installed(new);
        #[cfg(not(target_arch = "wasm32"))]
        let new = if source == Source::Embedded {
            self.without_script_fonts(new)
        } else {
            new
        };
        let (added, families) = self.insert_faces(new);
        self.note_families(added, families);
        added
    }

    /// `faces` without those named as one of the app's script fonts ([`super::set_script_fonts`]), natively with the system
    /// fallback on, where no font scope applies. A document's copy of a script font would otherwise stop the app fetching
    /// it (the fetch asks only while the family is missing) and shadow the fetched one (the first face of a family and style
    /// stays), so one document's fonts would decide every document's last fallback tier (docs/plans/engine/font-resolution.md,
    /// minor objection s-embedded-shadow). The web and a scoped desktop keep them (scope.rs).
    #[cfg(not(target_arch = "wasm32"))]
    fn without_script_fonts(&self, mut faces: Vec<Arc<FontFace>>) -> Vec<Arc<FontFace>> {
        let on = self
            .sys
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .enabled;
        if !on {
            return faces;
        }
        let names: Vec<String> = super::scope::script_font_lists()
            .into_values()
            .flatten()
            .collect();
        faces.retain(|f| {
            !names
                .iter()
                .any(|n| f.named(n) || f.local_names.iter().any(|l| l.name.eq_ignore_ascii_case(n)))
        });
        faces
    }

    /// `faces` without those whose family and style an installed font has (the catalog's, loaded or not).
    #[cfg(not(target_arch = "wasm32"))]
    pub(super) fn without_installed(&self, mut faces: Vec<Arc<FontFace>>) -> Vec<Arc<FontFace>> {
        let cat = self.read_catalog();
        faces.retain(|f| catalog_file(&cat, f).is_none());
        faces
    }

    /// Adds the faces of the installed font `files` (each with its path) that the catalog draws from that file: a face whose
    /// family and style the catalog assigns to another file (a newer revision, or a collection's sibling of the family
    /// asked for) is left out, so the file a face draws from never depends on which file loaded first. Returns how many
    /// faces were added. Lookups already counted these fonts as there, so no paragraph set in them changes.
    #[cfg(not(target_arch = "wasm32"))]
    pub(super) fn add_installed(&self, files: Vec<(std::path::PathBuf, Vec<u8>)>) -> usize {
        let parsed: Vec<(std::path::PathBuf, Vec<Arc<FontFace>>)> = files
            .into_iter()
            .map(|(path, bytes)| (path, faces_of(vec![(bytes, None)], Source::Installed)))
            .collect();
        let mut new = Vec::new();
        {
            let cat = self.read_catalog();
            for (path, faces) in parsed {
                new.extend(
                    faces
                        .into_iter()
                        .filter(|f| catalog_file(&cat, f).is_none_or(|p| p == path)),
                );
            }
        }
        self.insert_faces(new).0
    }

    /// The families just added change at the next `fonts_changed` ([`FontDb::family_generation`]).
    fn note_families(&self, added: usize, mut families: Vec<String>) {
        if added > 0 {
            families.dedup();
            self.changes
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .pending
                .extend(families);
        }
    }

    /// Adds the faces no loaded face has the family and style of: how many, and their family names (typographic and legacy).
    fn insert_faces(&self, new: Vec<Arc<FontFace>>) -> (usize, Vec<String>) {
        let mut faces = self
            .faces
            .write()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        // Indexed: a document's fonts may add hundreds of faces to thousands (#3716).
        let key = |f: &FontFace| (f.family.to_ascii_lowercase(), f.style.to_ascii_lowercase());
        let mut present: std::collections::HashSet<_> = faces.iter().map(|g| key(g)).collect();
        let mut added = 0;
        let mut families = Vec::new();
        for f in new {
            if present.insert(key(&f)) {
                families.push(f.family.clone());
                if !f.legacy_family.eq_ignore_ascii_case(&f.family) {
                    families.push(f.legacy_family.clone());
                }
                faces.push(f);
                added += 1;
            }
        }
        (added, families)
    }

    /// Catalog the installed fonts unless that has been done: the first caller scans the font
    /// folders, any other waits for that scan to finish.
    #[cfg(not(target_arch = "wasm32"))]
    pub(super) fn ensure_catalog(&self) {
        self.cataloged.get_or_init(|| {
            self.scan_font_dirs();
        });
    }

    /// Catalog the installed fonts on a background thread, so the first lookup by family name
    /// (opening a file, the font menus) doesn't wait for the scan. A no-op once they are
    /// cataloged, and on wasm.
    pub fn scan_in_background(&'static self) {
        #[cfg(not(target_arch = "wasm32"))]
        if self.cataloged.get().is_none() {
            // A failed spawn leaves the scan to the first lookup that needs it.
            let _ = std::thread::Builder::new()
                .name("font-scan".into())
                .spawn(move || self.ensure_catalog());
        }
    }

    /// Scan the font folders again (fonts installed or removed since), cataloging the faces
    /// found (native only). Font data is loaded when a cataloged family is first resolved.
    /// Returns the number of faces cataloged.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn load_system_fonts(&self) -> usize {
        // The first scan, or a rescan once it is done (never both at once).
        let mut first = None;
        self.cataloged
            .get_or_init(|| first = Some(self.scan_font_dirs()));
        first.unwrap_or_else(|| self.scan_font_dirs())
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn scan_font_dirs(&self) -> usize {
        let mut found = Vec::new();
        // Each folder's root index travels with it (the stack pops, so the visit order is not the folder order).
        let mut stack: Vec<(std::path::PathBuf, usize)> = self
            .font_dirs
            .iter()
            .cloned()
            .enumerate()
            .map(|(root, d)| (d, root))
            .collect();
        // Each folder once, however links lead back to it.
        let mut visited = std::collections::HashSet::new();
        while let Some((d, root)) = stack.pop() {
            if !visited.insert(std::fs::canonicalize(&d).unwrap_or_else(|_| d.clone())) {
                continue;
            }
            let Ok(rd) = std::fs::read_dir(&d) else {
                continue;
            };
            for e in rd.flatten() {
                let p = e.path();
                if p.is_dir() {
                    stack.push((p, root));
                    continue;
                }
                let ext = p
                    .extension()
                    .and_then(std::ffi::OsStr::to_str)
                    .map(str::to_ascii_lowercase);
                if !matches!(ext.as_deref(), Some("ttf" | "otf" | "ttc" | "otc")) {
                    continue;
                }
                let modified = e.metadata().ok().and_then(|m| m.modified().ok());
                let faces = file_face_names(&p);
                if faces.is_empty() {
                    log::debug!("skipped {}: no readable font face", p.display());
                }
                for f in faces {
                    found.push(CatalogEntry {
                        family: f.family,
                        style: f.style,
                        legacy: f.legacy,
                        full_name: f.full_name,
                        postscript: f.postscript,
                        local: f.local,
                        east_asian: f.east_asian,
                        path: p.clone(),
                        revision: f.revision,
                        math: f.math,
                        modified,
                        root,
                    });
                }
            }
        }
        let chosen = choose(found);
        let n = chosen.len();
        log::debug!("cataloged {n} system font faces");
        *self
            .catalog
            .write()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = chosen;
        self.catalog_gen.fetch_add(1, Ordering::AcqRel);
        n
    }

    /// Load the files of the installed `family` not loaded yet: the whole typographic family, also when asked for by a
    /// legacy name ("Roboto Light" loads Roboto), so a family never stays with only some of its styles, whatever loaded
    /// part of it before (a collection it shares a file with). Returns whether any face was added.
    #[cfg(not(target_arch = "wasm32"))]
    pub(super) fn load_cataloged(&self, family: &str) -> bool {
        let _loading = self
            .loading
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        // Another lookup, or a fallback search, may have loaded some of them while this one waited.
        let paths = self.family_paths(family);
        let todo: Vec<std::path::PathBuf> = {
            let index = self
                .coverage
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            paths
                .into_iter()
                .filter(|p| !index.loaded.contains(p))
                .collect()
        };
        if todo.is_empty() {
            return false;
        }
        let files = todo
            .iter()
            .filter_map(|p| std::fs::read(p).ok().map(|b| (p.clone(), b)))
            .collect();
        let added = self.add_installed(files) > 0;
        // Loaded only now that their faces are in.
        self.coverage
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .loaded
            .extend(todo);
        added
    }

    /// Loads every installed family `name` names, whole, unless a lookup of the name did since the last scan or found none:
    /// a lookup by name then never sees part of a family, whatever loaded before it (docs/plans/engine/font-resolution.md,
    /// "Structure" 1). After the first time it is one hash lookup.
    #[cfg(not(target_arch = "wasm32"))]
    pub(super) fn materialise(&self, name: &str) {
        let key = name.to_lowercase();
        let done = |scan: u32| {
            self.materialised
                .read()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .get(&key)
                == Some(&scan)
        };
        if done(self.catalog_gen.load(Ordering::Acquire)) {
            return;
        }
        self.ensure_catalog();
        let scan = self.catalog_gen.load(Ordering::Acquire);
        self.load_cataloged(name);
        // Only now that its families' faces are in, so the quick path above never answers for a family still loading.
        self.materialised
            .write()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .insert(key, scan);
    }

    /// The cataloged files holding `family`'s faces (by typographic, legacy or full name), sorted.
    #[cfg(not(target_arch = "wasm32"))]
    pub(super) fn family_paths(&self, family: &str) -> Vec<std::path::PathBuf> {
        let cat = self.read_catalog();
        let families: Vec<&str> = cat
            .iter()
            .filter(|c| {
                c.family.eq_ignore_ascii_case(family)
                    || c.legacy.eq_ignore_ascii_case(family)
                    || c.full_name
                        .as_ref()
                        .is_some_and(|n| n.eq_ignore_ascii_case(family))
                    || c.postscript
                        .as_ref()
                        .is_some_and(|n| n.eq_ignore_ascii_case(family))
            })
            .map(|c| c.family.as_str())
            .collect();
        let mut p: Vec<_> = cat
            .iter()
            .filter(|c| families.iter().any(|f| c.family.eq_ignore_ascii_case(f)))
            .map(|c| c.path.clone())
            .collect();
        p.sort();
        p.dedup();
        p
    }
}

/// The faces of `files` from `source`. A file given a `name` its faces don't go by (a document's font table's, see
/// [`FontDb::add_document_fonts`]) has them go by that name instead.
fn faces_of(files: Vec<(Vec<u8>, Option<String>)>, source: Source) -> Vec<Arc<FontFace>> {
    let mut new = Vec::new();
    for (bytes, name) in files {
        let data = Arc::new(bytes);
        let name: Option<String> = name
            .map(|n| n.trim().chars().take(MAX_FAMILY_NAME).collect())
            .filter(|n: &String| !n.is_empty());
        for f in enumerate_faces(&data, MAX_FILE_FACES) {
            if let Some(mut face) = make_face(
                FontBytes::Owned(data.clone()),
                source,
                f.index,
                f.family,
                f.style,
                f.legacy,
                f.coords,
            ) {
                face.local_names = f.local;
                if let Some(n) = name.as_deref().filter(|n| {
                    !face.named(n)
                        && !face
                            .local_names
                            .iter()
                            .any(|l| l.name.eq_ignore_ascii_case(n))
                }) {
                    face.family = n.to_string();
                    face.legacy_family = n.to_string();
                }
                new.push(Arc::new(face));
            }
        }
    }
    new
}

/// The file the catalog draws `face`'s family and style from, when an installed font has them.
#[cfg(not(target_arch = "wasm32"))]
fn catalog_file<'a>(catalog: &'a [CatalogEntry], face: &FontFace) -> Option<&'a std::path::Path> {
    catalog
        .iter()
        .find(|c| {
            c.family.eq_ignore_ascii_case(&face.family) && c.style.eq_ignore_ascii_case(&face.style)
        })
        .map(|c| c.path.as_path())
}

/// Of entries with the same family and style (compared without case), the one that draws: the highest revision, then the
/// newest file, then the lower `root`. Every other entry stays. The chosen ones keep their input order (fonts-main.js `choose`).
#[cfg(not(target_arch = "wasm32"))]
pub(super) fn choose(entries: Vec<CatalogEntry>) -> Vec<CatalogEntry> {
    // Whether `a` draws over `b`: the higher revision, then the newer file, then the earlier folder.
    let beats = |a: &CatalogEntry, b: &CatalogEntry| match a.revision.total_cmp(&b.revision) {
        std::cmp::Ordering::Greater => true,
        std::cmp::Ordering::Less => false,
        std::cmp::Ordering::Equal => match a.modified.cmp(&b.modified) {
            std::cmp::Ordering::Greater => true,
            std::cmp::Ordering::Less => false,
            std::cmp::Ordering::Equal => a.root < b.root,
        },
    };
    let mut winners: HashMap<(String, String), usize> = HashMap::new();
    for (i, e) in entries.iter().enumerate() {
        let key = (e.family.to_lowercase(), e.style.to_lowercase());
        match winners.get(&key) {
            Some(&j) if !beats(e, &entries[j]) => {}
            _ => {
                winners.insert(key, i);
            }
        }
    }
    let keep: std::collections::HashSet<usize> = winners.into_values().collect();
    entries
        .into_iter()
        .enumerate()
        .filter(|(i, _)| keep.contains(i))
        .map(|(_, e)| e)
        .collect()
}
