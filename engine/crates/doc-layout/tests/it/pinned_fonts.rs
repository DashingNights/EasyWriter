//! The font database a test that compares Super's layout with Word's lays out with, the same on any machine:
//! the system's font folders without Office's cloud fonts folder, which Office fills whenever a document names a font it lacks
//! (downloading Meiryo moved parity_text::font_pages 3.75 pt), plus exactly the cloud font families Word's
//! references say Word drew with. word_ref.rs and tests/fixture_pages.rs (through `#[path]`) use it.

use std::path::{Path, PathBuf};

use ew_fonts::FontDb;

/// Office's cloud fonts folder under %LOCALAPPDATA%: one folder per family, named as the family.
const CLOUD_FONTS: &str = "Microsoft\\FontCache\\4\\CloudFonts";

/// Makes the process's font database read the system's font folders without Office's cloud fonts folder, and the folder of
/// Office's cloud fonts of each of `families` that no installed font has. They are installed fonts then, which a fallback may
/// draw as Word's did; added as files they would be fetched fonts, which are no fallback (docs/plans/engine/font-resolution.md,
/// "Proof"). Of a face's revisions the highest draws, then the newest file. A family this machine lacks ([`missing`]) is left
/// out. Call it once, before anything in the process reads the font database.
///
/// # Panics
///
/// When something read the font database first (it then holds every cloud font Office has downloaded).
pub fn pin(families: &[String]) {
    assert!(
        FontDb::init_global(locate(families).0),
        "the font database was read before the Word parity tests pinned it to their references' fonts: pin first"
    );
}

/// The families of `families` that this machine has neither installed nor among Office's cloud fonts. Reads a font database
/// of its own, never the process's.
pub fn missing(families: &[String]) -> Vec<String> {
    locate(families).1
}

/// The font folders [`pin`] reads for `families`, and the families found in none of them.
fn locate(families: &[String]) -> (Vec<PathBuf>, Vec<String>) {
    let cloud = cloud_dir();
    // Asked of a database of its own: the process's must not be read before it is set.
    let installed = FontDb::with_font_dirs(system_dirs());
    let mut dirs = system_dirs();
    let mut missing = Vec::new();
    for family in families {
        if installed.has_family(family) {
            continue;
        }
        match cloud
            .as_ref()
            .map(|dir| dir.join(family))
            .filter(|dir| holds_files(dir))
        {
            Some(dir) => dirs.push(dir),
            None => missing.push(family.clone()),
        }
    }
    (dirs, missing)
}

/// Office's cloud fonts folder; None without %LOCALAPPDATA%.
pub fn cloud_dir() -> Option<PathBuf> {
    std::env::var_os("LOCALAPPDATA").map(|local| PathBuf::from(local).join(CLOUD_FONTS))
}

/// The system's font folders without Office's cloud fonts folder.
pub fn system_dirs() -> Vec<PathBuf> {
    let cloud = cloud_dir();
    ew_fonts::system_font_dirs()
        .into_iter()
        .filter(|dir| cloud.as_ref() != Some(dir))
        .collect()
}

/// Whether the folder `dir` holds a file (a family's folder of Office's cloud fonts); false when it is missing.
fn holds_files(dir: &Path) -> bool {
    std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .any(|entry| entry.path().is_file())
}
