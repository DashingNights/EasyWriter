//! Which loaded faces one document's character fallback may use (EasyWriter patch, viewport-design.md section 8, P4). The
//! worker keeps several documents in one font database, and a character a document's own fonts lack fell back to the best
//! loaded face that covered it: whatever another document had loaded counted too, so the same document laid out one way
//! alone and another after other documents. While a scope is current (the host enters its session's scope at every
//! call), fallback looks only at the compiled-in faces, the families the document asked for by name (word::resolve), and
//! for each script the first loaded family of the app's list for it ([`set_script_fonts`]). The document reports a script
//! its named fonts do not cover once, so the app loads that list's first font it has whatever ran before, and every other
//! loaded font is out of reach. Ties are broken by name instead of load order.
//!
//! The scopes and the script fonts are the process's, behind locks, so a session's job thread that enters its scope finds the
//! families the document asked for, and the app sets the script fonts once for every actor. Which scope a thread is in
//! ([`enter_font_scope`]) stays per thread. Locks: `SCOPES` is held only while a closure of this file runs, and no such
//! closure calls into [`FontDb`]; `eligible` holds the `SCRIPT_FONTS` read lock while it takes the faces lock, and no code
//! holds the faces lock while it takes `SCOPES` or `SCRIPT_FONTS`.

use std::cell::Cell;
use std::collections::HashMap;
use std::sync::{LazyLock, Mutex, MutexGuard, PoisonError, RwLock};

use super::face::{FontBytes, FontFace};
use super::{Arc, FontDb};

#[derive(Default)]
struct Scope {
    /// The families the document asked for, as asked (compared without ASCII case, as face names are).
    named: Vec<String>,
    /// The scripts reported for this document (each once).
    reported: Vec<&'static str>,
    /// Bumped when `named` grows, so fallbacks cached for the scope are not reused.
    version: u32,
    /// A fallback ran in this scope since the last [`font_scope_grew`].
    fell_back: bool,
    /// `named` grew after a fallback: paragraphs laid out before may fall back differently now.
    grew: bool,
}

/// Every session's scope by id (the host numbers them, unique in the process).
static SCOPES: LazyLock<Mutex<HashMap<u64, Scope>>> = LazyLock::new(Mutex::default);
/// The app's fonts for each script (ISO 15924 code → families, first available wins), as its font provider loads them.
static SCRIPT_FONTS: LazyLock<RwLock<HashMap<String, Vec<String>>>> =
    LazyLock::new(RwLock::default);

thread_local! {
    /// The scope this thread works in.
    static CURRENT: Cell<Option<u64>> = const { Cell::new(None) };
}

fn scopes() -> MutexGuard<'static, HashMap<u64, Scope>> {
    SCOPES.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Makes `id`'s scope the current one on this thread (a new, empty one the first time, whichever thread asks first).
pub fn enter_font_scope(id: u64) {
    scopes().entry(id).or_default();
    CURRENT.with(|c| c.set(Some(id)));
}

/// Forgets `id`'s scope (its session closed).
pub fn drop_font_scope(id: u64) {
    scopes().remove(&id);
    CURRENT.with(|c| {
        if c.get() == Some(id) {
            c.set(None);
        }
    });
}

/// How many scopes the process holds: a test checks that a session's scope is dropped with its last holder.
#[doc(hidden)]
pub fn font_scope_count() -> usize {
    scopes().len()
}

/// Whether the current scope named a new family after it fell back since the last call: the host then lays the paragraphs
/// that fell back out again ([`FontDb::scope_changed`]), so a paragraph laid out before a later one named a font does not
/// keep a fallback the finished layout would not choose.
pub fn font_scope_grew() -> bool {
    current(|s| std::mem::take(&mut s.grew)).unwrap_or(false)
}

/// Sets the app's fallback families per script (`[(code, families)]`, its font provider's list).
pub fn set_script_fonts(lists: Vec<(String, Vec<String>)>) {
    *SCRIPT_FONTS.write().unwrap_or_else(PoisonError::into_inner) = lists.into_iter().collect();
}

/// The app's fallback families per script, as [`set_script_fonts`] stored them: what the native fallback's last tier and the
/// refusal of a document's copy of a script font read (fontdb/installed_fonts.rs, catalog.rs). Takes the `SCRIPT_FONTS` read
/// lock alone, so call it without the faces lock held.
#[cfg(not(target_arch = "wasm32"))]
pub(super) fn script_font_lists() -> HashMap<String, Vec<String>> {
    SCRIPT_FONTS
        .read()
        .unwrap_or_else(PoisonError::into_inner)
        .clone()
}

/// The current scope's families, as its document asked for them, and the scripts reported for it: what a second worker loads
/// so that the document falls back there as it does here (the helper worker's PDF, viewport-design.md section 8).
pub fn font_scope_names() -> (Vec<String>, Vec<&'static str>) {
    current(|s| (s.named.clone(), s.reported.clone())).unwrap_or_default()
}

/// Runs `f` on the current scope, holding the scope lock: `f` must not call into [`FontDb`].
fn current<R>(f: impl FnOnce(&mut Scope) -> R) -> Option<R> {
    let id = CURRENT.with(Cell::get)?;
    scopes().get_mut(&id).map(f)
}

/// Notes that the document of the current scope asks for `family` (word::resolve).
pub(crate) fn note_named(family: &str) {
    let f = family.trim();
    if f.is_empty() {
        return;
    }
    current(|s| {
        if !s.named.iter().any(|n| n.eq_ignore_ascii_case(f)) {
            s.named.push(f.to_string());
            s.version = s.version.wrapping_add(1);
            s.grew |= s.fell_back;
        }
    });
}

/// Which faces a fallback may use, with the class each ranks in: compiled-in 0, named by the document 1, its script's
/// font 2. Faces it does not list are out of reach.
pub(super) struct Eligible {
    named: Vec<String>,
    scripts: Vec<String>,
}

impl Eligible {
    pub(super) fn class(&self, f: &FontFace) -> Option<u8> {
        if matches!(f.bytes, FontBytes::Static(_)) {
            return Some(0);
        }
        let is =
            |n: &str| f.named(n) || f.local_names.iter().any(|l| l.name.eq_ignore_ascii_case(n));
        if self.named.iter().any(|n| is(n)) {
            Some(1)
        } else if self.scripts.iter().any(|n| is(n)) {
            Some(2)
        } else {
            None
        }
    }

    /// The sort key that ends a scoped fallback order: the class, then the name, so two faces that tie on everything
    /// else rank the same whatever order they loaded in. Compiled-in faces keep their order (they always load first).
    pub(super) fn tie(&self, f: &FontFace) -> (u8, String, String) {
        let class = self.class(f).unwrap_or(u8::MAX);
        if class == 0 {
            (0, String::new(), String::new())
        } else {
            (class, f.family.to_lowercase(), f.style.to_lowercase())
        }
    }
}

impl FontDb {
    /// The current scope's key for the fallback caches, or None when no scope applies (every loaded face may be used).
    /// Natively a scope applies only with the system fallback off: there a search loads installed fonts by itself.
    pub(super) fn scope_key(&self) -> Option<(u64, u32)> {
        #[cfg(not(target_arch = "wasm32"))]
        if self
            .sys
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .enabled
        {
            return None;
        }
        let id = CURRENT.with(Cell::get)?;
        scopes().get(&id).map(|sc| (id, sc.version))
    }

    /// What a fallback for `chars` may use in the current scope, or None without one. Takes the faces lock: call it before
    /// holding that lock. Also notes the scope fell back.
    pub(super) fn eligible(&self, chars: &[char]) -> Option<Eligible> {
        self.scope_key()?;
        let named = current(|s| {
            s.fell_back = true;
            s.named.clone()
        })?;
        let mut scripts = Vec::new();
        let lists = SCRIPT_FONTS.read().unwrap_or_else(PoisonError::into_inner);
        for c in chars {
            let Some(list) = super::changes::script_of(*c).and_then(|code| lists.get(code)) else {
                continue;
            };
            if let Some(first) = list.iter().find(|f| self.is_loaded(f))
                && !scripts.contains(first)
            {
                scripts.push(first.clone());
            }
        }
        drop(lists);
        Some(Eligible { named, scripts })
    }

    /// Reports the scripts of `chars` that no compiled-in or named face covers, once per scope, so the app loads the
    /// script's font for this document whatever other documents loaded. Takes the faces lock.
    pub(super) fn report_scripts(&self, chars: &[char], ok: &Eligible, exclude: u32) {
        let faces = self.read_faces();
        let covered = |c: char| {
            faces
                .iter()
                .any(|f| f.id != exclude && ok.class(f).is_some_and(|k| k < 2) && f.covers(c))
        };
        let wanted: Vec<&'static str> = chars
            .iter()
            .filter(|c| !covered(**c))
            .filter_map(|c| super::changes::script_of(*c))
            .collect();
        drop(faces);
        for code in wanted {
            if current(|s| {
                (!s.reported.contains(&code))
                    .then(|| s.reported.push(code))
                    .is_some()
            }) == Some(true)
            {
                self.queue_script(code);
            }
        }
    }

    /// The current scope named a family after it fell back: paragraphs that fell back lay out again at the next layout.
    pub fn scope_changed(&self) {
        self.fonts_changed();
    }
}

/// The faces of `faces` a scoped fallback may use, or all of them without a scope.
pub(super) fn reachable<'a>(
    faces: &'a [Arc<FontFace>],
    ok: Option<&Eligible>,
) -> impl Iterator<Item = &'a Arc<FontFace>> {
    faces
        .iter()
        .filter(move |f| ok.is_none_or(|e| e.class(f).is_some()))
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;

    /// Liberation Sans, the app's open stand-in for Arial: it has Hebrew, which no compiled-in face has.
    fn liberation() -> Vec<u8> {
        std::fs::read(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../../src/vendor/fonts/liberation/LiberationSans-Regular.ttf"
        ))
        .unwrap_or_default()
    }

    /// A document's fallback picks the same face alone and after another document loaded a font that covers its text.
    #[test]
    fn fallback_ignores_fonts_other_documents_loaded() {
        let _one_at_a_time = SCRIPT_FONTS_TESTS
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let bytes = liberation();
        if bytes.is_empty() {
            return; // a checkout without the app's open fonts
        }
        let db = FontDb::with_font_dirs(Vec::new());
        db.set_system_fallback(false);
        let hebrew = '\u{05D0}';
        let family = |f: Option<Arc<FontFace>>| f.map(|f| f.family.clone());
        // Document 1 alone: no loaded face covers Hebrew.
        enter_font_scope(901);
        note_named("Body Font");
        let alone = family(db.fallback_for(hebrew, u32::MAX));
        assert_eq!(alone, None);
        // Document 2 names Liberation Sans and it loads: its Hebrew falls back to it.
        enter_font_scope(902);
        note_named("Liberation Sans");
        assert!(db.add_font(bytes) > 0);
        assert_eq!(
            family(db.fallback_for(hebrew, u32::MAX)).as_deref(),
            Some("Liberation Sans")
        );
        // Document 1 again: the other document's font is out of its reach.
        enter_font_scope(901);
        assert_eq!(family(db.fallback_for(hebrew, u32::MAX)), alone);
        // Its script's font is in reach once the app names it for the script, as when the app loads it for document 1.
        set_script_fonts(vec![("Hebr".into(), vec!["Liberation Sans".into()])]);
        db.scope_changed();
        assert_eq!(
            family(db.fallback_for(hebrew, u32::MAX)).as_deref(),
            Some("Liberation Sans")
        );
        drop_font_scope(901);
        drop_font_scope(902);
        set_script_fonts(Vec::new());
    }

    /// A bundled font the .wasm's host adds (`add_bundled_font`) is in every document's reach, as the native build's
    /// compiled-in fonts are: the web falls back to it as the desktop does. The same file added as a document's font is not.
    #[test]
    fn a_bundled_font_added_at_run_time_is_every_documents() {
        let bytes = liberation();
        if bytes.is_empty() {
            return; // a checkout without the app's open fonts
        }
        let hebrew = '\u{05D0}';
        let family = |f: Option<Arc<FontFace>>| f.map(|f| f.family.clone());
        for bundled in [false, true] {
            let db = FontDb::with_font_dirs(Vec::new());
            db.set_system_fallback(false);
            if bundled {
                assert!(db.add_bundled_font(Box::leak(bytes.clone().into_boxed_slice())) > 0);
            } else {
                assert!(db.add_font(bytes.clone()) > 0);
            }
            enter_font_scope(903);
            note_named("Body Font");
            let found = family(db.fallback_for(hebrew, u32::MAX));
            drop_font_scope(903);
            let want = bundled.then(|| "Liberation Sans".to_owned());
            assert_eq!(found, want, "bundled: {bundled}");
        }
    }

    /// Script fonts are the process's: the tests that set them, here and in fontdb/tests.rs, run one at a time.
    pub(in crate::fontdb) static SCRIPT_FONTS_TESTS: std::sync::Mutex<()> =
        std::sync::Mutex::new(());

    fn script_fonts() -> HashMap<String, Vec<String>> {
        SCRIPT_FONTS
            .read()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone()
    }

    /// A job thread enters the scope its session made on another thread and finds the families the document asked for
    /// (host/src/jobs.rs: a PDF made on a job thread falls back as the session does).
    #[test]
    fn a_scope_is_seen_on_another_thread() {
        std::thread::spawn(|| {
            enter_font_scope(9_001);
            note_named("Aptos");
        })
        .join()
        .unwrap();
        let (named, _) = std::thread::spawn(|| {
            enter_font_scope(9_001);
            font_scope_names()
        })
        .join()
        .unwrap();
        drop_font_scope(9_001);
        assert_eq!(named, ["Aptos"]);
    }

    /// The app sets the script fonts once, on its main thread, and every actor reads them.
    #[test]
    fn script_fonts_are_seen_on_another_thread() {
        let _one_at_a_time = SCRIPT_FONTS_TESTS
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        std::thread::spawn(|| set_script_fonts(vec![("Hani".into(), vec!["DengXian".into()])]))
            .join()
            .unwrap();
        let seen = std::thread::spawn(script_fonts).join().unwrap();
        set_script_fonts(Vec::new());
        assert_eq!(
            seen,
            HashMap::from([("Hani".to_string(), vec!["DengXian".to_string()])])
        );
    }
}
