//! The fonts a native fallback may draw from (docs/plans/engine/font-resolution.md, "Structure" 3): the installed set (the
//! built-in faces, the user's fonts and the cataloged installed fonts) and the app's script fonts among the fetched faces.
//! Nothing here says what is loaded: each answer is a function of those fonts, whatever loaded before it, so the resolver
//! built on it (installed_fallback.rs) cannot depend on load order.

use std::path::{Path, PathBuf};

use super::changes::script_of;
use super::face::{FALLBACK_FAMILY, FontFace, Source};
use super::fallback_data::{
    CoverageIndex, IndexedFile, coverage_ranges, ranges_hold, read_fallback_file,
};
use super::scope::script_font_lists;
use super::{Arc, FontDb, HashMap, Ordering};

/// The fonts a native fallback may draw from. Nothing here says what is loaded.
pub(crate) struct InstalledFonts<'a>(pub(super) &'a FontDb);

/// Is a face of `source` in the installed set: built in, the user's, or installed on the device?
fn installed(source: Source) -> bool {
    matches!(source, Source::BuiltIn | Source::User | Source::Installed)
}

impl InstalledFonts<'_> {
    /// The built-in faces, in fallback order: the fallback family first, upright before italic, nearest to weight 400, then
    /// their built-in order.
    pub(crate) fn built_in(&self) -> Vec<Arc<FontFace>> {
        let mut faces: Vec<Arc<FontFace>> = self
            .0
            .read_faces()
            .iter()
            .filter(|f| f.source == Source::BuiltIn)
            .cloned()
            .collect();
        faces.sort_by_key(|f| {
            (
                !f.family.eq_ignore_ascii_case(FALLBACK_FAMILY),
                f.italic,
                (f.weight - 400.0).abs() as i32,
            )
        });
        faces
    }

    /// Every built-in, user and installed face of the family `name`, materialised first. Never a given face.
    pub(crate) fn family(&self, name: &str) -> Vec<Arc<FontFace>> {
        self.0.materialise(name);
        self.0
            .read_faces()
            .iter()
            .filter(|f| installed(f.source) && f.family.eq_ignore_ascii_case(name))
            .cloned()
            .collect()
    }

    /// The user's font families, by name.
    pub(crate) fn user_families(&self) -> Vec<String> {
        let mut names: Vec<String> = self
            .0
            .read_faces()
            .iter()
            .filter(|f| f.source == Source::User)
            .map(|f| f.family.clone())
            .collect();
        by_name(&mut names);
        names
    }

    /// The installed families whose name holds `word` (in any case), by name.
    pub(crate) fn families_named(&self, word: &str) -> Vec<String> {
        let word = word.to_lowercase();
        let holds = |family: &str| family.to_lowercase().contains(&word);
        let mut names: Vec<String> = self
            .0
            .read_faces()
            .iter()
            .filter(|f| matches!(f.source, Source::BuiltIn | Source::User) && holds(&f.family))
            .map(|f| f.family.clone())
            .collect();
        names.extend(
            self.0
                .read_catalog()
                .iter()
                .filter(|c| holds(&c.family))
                .map(|c| c.family.clone()),
        );
        by_name(&mut names);
        names
    }

    /// Calls `take` with the families of each catalog file that maps `chars`, in path order (each file's in the order of its
    /// faces), until it returns a face. Holds the coverage lock only while it finds the next such file, reading a file's
    /// character map the first time under it, and never while `take` materialises a family (which takes `loading`, then
    /// `coverage`).
    pub(crate) fn others(
        &self,
        chars: &[char],
        take: &mut dyn FnMut(&str) -> Option<Arc<FontFace>>,
    ) -> Option<Arc<FontFace>> {
        let mut after: Option<PathBuf> = None;
        while let Some(path) = self.next_file(chars, after.as_deref()) {
            for family in self.file_families(&path) {
                if let Some(face) = take(&family) {
                    return Some(face);
                }
            }
            after = Some(path);
        }
        None
    }

    /// The fetched faces of the app's script fonts for `chars`: for the script of each character, the families
    /// [`super::set_script_fonts`] lists for it, in the lists' order.
    pub(crate) fn script_fonts(&self, chars: &[char]) -> Vec<Arc<FontFace>> {
        // Read before the faces lock (scope.rs's lock rule).
        let lists = script_font_lists();
        let mut families: Vec<&str> = Vec::new();
        for c in chars {
            let Some(list) = script_of(*c).and_then(|code| lists.get(code)) else {
                continue;
            };
            for family in list {
                if !families.iter().any(|f| f.eq_ignore_ascii_case(family)) {
                    families.push(family);
                }
            }
        }
        let faces = self.0.read_faces();
        let mut out = Vec::new();
        for family in families {
            out.extend(
                faces
                    .iter()
                    .filter(|f| {
                        f.source == Source::Fetched && f.family.eq_ignore_ascii_case(family)
                    })
                    .cloned(),
            );
        }
        out
    }

    /// The first cataloged file after `after` in path order whose character map holds every char of `chars`.
    fn next_file(&self, chars: &[char], after: Option<&Path>) -> Option<PathBuf> {
        let db = self.0;
        let cps: Vec<u32> = chars.iter().map(|c| u32::from(*c)).collect();
        let maps_all = |ranges: &[(u32, u32)]| cps.iter().all(|cp| ranges_hold(ranges, *cp));
        db.ensure_catalog();
        let mut index = db
            .coverage
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let scan = db.catalog_gen.load(Ordering::Acquire);
        if index.generation != Some(scan) {
            // A new scan (or the first search): keep what is known of files still installed.
            let mut known: HashMap<PathBuf, IndexedFile> = std::mem::take(&mut index.files)
                .into_iter()
                .map(|f| (f.path.clone(), f))
                .collect();
            let mut paths: Vec<PathBuf> = db
                .catalog
                .read()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .iter()
                .map(|e| e.path.clone())
                .collect();
            paths.sort();
            paths.dedup();
            index.files = paths
                .into_iter()
                .map(|path| {
                    known
                        .remove(&path)
                        .unwrap_or(IndexedFile { path, ranges: None })
                })
                .collect();
            index.generation = Some(scan);
        }
        let CoverageIndex { files, reads, .. } = &mut *index;
        let from = after.map_or(0, |a| files.partition_point(|f| f.path.as_path() <= a));
        for file in files.iter_mut().skip(from) {
            let ranges = file.ranges.get_or_insert_with(|| {
                *reads += 1;
                read_fallback_file(&file.path)
                    .as_deref()
                    .map(coverage_ranges)
                    .unwrap_or_default()
            });
            if maps_all(ranges) {
                return Some(file.path.clone());
            }
        }
        None
    }

    /// The families the catalog draws from the file at `path`, in the order of its faces.
    fn file_families(&self, path: &Path) -> Vec<String> {
        let mut names: Vec<String> = Vec::new();
        for entry in self.0.read_catalog().iter().filter(|e| e.path == path) {
            if !names.iter().any(|n| n.eq_ignore_ascii_case(&entry.family)) {
                names.push(entry.family.clone());
            }
        }
        names
    }
}

/// Sorts `names` by their lower case and keeps each once (compared without ASCII case, as family names are).
fn by_name(names: &mut Vec<String>) {
    names.sort_by_key(|n| n.to_lowercase());
    names.dedup_by(|a, b| a.eq_ignore_ascii_case(b));
}
