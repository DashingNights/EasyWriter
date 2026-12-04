//! The cross-device claim: a document laid out with this machine's
//! fonts and laid out again as a device without them, which draws Calibri, Cambria, Arial, Times New Roman, Courier New,
//! Segoe UI, PMingLiU and Microsoft JhengHei with the catalogue's open fonts, breaks every unkerned paragraph's lines and
//! starts every page at the same place. Ignored: it needs Windows with those fonts installed, and fonts-fetch.sh's folder
//! (`SUPER_FONTS_DIR`) for the Chinese fonts.
//!   bash scripts/fonts-fetch.sh; SUPER_FONTS_DIR=<that folder> cargo test -p ew-doc-layout --test it fonts:: -- --ignored --nocapture
//!
//! Each layout runs in a child process of its own, since the font database is the process's: one with the system fonts,
//! one that scans no folders (`FontDb::init_global`) and holds the bundled faces and the catalogue's files.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use ew_doc::{CharProps, Document, Paragraph, StoryRef, para_block};
use ew_doc_layout::{LayoutCache, LayoutOptions, Placed, ViewMode, layout};
use ew_fonts::FontDb;
use ew_fonts::catalogue::{self, Source};

/// The child's mode, and the file it writes its layout to.
pub(crate) const MODE_VAR: &str = "SUPER_FONTS_TEST_MODE";
pub(crate) const OUT_VAR: &str = "SUPER_FONTS_TEST_OUT";

const ENGLISH: &str = "The committee met on a wet Thursday to decide which of the three bridges would be repaired first. \
Nobody disagreed that the old iron crossing by the mill was the worst, yet the ferry company argued, with some force, that its \
landing would flood again before spring. Figures were read aloud: 4,180 crossings a week, 312 lorries, a cost of £1.7 million. ";

/// Cantonese prose with Hong Kong characters (嘅, 冇, 咗, 啲) and full-width punctuation.
const CANTONESE: &str = "今日落咗一朝雨，街市啲人都冇乜心機做生意。阿婆話佢嘅菜檔開咗三十幾年，從來未見過咁靜嘅禮拜六。\
隔籬賣魚嘅阿叔笑住講：「冇人嚟就早啲收檔，返屋企煲啲湯飲吓都好。」我買咗兩斤菜心同一條鯇魚，行過電車站嗰陣，\
雨已經停咗，天邊仲有少少光。";

/// What a family's paragraphs are set in: the run's font, its East Asian font, and the text.
struct Set {
    font: &'static str,
    font_ea: Option<&'static str>,
    text: String,
    plain: usize,
    kerned: usize,
}

fn sets() -> Vec<Set> {
    let english = ENGLISH.repeat(5);
    let latin = |font| Set {
        font,
        font_ea: None,
        text: english.clone(),
        plain: 20,
        kerned: 4,
    };
    let chinese = |font_ea| Set {
        font: "Times New Roman",
        font_ea: Some(font_ea),
        text: CANTONESE.repeat(3),
        plain: 10,
        kerned: 1,
    };
    vec![
        latin("Calibri"),
        latin("Cambria"),
        latin("Arial"),
        latin("Times New Roman"),
        latin("Courier New"),
        latin("Segoe UI"),
        chinese("PMingLiU"),
        chinese("Microsoft JhengHei"),
    ]
}

/// Whether a paragraph's line breaks must match: unkerned text, and kerned text in a twin that kerns as its original does
/// (Calibri Regular and Liberation's). Other kerned text is reported.
fn asserted(family: &str, kerned: bool) -> bool {
    !kerned
        || matches!(
            family,
            "Calibri" | "Arial" | "Times New Roman" | "Courier New"
        )
}

/// The document, and each block's family and whether it is kerned. The paragraphs whose breaks are only reported come
/// last, so the page starts before them can be compared.
fn document() -> (Document, Vec<(&'static str, bool)>) {
    let mut paras: Vec<(Paragraph, (&'static str, bool))> = Vec::new();
    for set in sets() {
        let kinds =
            std::iter::repeat_n(false, set.plain).chain(std::iter::repeat_n(true, set.kerned));
        for kerned in kinds {
            let props = CharProps {
                font: Some(set.font.into()),
                font_ea: set.font_ea.map(Into::into),
                size: Some(11.0),
                kern: Some(if kerned { 1.0 } else { 0.0 }),
                ..CharProps::default()
            };
            let family = set.font_ea.unwrap_or(set.font);
            paras.push((Paragraph::with_text(&set.text, props), (family, kerned)));
        }
    }
    paras.sort_by_key(|(_, (family, kerned))| !asserted(family, *kerned));
    let mut doc = Document::new();
    let mut kinds = Vec::new();
    doc.body = paras
        .into_iter()
        .map(|(p, kind)| {
            kinds.push(kind);
            para_block(p)
        })
        .collect();
    (doc, kinds)
}

/// One layout: each body block's line starts (byte offsets), and each page's first (block, offset).
#[derive(Serialize, Deserialize, Debug, PartialEq)]
pub(crate) struct Breaks {
    pub(crate) lines: Vec<Vec<usize>>,
    pub(crate) pages: Vec<(usize, usize)>,
}

pub(crate) fn lay_out(doc: &Document) -> Breaks {
    let opts = LayoutOptions {
        view: ViewMode::Print,
        proofing: false,
        ..Default::default()
    };
    let l = layout(doc, &mut LayoutCache::default(), &opts);
    let mut lines: Vec<Vec<usize>> = vec![Vec::new(); doc.body.len()];
    let mut pages = Vec::new();
    for page in &l.pages {
        let mut first = None;
        for item in &page.items {
            let Placed::Lines {
                story: StoryRef::Body,
                path,
                para,
                l0,
                l1,
                ..
            } = item
            else {
                continue;
            };
            if path.depth() != 0 {
                continue;
            }
            let block = path.last();
            for line in para.lines.get(*l0..*l1).unwrap_or(&[]) {
                first.get_or_insert((block, line.start));
                if let Some(v) = lines.get_mut(block) {
                    v.push(line.start);
                }
            }
        }
        pages.extend(first);
    }
    Breaks { lines, pages }
}

/// The catalogue's files: from git, or from fonts-fetch.sh's folder.
fn add_catalogue_fonts() {
    let vendor = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../src/vendor/fonts");
    let fetched = std::env::var_os("SUPER_FONTS_DIR").map(PathBuf::from);
    for entry in catalogue::entries() {
        let path = match (entry.source, &fetched) {
            (Source::Vendor, _) => vendor.join(entry.path),
            (Source::Url(_), Some(dir)) => dir.join(entry.address()),
            (Source::Url(_), None) => panic!(
                "set SUPER_FONTS_DIR to the folder scripts/fonts-fetch.sh filled, for {}",
                entry.file_name()
            ),
        };
        let bytes = std::fs::read(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
        assert_eq!(entry.check(&bytes), Ok(()), "{}", path.display());
        FontDb::global().add_font(bytes);
    }
    let lists: Vec<(String, Vec<String>)> = catalogue::SCRIPT_FONTS
        .iter()
        .map(|(script, family)| (script.to_string(), vec![family.to_string()]))
        .collect();
    ew_fonts::set_script_fonts(lists);
}

/// Runs this test binary again as the child `test` (its path from the binary's root, as `module_path!()` gives it), which
/// lays a document out in `mode` and writes it to `OUT_VAR`, and reads what it wrote.
pub(crate) fn child(test: &str, mode: &str) -> Breaks {
    let out = std::env::temp_dir().join(format!("super-fonts-{mode}-{}.json", std::process::id()));
    let name = test.trim_start_matches("it::");
    let run = std::process::Command::new(std::env::current_exe().expect("the test binary"))
        .args([name, "--exact", "--include-ignored"])
        .env(MODE_VAR, mode)
        .env(OUT_VAR, &out)
        .output()
        .expect("the child runs");
    let stdout = String::from_utf8_lossy(&run.stdout);
    assert!(
        run.status.success() && stdout.contains("1 passed"),
        "{mode}: {stdout}{}",
        String::from_utf8_lossy(&run.stderr)
    );
    let text = std::fs::read_to_string(&out).expect("the child's layout");
    let _ = std::fs::remove_file(&out);
    serde_json::from_str(&text).expect("the child's JSON")
}

#[test]
#[ignore = "needs Windows with Calibri, Cambria, Arial, Times New Roman, Courier New, Segoe UI, PMingLiU and Microsoft JhengHei, and SUPER_FONTS_DIR"]
fn cross_device_line_breaks() {
    if let Some(mode) = std::env::var_os(MODE_VAR) {
        if mode == "catalogue" {
            assert!(FontDb::init_global(vec![]), "the database is fresh");
            add_catalogue_fonts();
        }
        let (doc, _) = document();
        let breaks = lay_out(&doc);
        let out = std::env::var_os(OUT_VAR).expect("the output file");
        std::fs::write(out, serde_json::to_string(&breaks).expect("JSON")).expect("written");
        return;
    }
    let system = FontDb::with_font_dirs(ew_fonts::system_font_dirs());
    system.load_system_fonts();
    let (_, kinds) = document();
    for (family, _) in &kinds {
        if !system.has_family(family) {
            println!("{family} is not installed: nothing to compare");
            return;
        }
    }
    let test = concat!(module_path!(), "::cross_device_line_breaks");
    let installed = child(test, "system");
    let open = child(test, "catalogue");
    let mut failures = Vec::new();
    for (block, (family, kerned)) in kinds.iter().enumerate() {
        let (a, b) = (&installed.lines[block], &open.lines[block]);
        if a == b {
            continue;
        }
        let what = format!(
            "block {block} ({family}{}): {} lines against {}",
            if *kerned { ", kerned" } else { "" },
            a.len(),
            b.len()
        );
        let asserted = asserted(family, *kerned);
        println!("{}{what}", if asserted { "DIFFERS " } else { "reported " });
        if asserted {
            failures.push(what);
        }
    }
    println!(
        "{} pages with the installed fonts, {} with the open ones",
        installed.pages.len(),
        open.pages.len()
    );
    assert!(failures.is_empty(), "{failures:#?}");
    let reported_from = kinds
        .iter()
        .position(|(family, kerned)| !asserted(family, *kerned))
        .unwrap_or(kinds.len());
    let before = |b: &Breaks| -> Vec<(usize, usize)> {
        b.pages
            .iter()
            .copied()
            .filter(|(block, _)| *block < reported_from)
            .collect()
    };
    assert_eq!(
        before(&installed),
        before(&open),
        "every page starts at the same place"
    );
}
