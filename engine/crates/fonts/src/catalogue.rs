//! The open fonts Super serves (src/vendor/fonts/catalogue.txt): for each file its family, style, the Word fonts it is a twin
//! of, where it lives, its SHA-256, size, source, licence and version. The engine decides which of them it wants ([`wanted`],
//! `super_host::take_wanted_fonts`); each runtime fetches the file from `fonts/<sha256>/<file name>` in Super's Storage,
//! checks the SHA-256 and hands the bytes to the font database. Which font stands in for which stays in
//! [`crate::word`]'s substitution lists, the one place resolution is decided; the catalogue only says which of those fonts
//! every device can have.

use std::fmt;
use std::sync::LazyLock;

use sha2::{Digest, Sha256};

use crate::MissingFamily;

/// The catalogue file, the same one the scripts read.
const TEXT: &str = include_str!("../../../../src/vendor/fonts/catalogue.txt");

/// For each script the font database reports as uncovered (`FontDb::take_missing_scripts`), the catalogue family that draws
/// it: given to `set_script_fonts` on the web, so Han characters in a run whose fonts lack them fall back to it.
pub const SCRIPT_FONTS: &[(&str, &str)] = &[("Hant", "Noto Sans HK")];

/// A file's style, as its name table gives it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Style {
    Regular,
    Bold,
    Italic,
    BoldItalic,
    /// A variable font: its named instances are its styles.
    Variable,
}

impl Style {
    fn parse(s: &str) -> Option<Self> {
        Some(match s {
            "Regular" => Self::Regular,
            "Bold" => Self::Bold,
            "Italic" => Self::Italic,
            "Bold Italic" => Self::BoldItalic,
            "Variable" => Self::Variable,
            _ => return None,
        })
    }

    /// The style's name as font name tables write it ("Bold Italic"); "Variable" for a variable font.
    pub fn name(self) -> &'static str {
        match self {
            Self::Regular => "Regular",
            Self::Bold => "Bold",
            Self::Italic => "Italic",
            Self::BoldItalic => "Bold Italic",
            Self::Variable => "Variable",
        }
    }
}

/// Where a file comes from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Source {
    /// In git under src/vendor/fonts, at the entry's path.
    Vendor,
    /// Downloaded from this pinned URL (scripts/fonts-fetch.sh).
    Url(&'static str),
}

/// One catalogue file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    /// The family the file's faces go by ("Carlito").
    pub family: &'static str,
    pub style: Style,
    /// The Word fonts this file has the advance widths of ("Calibri"); empty for a font that only stands in.
    pub twin_of: Vec<&'static str>,
    /// Under src/vendor/fonts for a vendored file; otherwise the file's name in the bucket and the fetch folder.
    pub path: &'static str,
    /// The file's SHA-256, 64 lowercase hex digits: its address in the bucket.
    pub sha256: &'static str,
    /// The file's size in bytes.
    pub bytes: u64,
    pub source: Source,
    /// The licence file's path under src/vendor/fonts (every licence is in git).
    pub licence: &'static str,
    pub version: &'static str,
}

impl Entry {
    /// The file's name, the last part of its path: its name in the bucket under `fonts/<sha256>/`.
    pub fn file_name(&self) -> &'static str {
        file_name(self.path)
    }

    /// The licence file's name, served beside the font as `fonts/<sha256>/<licence file name>`.
    pub fn licence_file_name(&self) -> &'static str {
        file_name(self.licence)
    }

    /// The file's address under the bucket's public URL: `<sha256>/<file name>`.
    pub fn address(&self) -> String {
        format!("{}/{}", self.sha256, self.file_name())
    }

    /// Whether `bytes` are this file: its size and SHA-256. A runtime adds a downloaded or cached file only when they are,
    /// so no font of the wrong bytes ever reaches the database.
    pub fn check(&self, bytes: &[u8]) -> Result<(), Mismatch> {
        let got = sha256_hex(bytes);
        if bytes.len() as u64 == self.bytes && got == self.sha256 {
            Ok(())
        } else {
            Err(Mismatch {
                file: self.file_name(),
                bytes: bytes.len() as u64,
                sha256: got,
            })
        }
    }
}

/// `bytes`' SHA-256 as 64 lowercase hex digits.
pub fn sha256_hex(bytes: &[u8]) -> String {
    let digest = Sha256::digest(bytes);
    let mut hex = String::with_capacity(64);
    for b in digest.iter() {
        hex.push_str(&format!("{b:02x}"));
    }
    hex
}

/// Bytes that are not the catalogue file they were fetched as.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Mismatch {
    pub file: &'static str,
    /// The size and SHA-256 the bytes have.
    pub bytes: u64,
    pub sha256: String,
}

impl fmt::Display for Mismatch {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{} arrived as {} bytes with sha256 {}, not the catalogue's file",
            self.file, self.bytes, self.sha256
        )
    }
}

impl std::error::Error for Mismatch {}

fn file_name(path: &'static str) -> &'static str {
    path.rsplit('/').next().unwrap_or(path)
}

/// A catalogue line that does not parse: its 1-based line number and what is wrong.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LineError {
    pub line: usize,
    pub reason: &'static str,
}

impl fmt::Display for LineError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "catalogue.txt line {}: {}", self.line, self.reason)
    }
}

impl std::error::Error for LineError {}

/// Parses catalogue text: one entry for each line that is not blank or a `#` comment.
pub fn parse(text: &'static str) -> Vec<Result<Entry, LineError>> {
    text.lines()
        .enumerate()
        .filter(|(_, l)| !l.trim().is_empty() && !l.trim_start().starts_with('#'))
        .map(|(i, l)| {
            parse_line(l).map_err(|reason| LineError {
                line: i + 1,
                reason,
            })
        })
        .collect()
}

/// The number of ` | ` separated fields a line has.
const FIELDS: usize = 9;

fn parse_line(line: &'static str) -> Result<Entry, &'static str> {
    let fields: Vec<&'static str> = line.split('|').map(str::trim).collect();
    let [
        family,
        style,
        twin_of,
        path,
        sha256,
        bytes,
        source,
        licence,
        version,
    ] = <[&'static str; FIELDS]>::try_from(fields).map_err(|_| "a line has nine fields")?;
    if family.is_empty() || path.is_empty() || licence.is_empty() || version.is_empty() {
        return Err("family, path, licence and version are required");
    }
    let style =
        Style::parse(style).ok_or("style is Regular, Bold, Italic, Bold Italic or Variable")?;
    if sha256.len() != 64
        || !sha256
            .bytes()
            .all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
    {
        return Err("sha256 is 64 lowercase hex digits");
    }
    let bytes: u64 = bytes.parse().map_err(|_| "bytes is a whole number")?;
    let source = match source {
        "vendor" => Source::Vendor,
        url if url.starts_with("https://") => Source::Url(url),
        _ => return Err("source is vendor or an https URL"),
    };
    let twin_of: Vec<&'static str> = twin_of
        .split(',')
        .map(str::trim)
        .filter(|t| !t.is_empty())
        .collect();
    Ok(Entry {
        family,
        style,
        twin_of,
        path,
        sha256,
        bytes,
        source,
        licence,
        version,
    })
}

/// Every catalogue entry, in the file's order. A line that does not parse is left out and logged (the tests fail on it).
pub fn entries() -> &'static [Entry] {
    static ENTRIES: LazyLock<Vec<Entry>> = LazyLock::new(|| {
        let mut entries = Vec::new();
        for line in parse(TEXT) {
            match line {
                Ok(entry) => entries.push(entry),
                Err(e) => log::error!("{e}"),
            }
        }
        entries
    });
    &ENTRIES
}

/// The entries of `family` (any ASCII case), every style of it.
pub fn by_family(family: &str) -> impl Iterator<Item = &'static Entry> {
    let family = family.trim().to_string();
    entries()
        .iter()
        .filter(move |e| e.family.eq_ignore_ascii_case(&family))
}

/// Whether the catalogue serves `family`.
pub fn has_family(family: &str) -> bool {
    by_family(family).next().is_some()
}

/// The catalogue family a missing family should be drawn in: the first of its `stand_ins` that the catalogue serves, unless
/// a family before it is already loaded (`is_loaded`), it is loaded itself, or the missing family is loaded now. A catalogue font counts as there on every
/// device, whether it has arrived yet or not, so every device that lacks the family draws it with the same font.
pub fn wanted(missing: &MissingFamily, is_loaded: impl Fn(&str) -> bool) -> Option<&'static str> {
    // Its own faces may have arrived since it was reported.
    if is_loaded(&missing.family) {
        return None;
    }
    for stand_in in &missing.stand_ins {
        if is_loaded(stand_in) {
            return None;
        }
        if let Some(entry) = by_family(stand_in).next() {
            return Some(entry.family);
        }
    }
    None
}

/// The name of `entry`'s licence: Caladea's 2013 release is under the Apache License 2.0, every other file under the SIL Open
/// Font License 1.1 (the tests read each licence file).
pub fn licence_name(entry: &Entry) -> &'static str {
    if entry.family == "Caladea" {
        "Apache License 2.0"
    } else {
        "SIL Open Font License 1.1"
    }
}

/// Whether `entry` has the advance widths of `original` (any ASCII case).
pub fn is_twin(original: &str, entry: &Entry) -> bool {
    let original = original.trim();
    entry
        .twin_of
        .iter()
        .any(|t| t.eq_ignore_ascii_case(original))
}

/// The catalogue family that is a twin of `original` ("Carlito" for "Calibri"), if there is one.
pub fn twin_family(original: &str) -> Option<&'static str> {
    entries()
        .iter()
        .find(|e| is_twin(original, e))
        .map(|e| e.family)
}

#[cfg(test)]
mod tests {
    use std::path::{Path, PathBuf};

    use super::{Entry, Source, Style, entries, parse, wanted};
    use crate::{FontDb, MissingFamily};

    /// The google/fonts commit the downloaded files are pinned to.
    const PINNED: &str = "https://raw.githubusercontent.com/google/fonts/5bb28733cec313b63fbd415b574b5ae35c8aa8b8/ofl/";

    fn vendor() -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../src/vendor/fonts")
    }

    /// The file's bytes: from git, or for a downloaded file from fonts-fetch.sh's folder (`SUPER_FONTS_DIR`, laid out as
    /// the bucket is) when it is set and holds the file.
    fn bytes(entry: &Entry) -> Option<Vec<u8>> {
        match entry.source {
            Source::Vendor => Some(
                std::fs::read(vendor().join(entry.path))
                    .unwrap_or_else(|e| panic!("{} is in git: {e}", entry.path)),
            ),
            Source::Url(_) => {
                let dir = std::env::var_os("SUPER_FONTS_DIR")?;
                std::fs::read(Path::new(&dir).join(entry.address())).ok()
            }
        }
    }

    #[test]
    fn every_line_parses() {
        let lines = parse(super::TEXT);
        let errors: Vec<String> = lines
            .iter()
            .filter_map(|l| l.as_ref().err().map(ToString::to_string))
            .collect();
        assert!(errors.is_empty(), "{errors:?}");
        assert_eq!(entries().len(), lines.len());
        // Carlito, Caladea and Liberation's three families in four styles each, Selawik in two, four Noto files.
        assert_eq!(entries().len(), 4 + 4 + 12 + 2 + 4);
        let bad = parse("Carlito | Regular | Calibri | a.ttf | 00 | 1 | vendor | OFL.txt | 1");
        assert!(bad[0].is_err(), "a short sha256 is refused");
    }

    #[test]
    fn every_file_is_its_line_by_size_hash_and_name_table() {
        for entry in entries() {
            let Some(data) = bytes(entry) else {
                eprintln!(
                    "{} is not in SUPER_FONTS_DIR: its hash and names are not checked",
                    entry.path
                );
                continue;
            };
            assert_eq!(entry.check(&data), Ok(()), "{}", entry.path);
            let db = FontDb::with_font_dirs(vec![]);
            assert!(db.add_font(data) > 0, "{} parses", entry.path);
            let styles = db.styles(entry.family);
            match entry.style {
                Style::Variable => {
                    for s in ["Regular", "Bold"] {
                        assert!(
                            styles.iter().any(|x| x == s),
                            "{} has {s}: {styles:?}",
                            entry.path
                        );
                    }
                }
                style => assert!(
                    styles.iter().any(|x| x == style.name()),
                    "{} is {} {}: {styles:?}",
                    entry.path,
                    entry.family,
                    style.name()
                ),
            }
        }
    }

    #[test]
    fn every_licence_is_open_and_in_git_and_every_source_pinned() {
        for entry in entries() {
            let text = std::fs::read_to_string(vendor().join(entry.licence))
                .unwrap_or_else(|e| panic!("{} is in git: {e}", entry.licence));
            let ofl = text.contains("SIL OPEN FONT LICENSE Version 1.1");
            let apache = text.contains("Apache License") && text.contains("Version 2.0");
            assert!(ofl || apache, "{} is OFL 1.1 or Apache 2.0", entry.licence);
            let named = if apache {
                "Apache License 2.0"
            } else {
                "SIL Open Font License 1.1"
            };
            assert_eq!(super::licence_name(entry), named, "{}", entry.licence);
            if let Source::Url(url) = entry.source {
                assert!(url.starts_with(PINNED), "{url} is at the pinned commit");
            }
        }
    }

    #[test]
    fn no_line_names_a_microsoft_font() {
        const MICROSOFT: &[&str] = &[
            "aptos",
            "calibri",
            "cambria",
            "segoe",
            "arial",
            "times new roman",
            "courier new",
            "consolas",
            "pmingliu",
            "mingliu",
            "dfkai",
            "jhenghei",
            "yahei",
            "dengxian",
            "simsun",
            "wingdings",
            "symbol",
        ];
        for entry in entries() {
            let names = format!("{} {}", entry.family, entry.path).to_lowercase();
            for m in MICROSOFT {
                assert!(!names.contains(m), "{names} names {m}");
            }
        }
    }

    fn wanted_for(family: &str, loaded: &[&str]) -> Option<&'static str> {
        let missing = MissingFamily {
            family: family.to_string(),
            stand_in: crate::FALLBACK_FAMILY,
            stand_ins: crate::word::stand_ins(family).to_vec(),
        };
        wanted(&missing, |f| {
            loaded.iter().any(|l| l.eq_ignore_ascii_case(f))
        })
    }

    #[test]
    fn each_family_wants_the_open_font_every_device_can_have() {
        for (family, font) in [
            ("Calibri", "Carlito"),
            ("Aptos", "Carlito"),
            ("Aptos Display", "Carlito"),
            ("Engine Fonts Unknown Sans", "Carlito"),
            ("Cambria", "Caladea"),
            ("Engine Fonts Unknown Serif", "Caladea"),
            ("Arial", "Liberation Sans"),
            ("Times New Roman", "Liberation Serif"),
            ("Courier New", "Liberation Mono"),
            ("Segoe UI", "Selawik"),
            ("PMingLiU", "Noto Serif HK"),
            ("新細明體", "Noto Serif HK"),
            ("MingLiU_HKSCS-ExtB", "Noto Serif HK"),
            ("微軟正黑體", "Noto Sans HK"),
            ("等线", "Noto Sans SC"),
            ("SimSun", "Noto Serif SC"),
        ] {
            assert_eq!(wanted_for(family, &[]), Some(font), "{family}");
        }
        // A Windows desktop without Aptos has Arial: it still wants Carlito, as the web does.
        assert_eq!(
            wanted_for("Aptos", &["Arial", "Source Sans 3"]),
            Some("Carlito")
        );
        assert_eq!(wanted_for("Calibri", &["Calibri"]), None, "Calibri arrived");
        assert_eq!(
            wanted_for("Calibri", &["Carlito"]),
            None,
            "Carlito is there"
        );
        // Courier New comes before Liberation Mono: a device that has it wants nothing.
        assert_eq!(wanted_for("Consolas", &["Courier New"]), None);
        assert_eq!(
            wanted_for("Symbol", &[]),
            None,
            "no open font stands in for Symbol"
        );
    }

    #[test]
    fn a_file_of_other_bytes_is_refused() {
        let carlito = &entries()[0];
        assert!(carlito.check(b"not a font").is_err());
        assert_eq!(
            super::sha256_hex(b"abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
        assert!(super::is_twin("calibri", carlito));
        assert_eq!(super::twin_family("Arial"), Some("Liberation Sans"));
        assert_eq!(super::twin_family("Aptos"), None);
        assert_eq!(
            carlito.address(),
            format!("{}/Carlito-Regular.ttf", carlito.sha256)
        );
        assert_eq!(carlito.licence_file_name(), "OFL.txt");
    }
}
