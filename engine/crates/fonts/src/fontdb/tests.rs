#[cfg(not(target_arch = "wasm32"))]
pub(crate) mod sysfonts;

#[test]
#[cfg(not(target_arch = "wasm32"))]
fn occasional_slow_hinted_glyphs_do_not_turn_hinting_off() {
    let off = |pattern: &[bool]| {
        let face = super::make_face(
            super::FontBytes::Static(super::BUNDLED[0]),
            Source::BuiltIn,
            0,
            "T".into(),
            "Regular".into(),
            "T".into(),
            Vec::new(),
        )
        .unwrap();
        pattern.iter().position(|&slow| face.count_hinted(slow))
    };
    // A face slow throughout stops at the third strike.
    assert_eq!(off(&[true; 5]), Some(2));
    // Three draws slowed by a busy machine among many: hinting stays on.
    let mut busy = vec![false; 100];
    busy.extend([true; 3]);
    assert_eq!(off(&busy), None);
    // Slow glyphs spread among fast ones still stop it once they are one in 16.
    let spread: Vec<bool> = (0..64).map(|i| i % 8 == 7).collect();
    assert_eq!(off(&spread), Some(23));
}
#[test]
#[ignore = "requires a locally licensed kaiu.ttf; set EW_TEST_KAI_FONT"]
fn kai_contours_include_complete_character_body() {
    use kurbo::Shape;
    let path = std::env::var_os("EW_TEST_KAI_FONT").expect("set EW_TEST_KAI_FONT");
    let db = super::FontDb::with_font_dirs(vec![]);
    db.set_system_fallback(false);
    assert!(db.add_font(std::fs::read(path).unwrap()) > 0);
    let face = db.face("DFKai-SB", "Regular");
    assert_eq!(face.family, "DFKai-SB");
    for ch in ['中', '文', '契', '約'] {
        let outline = face.glyph_outline(face.glyph_for(ch));
        let bounds = outline.bounding_box();
        eprintln!("{ch}: {bounds:?}, upem={}", face.upem);
        assert!(
            bounds.width() > face.upem * 0.5,
            "{ch}: missing horizontal strokes"
        );
        assert!(
            bounds.height() > face.upem * 0.5,
            "{ch}: missing vertical strokes"
        );
        assert!(std::sync::Arc::ptr_eq(
            &db.outline(&face, face.glyph_for(ch)),
            &db.outline(&face, face.glyph_for(ch))
        ));
    }
}

use super::*;

#[test]
#[cfg(windows)]
fn windows_font_folders_put_the_system_before_the_user_and_office() {
    // EasyWriter's engine-fonts.test.mjs: the system's fonts, the per-user fonts, then Office's cloud fonts.
    assert_eq!(
        super::names::windows_font_dirs(Some("W:\\Win".into()), Some("L:\\Local".into())),
        vec![
            std::path::PathBuf::from("W:\\Win\\Fonts"),
            std::path::PathBuf::from("L:\\Local\\Microsoft\\Windows\\Fonts"),
            std::path::PathBuf::from("L:\\Local\\Microsoft\\FontCache\\4\\CloudFonts"),
        ]
    );
    // A missing LOCALAPPDATA leaves out the two folders under it; a missing WINDIR is C:\Windows.
    assert_eq!(
        super::names::windows_font_dirs(Some("W:\\Win".into()), None),
        vec![std::path::PathBuf::from("W:\\Win\\Fonts")]
    );
    assert_eq!(
        super::names::windows_font_dirs(None, None),
        vec![std::path::PathBuf::from("C:\\Windows\\Fonts")]
    );
}

/// A catalog entry of a face named by its file, at `revision` and `modified` seconds after the epoch, found under root `root`.
#[cfg(not(target_arch = "wasm32"))]
fn catalog_entry(
    file: &str,
    family: &str,
    style: &str,
    revision: f64,
    modified: u64,
    root: usize,
) -> super::names::CatalogEntry {
    super::names::CatalogEntry {
        family: family.into(),
        style: style.into(),
        legacy: family.into(),
        full_name: None,
        postscript: None,
        local: Vec::new(),
        east_asian: false,
        path: file.into(),
        revision,
        math: false,
        modified: Some(std::time::UNIX_EPOCH + std::time::Duration::from_secs(modified)),
        root,
    }
}

#[test]
#[cfg(not(target_arch = "wasm32"))]
fn of_the_revisions_of_a_face_the_highest_wins_then_the_newest_file() {
    let kept = |entries: Vec<super::names::CatalogEntry>| -> Vec<String> {
        super::catalog::choose(entries)
            .into_iter()
            .map(|e| e.path.to_string_lossy().into_owned())
            .collect()
    };
    // The engine-fonts.test.mjs case: revision 1.3 modified 2, then the Bold, in their input order.
    let faces = vec![
        catalog_entry("a", "Aptos", "Regular", 1.1, 5, 0),
        catalog_entry("b", "Aptos", "Regular", 1.3, 1, 0),
        catalog_entry("c", "Aptos", "Regular", 1.3, 2, 0),
        catalog_entry("d", "Aptos", "Bold", 1.0, 0, 0),
    ];
    assert_eq!(kept(faces), ["c", "d"]);
    // At the same revision and time the earlier folder wins, names compared in any case.
    let faces = vec![
        catalog_entry("x", "Aptos", "Regular", 2.0, 1, 0),
        catalog_entry("y", "APTOS", "regular", 2.0, 1, 1),
    ];
    assert_eq!(kept(faces), ["x"]);
}

/// A copy of `bytes` whose `head.fontRevision` is `rev` (16.16 fixed), as the engine-fonts.test.mjs `withRevision` does.
#[cfg(not(target_arch = "wasm32"))]
fn with_revision(bytes: &[u8], rev: f64) -> Vec<u8> {
    let mut b = bytes.to_vec();
    let tables = u16::from_be_bytes([b[4], b[5]]) as usize;
    for i in 0..tables {
        let at = 12 + i * 16;
        if &b[at..at + 4] == b"head" {
            let offset = u32::from_be_bytes(b[at + 8..at + 12].try_into().unwrap()) as usize;
            b[offset + 4..offset + 8]
                .copy_from_slice(&((rev * 65536.0).round() as u32).to_be_bytes());
        }
    }
    b
}

#[test]
#[cfg(not(target_arch = "wasm32"))]
fn the_cloud_folder_draws_the_newest_revision_of_a_face() {
    let dir = std::env::temp_dir().join(format!("super-fonts-scan-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let system = dir.join("system");
    let cloud = dir.join("cloud");
    std::fs::create_dir_all(&system).unwrap();
    std::fs::create_dir_all(cloud.join("SourceSans3")).unwrap();
    std::fs::write(system.join("notes.txt"), b"not a font").unwrap();
    std::fs::write(system.join("broken.ttf"), b"not a font either").unwrap();
    let bytes = std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/fonts/SourceSans3-Regular.ttf"
    ))
    .unwrap();
    let family = cloud.join("SourceSans3");
    for (name, rev) in [
        ("26205970649.ttf", 1.5),
        ("34532516108.ttf", 2.25),
        ("30000000000.ttf", 1.0),
    ] {
        std::fs::write(family.join(name), with_revision(&bytes, rev)).unwrap();
    }

    let db = FontDb::with_font_dirs(vec![system, cloud]);
    db.set_system_fallback(false);
    let paths = db.family_paths("Source Sans 3");
    assert_eq!(paths.len(), 1, "one revision of the face: {paths:?}");
    assert_eq!(
        paths[0].file_name().and_then(std::ffi::OsStr::to_str),
        Some("34532516108.ttf")
    );
    let entry = {
        let cat = db.read_catalog();
        cat.iter()
            .find(|c| c.family == "Source Sans 3")
            .map(|c| (c.revision, c.math))
    };
    assert_eq!(
        entry,
        Some((2.25, false)),
        "the chosen revision and no MATH table"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
#[cfg(all(unix, not(target_os = "macos"), not(target_arch = "wasm32")))]
fn system_font_dirs_include_the_flatpak_host_folders() {
    // Inside a Flatpak, /usr/share/fonts is the runtime's: the host's fonts are under /run/host (#1937).
    let dirs = system_font_dirs();
    for d in [
        "/usr/share/fonts",
        "/run/host/fonts",
        "/run/host/local-fonts",
        "/run/host/user-fonts",
        "/run/host/user-fonts-legacy",
    ] {
        assert!(
            dirs.contains(&std::path::PathBuf::from(d)),
            "{d} missing from {dirs:?}"
        );
    }
}

#[test]
fn a_capped_outline_is_refused_while_it_is_drawn() {
    // A colour glyph's clip outline stops growing at the payload left.
    let db = FontDb::with_font_dirs(Vec::new());
    db.set_system_fallback(false);
    let face = db.face(FALLBACK_FAMILY, "Regular");
    let gid = face.glyph_for('g');
    let whole = face.glyph_outline(gid);
    let n = whole.elements().len();
    assert!(n > 4, "{n}");
    assert_eq!(
        face.glyph_outline_capped(gid, n)
            .as_ref()
            .map(BezPath::elements),
        Some(whole.elements())
    );
    assert!(face.glyph_outline_capped(gid, n - 1).is_none());
    assert!(face.glyph_outline_capped(gid, 0).is_none());
}

#[test]
fn run_fallback_is_cached_per_char_set() {
    let db = FontDb::with_font_dirs(Vec::new());
    db.set_system_fallback(false);
    let latin = db.face(FALLBACK_FAMILY, "Regular");
    let a = db
        .fallback_for_run(&['分', '类', '分'], latin.id(), false, false)
        .map(|f| f.id());
    // The same set in another order (and without the repeat) is the same entry.
    assert_eq!(
        db.fallback_for_run(&['类', '分'], latin.id(), false, false)
            .map(|f| f.id()),
        a
    );
    {
        let cache = db.run_fallbacks.read().unwrap();
        assert_eq!(
            cache.stamp,
            Some(super::fallback_data::Stamp::Loaded {
                faces: db.read_faces().len(),
                scope: None
            })
        );
        assert_eq!(cache.map.len(), 1);
        assert!(
            cache
                .map
                .contains_key(&(vec!['分', '类'], latin.id(), false, false))
        );
    }
    // Long hostile runs keep the cache bounded.
    let many: Vec<char> = (0x4e00u32..0x4e00 + 50_000)
        .filter_map(char::from_u32)
        .collect();
    for i in 0..30 {
        let _ = db.fallback_for_run(many.get(i..).unwrap_or(&[]), latin.id(), false, false);
    }
    let cache = db.run_fallbacks.read().unwrap();
    assert!(cache.chars <= RUN_FALLBACK_CACHE_CHARS, "{}", cache.chars);
    // Turning the system fallback on or off forgets remembered misses.
    drop(cache);
    db.set_system_fallback(false);
    assert!(db.run_fallbacks.read().unwrap().map.is_empty());
}

/// The issue's run (#1549): Thai letters and digits, Latin letters, digits and the baht sign.
const THAI_RUN: &str = "[D] น้ำ ค่ำ ปั้น ฝั่ง ปู่ ๑๒๓๔๕๖๗๘๙๐ ฿1,250.50";

#[test]
fn a_thai_run_with_latin_falls_back_to_one_face() {
    let db = FontDb::global();
    let chars: Vec<char> = THAI_RUN.chars().filter(|c| !c.is_whitespace()).collect();
    // Needs a Thai font with Latin letters and digits (Tahoma, Leelawadee UI, Thonburi, the
    // TLWG fonts…): Noto Sans Thai alone has none, so no face covers the run.
    if !chars.iter().all(|c| {
        crate::word::resolve("TH Sarabun New", false, false)
            .face
            .covers(*c)
    }) {
        eprintln!("skipped: no Thai font with Latin letters installed");
        return;
    }
    let latin = db.face(FALLBACK_FAMILY, "Regular");
    let f = db
        .fallback_for_run(&chars, latin.id(), false, false)
        .expect("one face covers the run");
    assert_ne!(f.id, latin.id);
    for c in &chars {
        assert!(f.covers(*c), "{} covers {c}", f.family);
    }
    // A Thai font with OpenType tables, as the per-character fallback prefers.
    assert!(f.has_layout_tables(), "{} shapes Thai", f.family);
    // Without system fonts and without craft-fonts' Thai face (built in since craft-fonts
    // 3d9ab3a1) no bundled face covers Thai: the caller keeps the per-character path.
    let bundled = FontDb::with_font_dirs(Vec::new());
    bundled.set_system_fallback(false);
    let latin = bundled.face(FALLBACK_FAMILY, "Regular");
    // Expected from the embedded font list, not from the database under test.
    let thai_bundled = crate::CRAFT_FONTS
        .iter()
        .any(|f| f.scripts.contains(&"Thai"));
    assert_eq!(bundled.fallback_for('น', 0).is_some(), thai_bundled);
    assert_eq!(
        bundled
            .fallback_for_run(&chars, latin.id(), false, false)
            .is_some(),
        thai_bundled
    );
}

/// With only bundled Latin faces and no system fallback, a Thai run has no single covering face,
/// so run-level fallback declines. This test asserts that `fallback_for_run` returns `None`; the
/// caller's per-character path is not exercised here.
#[test]
fn a_run_without_a_covering_face_keeps_the_per_character_path() {
    // Use only this repository's Latin faces. Optional craft-fonts inputs can contain a
    // complete Thai face even when system font loading is disabled.
    let bundled = FontDb::with_font_dirs(Vec::new());
    bundled.faces.write().unwrap().retain(|face| {
        BUNDLED
            .iter()
            .any(|bytes| std::ptr::eq(face.data(), *bytes))
    });
    bundled.set_system_fallback(false);
    let latin = bundled.face(FALLBACK_FAMILY, "Regular");
    let chars: Vec<char> = THAI_RUN.chars().filter(|c| !c.is_whitespace()).collect();
    assert!(
        !bundled.faces.read().unwrap().is_empty(),
        "the negative fixture retains real Latin faces"
    );
    assert!(
        bundled
            .faces
            .read()
            .unwrap()
            .iter()
            .all(|face| !face.covers('น'))
    );
    assert!(
        bundled
            .fallback_for_run(&chars, latin.id(), false, false)
            .is_none()
    );
}

#[test]
fn a_family_named_for_a_heavy_weight_is_that_heavy() {
    let face = |bytes: &'static [u8], family: &str| {
        make_face(
            FontBytes::Static(bytes),
            Source::BuiltIn,
            0,
            family.into(),
            "Regular".into(),
            family.into(),
            Vec::new(),
        )
        .unwrap()
    };
    // The file says 400, as the core-fonts Arial Black does: bold must not embolden it again.
    assert_eq!(face(BUNDLED[0], "Arial Black").weight, 900.0);
    assert_eq!(face(BUNDLED[0], "Franklin Gothic Heavy ").weight, 900.0);
    assert_eq!(face(BUNDLED[0], "Segoe UI ExtraBold").weight, 800.0);
    assert_eq!(face(BUNDLED[0], "Blackadder ITC").weight, 400.0);
    assert_eq!(face(BUNDLED[0], "Arial").weight, 400.0);
    // A file that already says it is heavy keeps its own weight (Lato Heavy is 800, not 900).
    assert_eq!(face(BUNDLED[1], "Source Sans 3 Heavy").weight, 600.0);
}

#[test]
fn legacy_family_keeps_the_style_words_that_are_not_regular_bold_or_italic() {
    for (family, style, legacy) in [
        ("Roboto", "Regular", "Roboto"),
        ("Roboto", "Bold Italic", "Roboto"),
        ("Roboto", "italic", "Roboto"),
        ("Roboto", "Light", "Roboto Light"),
        ("Roboto", "Light Italic", "Roboto Light"),
        ("Roboto", "Condensed Bold", "Roboto Condensed"),
        ("Inter", "SemiBold", "Inter SemiBold"),
        ("Inter", "ExtraBold  Italic", "Inter ExtraBold"),
        ("Inter", "Medium {wght:520}", "Inter Medium"),
        ("Inter", "", "Inter"),
    ] {
        assert_eq!(legacy_family(family, style), legacy, "{family} {style}");
    }
}

#[test]
fn faces_are_found_by_their_legacy_family_name() {
    // Bundled static fonts whose name ID 1 differs from the typographic family (#219).
    let db = FontDb::with_font_dirs(vec![]);
    let families = db.families();
    for name in [
        "Inter",
        "Inter Medium",
        "Inter SemiBold",
        "Source Sans 3 Semibold",
        "Source Serif 4 Semibold",
    ] {
        assert!(families.iter().any(|f| f == name), "{name} in {families:?}");
        assert!(db.has_family(name));
    }
    let semibold = db.face("Source Serif 4 Semibold", "Regular");
    assert_eq!(
        (semibold.family.as_str(), semibold.style.as_str()),
        ("Source Serif 4", "Semibold")
    );
    assert_eq!(db.face("inter medium", "Regular").style, "Medium");
    assert_eq!(db.face("Inter SemiBold", "Regular").style, "SemiBold");
    // Bold and italic choose within the faces the legacy name covers; the family's own Bold
    // isn't one of them.
    assert_eq!(db.face("Source Serif 4 Semibold", "Bold").style, "Semibold");
    assert_eq!(
        db.face("Source Serif 4 Semibold", "Italic").style,
        "Semibold"
    );
    assert_eq!(db.styles("Source Sans 3 Semibold"), ["Semibold"]);
    // The typographic family is unchanged.
    assert_eq!(db.face("Source Serif 4", "Bold").style, "Bold");
    assert_eq!(db.face("Source Serif 4", "Regular").style, "Regular");
    assert_eq!(
        db.face("Source Serif 4", "Regular").legacy_family,
        "Source Serif 4"
    );
    // Not a name any face has.
    assert!(!db.has_family("Source Serif 4 Light"));
    assert_eq!(
        db.face("Source Serif 4 Light", "Regular").family,
        FALLBACK_FAMILY
    );
}

#[test]
fn a_legacy_named_instance_with_axis_settings_is_made_once() {
    let db = FontDb::with_font_dirs(vec![]);
    let a = db.face("Inter Medium", "Medium {wght:520}");
    let b = db.face("Inter Medium", "Medium {wght:520}");
    assert_eq!(a.id(), b.id());
    assert_eq!(a.legacy_family, "Inter Medium");
}

#[test]
fn full_names_select_exact_faces() {
    let db = FontDb::with_font_dirs(vec![]);
    for style in ["Regular", "Bold", "Italic", "Bold Italic"] {
        let expected = db.face("Source Serif 4", style);
        let f = expected.skrifa().unwrap();
        let full = name(&f, &[StringId::FULL_NAME]).unwrap();
        assert!(db.has_family(&full), "{full}");
        assert_eq!(db.face(&full, "Regular").id(), expected.id());
        let bold = if full == expected.family {
            db.face(&full, "Bold")
        } else {
            expected.clone()
        };
        assert_eq!(db.face(&full.to_ascii_lowercase(), "Bold").id(), bold.id());
    }
    assert!(!db.has_family("NotAFont Bold"));
    assert_eq!(db.face("Source Serif 4", "Regular").style, "Regular");
}

#[test]
fn postscript_names_select_faces() {
    let db = FontDb::with_font_dirs(vec![]);
    for style in ["Regular", "Bold", "Italic", "Bold Italic"] {
        let expected = db.face("Source Serif 4", style);
        let f = expected.skrifa().unwrap();
        let ps = name(&f, &[StringId::POSTSCRIPT_NAME]).unwrap();
        assert!(db.has_family(&ps), "{ps}");
        let actual = db.face(&ps, "Regular");
        assert_eq!(actual.id(), expected.id(), "{ps}");
        assert_eq!(
            db.face(&ps.to_ascii_lowercase(), "Bold").id(),
            expected.id()
        );
    }
    assert!(!db.has_family("NotAFont-Bold"));
    assert_eq!(db.face("Source Serif 4", "Regular").style, "Regular");
}

/// A variable font holding just `name` and `fvar` tables: family "Var Test", one `wght` axis
/// and `instances` named instances, each with its own style name.
fn variable_font(instances: u16) -> Vec<u8> {
    let mut names: Vec<(u16, String)> = vec![(1, "Var Test".into()), (2, "Regular".into())];
    names.extend((0..instances).map(|i| (256 + i, format!("Style {i}"))));
    let mut name = vec![0, 0];
    name.extend_from_slice(&(names.len() as u16).to_be_bytes());
    name.extend_from_slice(&(6 + 12 * names.len() as u16).to_be_bytes());
    let mut strings = Vec::new();
    for (id, text) in &names {
        let utf16: Vec<u8> = text.encode_utf16().flat_map(u16::to_be_bytes).collect();
        for v in [3, 1, 0x409, *id, utf16.len() as u16, strings.len() as u16] {
            name.extend_from_slice(&v.to_be_bytes());
        }
        strings.extend(utf16);
    }
    name.extend(strings);
    let mut fvar = Vec::new();
    for v in [1u16, 0, 16, 2, 1, 20, instances, 8] {
        fvar.extend_from_slice(&v.to_be_bytes());
    }
    fvar.extend_from_slice(b"wght");
    for v in [100u32 << 16, 400 << 16, 900 << 16] {
        fvar.extend_from_slice(&v.to_be_bytes());
    }
    fvar.extend_from_slice(&[0, 0, 0, 2]); // flags, axisNameId
    for i in 0..instances {
        fvar.extend_from_slice(&(256 + i).to_be_bytes());
        fvar.extend_from_slice(&[0, 0]);
        fvar.extend_from_slice(&(400u32 << 16).to_be_bytes());
    }
    mini_font(&[(*b"fvar", fvar), (*b"name", name)])
}

/// A collection listing `font` `members` times.
fn collection_of(font: &[u8], members: u32) -> Vec<u8> {
    let start = 12 + 4 * members;
    let mut out = b"ttcf\0\x01\0\0".to_vec();
    out.extend_from_slice(&members.to_be_bytes());
    for _ in 0..members {
        out.extend_from_slice(&start.to_be_bytes());
    }
    let mut font = font.to_vec();
    let tables = u16::from_be_bytes([font[4], font[5]]) as usize;
    for i in 0..tables {
        let at = 12 + 16 * i + 8;
        let offset = u32::from_be_bytes(font[at..at + 4].try_into().unwrap()) + start;
        font[at..at + 4].copy_from_slice(&offset.to_be_bytes());
    }
    out.extend(font);
    out
}

/// JetBrains Mono renamed "MingLiU JBMono" (a name the interpreter is required for), with its
/// `maxp` twilight-zone size set to `twilight`.
fn hint_reliant_font(twilight: u16) -> Vec<u8> {
    let mut data = std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/fonts/JetBrainsMono-Regular.ttf"
    ))
    .unwrap();
    let utf16 = |s: &str| {
        s.encode_utf16()
            .flat_map(u16::to_be_bytes)
            .collect::<Vec<u8>>()
    };
    for (from, to) in [
        (utf16("JetBrains Mono"), utf16("MingLiU JBMono")),
        (b"JetBrains Mono".to_vec(), b"MingLiU JBMono".to_vec()),
    ] {
        while let Some(at) = data.windows(from.len()).position(|w| w == from) {
            data[at..at + to.len()].copy_from_slice(&to);
        }
    }
    let tables = u16::from_be_bytes([data[4], data[5]]) as usize;
    let entry = (0..tables)
        .map(|i| 12 + 16 * i)
        .find(|e| &data[*e..e + 4] == b"maxp")
        .unwrap();
    let maxp = u32::from_be_bytes(data[entry + 8..entry + 12].try_into().unwrap()) as usize;
    data[maxp + 16..maxp + 18].copy_from_slice(&twilight.to_be_bytes());
    data
}

#[test]
fn a_font_asking_for_huge_hinting_zones_is_drawn_unhinted() {
    // #3692: skrifa's budget counts instructions, not the points each one moves.
    let db = FontDb::with_font_dirs(vec![]);
    db.add_font(hint_reliant_font(660));
    let face = db.face("MingLiU JBMono", "Regular");
    assert_eq!(face.family, "MingLiU JBMono");
    assert!(face.hinter().is_some(), "a real font's zones are hinted");
    assert!(
        !face
            .glyph_outline(face.glyph_for('a'))
            .elements()
            .is_empty()
    );
    let db = FontDb::with_font_dirs(vec![]);
    db.add_font(hint_reliant_font(u16::MAX));
    let face = db.face("MingLiU JBMono", "Regular");
    assert!(
        face.hinter().is_none(),
        "a huge twilight zone is not hinted"
    );
    assert!(
        !face
            .glyph_outline(face.glyph_for('a'))
            .elements()
            .is_empty(),
        "drawn unhinted"
    );
}

#[test]
#[cfg(not(target_arch = "wasm32"))]
fn the_draw_that_turns_hinting_off_is_redrawn_unhinted_for_the_outline_cache() {
    // #3692: the glyph whose slow hinted draw trips the breaker may be misassembled; it must not be
    // what the outline cache keeps.
    let data = hint_reliant_font(660);
    let mut face = super::make_face(
        super::FontBytes::Owned(std::sync::Arc::new(data)),
        Source::Fetched,
        0,
        "MingLiU JBMono".into(),
        "Regular".into(),
        "MingLiU JBMono".into(),
        Vec::new(),
    )
    .unwrap();
    assert!(face.hinter().is_some());
    face.hint_strike = std::time::Duration::ZERO; // every hinted draw is slow
    let gid = face.glyph_for('a');
    assert!(
        face.draw_outline(gid, usize::MAX).hinted,
        "hinted while the breaker is closed"
    );
    assert!(face.draw_outline(gid, usize::MAX).hinted);
    let tripping = face.draw_outline(gid, usize::MAX);
    assert!(
        face.hinting_off.load(std::sync::atomic::Ordering::Relaxed),
        "the third slow draw trips the breaker"
    );
    assert!(!tripping.hinted, "the tripping draw is returned unhinted");
    assert!(!tripping.path.elements().is_empty());
    // And what the cache keeps is that outline.
    let db = FontDb::with_font_dirs(vec![]);
    assert_eq!(db.outline(&face, gid).elements(), tripping.path.elements());
}

#[test]
fn named_instances_and_collection_members_are_capped() {
    // #3716: a file's faces are capped before they are built, however the file multiplies them.
    let font = variable_font(300);
    let faces = font_faces(&skrifa::FontRef::new(&font).unwrap(), 0);
    assert_eq!(
        faces.len(),
        MAX_FILE_FACES + 1,
        "one more than the cap, so a caller can tell"
    );
    assert_eq!(faces[0].style, "Style 0");
    assert_eq!(enumerate_faces(&font, MAX_FILE_FACES).len(), MAX_FILE_FACES);
    // A million members, all the same font: read once, and no more than the cap.
    let started = std::time::Instant::now();
    let ttc = collection_of(BUNDLED[0], 1_000_000);
    let found = enumerate_faces(&ttc, MAX_FILE_FACES);
    assert_eq!(
        found
            .iter()
            .map(|f| (f.family.as_str(), f.style.as_str()))
            .collect::<Vec<_>>(),
        [(FALLBACK_FAMILY, "Regular")]
    );
    let db = FontDb::with_font_dirs(vec![]);
    assert_eq!(db.add_font(collection_of(&font, 1_000_000)), MAX_FILE_FACES);
    // A font the user adds is refused instead.
    assert!(
        matches!(db.install_font("v.ttf", &variable_font(300)), Err(user::UserFontError::Unusable(e)) if e.contains("more than 256"))
    );
    // The face counts above are what tell the old code (a face per member) apart; the time
    // (under 0.1 s on a loaded machine) only backs up "read once", with room for a busy CI.
    assert!(
        started.elapsed() < std::time::Duration::from_secs(10),
        "{:?}",
        started.elapsed()
    );
}

/// Hebrew's fallback is the first installed right-to-left family that covers it, whatever another lookup loaded
/// first: Arial covers Hebrew too, and once it was loaded Hebrew fell back to it rather than to Segoe UI, so the same
/// document laid out two ways in one process (EasyWriter patch).
#[test]
#[cfg(not(target_arch = "wasm32"))]
fn right_to_left_fallback_does_not_depend_on_load_order() {
    let pick = |first: Option<&str>| {
        let db = FontDb::with_font_dirs(system_font_dirs());
        if let Some(f) = first {
            db.face(f, "Regular");
        }
        db.fallback_for('\u{5E9}', 0).map(|f| f.family.clone())
    };
    assert_eq!(pick(Some("Arial")), pick(None));
}

/// Threads asking for the first right-to-left fallback at once all get the preferred family, also when a family further
/// down the list is loaded already (a document named it). A search that found the preferred family marked tried while
/// another search was still loading it took the later one, so the same text fell back two ways in one process: the pdf
/// crate's right-to-left test failed when its two layouts fell either side of that load (EasyWriter patch).
#[test]
#[cfg(not(target_arch = "wasm32"))]
fn concurrent_right_to_left_fallbacks_wait_for_the_preferred_family() {
    let run: Vec<char> = "\u{5E9}\u{5DC}\u{5D5}\u{5DD}".chars().collect();
    let fresh = || FontDb::with_font_dirs(system_font_dirs());
    let probe = fresh();
    let Some(settled) = probe
        .fallback_for_run(&run, 0, false, false)
        .map(|f| f.family.clone())
    else {
        eprintln!("skipped: no installed font has Hebrew");
        return;
    };
    let later = crate::candidates::RTL_FALLBACKS
        .iter()
        .skip_while(|f| !f.eq_ignore_ascii_case(&settled))
        .skip(1)
        .find(|f| probe.has_family(f) && run.iter().all(|c| probe.face(f, "Regular").covers(*c)));
    let Some(later) = later else {
        eprintln!("skipped: no second installed right-to-left fallback has Hebrew");
        return;
    };
    for _ in 0..10 {
        let db = fresh();
        db.face(later, "Regular");
        std::thread::scope(|s| {
            let picks: Vec<_> = (0..8)
                .map(|i| {
                    let (db, run) = (&db, &run);
                    s.spawn(move || {
                        if i % 2 == 0 {
                            db.fallback_for(run[0], 0)
                        } else {
                            db.fallback_for_run(run, 0, false, false)
                        }
                    })
                })
                .collect();
            for p in picks {
                assert_eq!(
                    p.join().unwrap().map(|f| f.family.clone()),
                    Some(settled.clone()),
                    "with {later} loaded first"
                );
            }
        });
    }
}

/// SourceSans3-Regular with a (stub) `MATH` table record added: the files a scan reads for the Equation Options list.
#[cfg(not(target_arch = "wasm32"))]
fn with_math_table(bytes: &[u8]) -> Vec<u8> {
    let tables = u16::from_be_bytes([bytes[4], bytes[5]]) as usize;
    let mut all: Vec<([u8; 4], Vec<u8>)> = (0..tables)
        .map(|i| {
            let at = 12 + i * 16;
            let (offset, len) = (
                u32::from_be_bytes(bytes[at + 8..at + 12].try_into().unwrap()) as usize,
                u32::from_be_bytes(bytes[at + 12..at + 16].try_into().unwrap()) as usize,
            );
            (
                bytes[at..at + 4].try_into().unwrap(),
                bytes[offset..offset + len].to_vec(),
            )
        })
        .collect();
    all.push((*b"MATH", vec![0; 8]));
    all.sort_by_key(|(tag, _)| *tag);
    super::names::mini_font(&all)
}

/// A copy of the font `bytes` with the table `tag` in place of its own (or added).
#[cfg(not(target_arch = "wasm32"))]
fn with_table(bytes: &[u8], tag: [u8; 4], data: Vec<u8>) -> Vec<u8> {
    let tables = u16::from_be_bytes([bytes[4], bytes[5]]) as usize;
    let mut all: Vec<([u8; 4], Vec<u8>)> = (0..tables)
        .map(|i| {
            let at = 12 + i * 16;
            let (offset, len) = (
                u32::from_be_bytes(
                    bytes[at + 8..at + 12]
                        .try_into()
                        .expect("a table record holds four bytes"),
                ) as usize,
                u32::from_be_bytes(
                    bytes[at + 12..at + 16]
                        .try_into()
                        .expect("a table record holds four bytes"),
                ) as usize,
            );
            (
                bytes[at..at + 4].try_into().expect("a tag is four bytes"),
                bytes[offset..offset + len].to_vec(),
            )
        })
        .filter(|(t, _)| *t != tag)
        .collect();
    all.push((tag, data));
    all.sort_by_key(|(t, _)| *t);
    super::names::mini_font(&all)
}

/// A copy of the font `bytes` whose `name` table names it `family` and `style` (IDs 1, 2, 4 and 6, in US English) and gives
/// the family the names `local` ((Windows language ID, name)) in other languages: one of the repository's open fonts under
/// another family name. Its weight and slant stay the file's own.
#[cfg(not(target_arch = "wasm32"))]
fn with_names(bytes: &[u8], family: &str, style: &str, local: &[(u16, &str)]) -> Vec<u8> {
    let utf16 = |s: &str| -> Vec<u8> { s.encode_utf16().flat_map(u16::to_be_bytes).collect() };
    let full = format!("{family} {style}");
    let postscript = format!("{}-{}", family.replace(' ', ""), style.replace(' ', ""));
    let mut records: Vec<(u16, u16, Vec<u8>)> = vec![
        (0x0409, 1, utf16(family)),
        (0x0409, 2, utf16(style)),
        (0x0409, 4, utf16(&full)),
        (0x0409, 6, utf16(&postscript)),
    ];
    records.extend(local.iter().map(|(lang, name)| (*lang, 1, utf16(name))));
    // Sorted by language, then name ID, as the table's records must be (platform and encoding are the same throughout).
    records.sort_by_key(|r| (r.0, r.1));
    let mut name = Vec::new();
    for v in [0u16, records.len() as u16, (6 + 12 * records.len()) as u16] {
        name.extend_from_slice(&v.to_be_bytes());
    }
    let mut offset = 0u16;
    for (lang, id, s) in &records {
        for v in [3u16, 1, *lang, *id, s.len() as u16, offset] {
            name.extend_from_slice(&v.to_be_bytes());
        }
        offset += s.len() as u16;
    }
    for (_, _, s) in &records {
        name.extend_from_slice(s);
    }
    with_table(bytes, *b"name", name)
}

/// A copy of the font `bytes` whose character map holds exactly the inclusive `ranges` (a Windows Unicode full repertoire
/// subtable, format 12), each range drawn from glyph 1 on: a face that covers what a test needs and nothing else.
#[cfg(not(target_arch = "wasm32"))]
fn with_cmap(bytes: &[u8], ranges: &[(u32, u32)]) -> Vec<u8> {
    let groups = ranges.len() as u32;
    let mut cmap = Vec::new();
    // Version 0, one encoding record: platform 3, encoding 10, the subtable right after it.
    for v in [0u16, 1, 3, 10] {
        cmap.extend_from_slice(&v.to_be_bytes());
    }
    cmap.extend_from_slice(&12u32.to_be_bytes());
    cmap.extend_from_slice(&12u16.to_be_bytes());
    cmap.extend_from_slice(&0u16.to_be_bytes());
    for v in [16 + 12 * groups, 0, groups] {
        cmap.extend_from_slice(&v.to_be_bytes());
    }
    for (first, last) in ranges {
        for v in [*first, *last, 1] {
            cmap.extend_from_slice(&v.to_be_bytes());
        }
    }
    with_table(bytes, *b"cmap", cmap)
}

/// One of the repository's open fonts, by its path from the repository's root (engine/assets/fonts, src/vendor/fonts).
#[cfg(not(target_arch = "wasm32"))]
fn repo_font(path: &str) -> Vec<u8> {
    let at = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../..")
        .join(path);
    std::fs::read(&at).unwrap_or_else(|e| panic!("{}: {e}", at.display()))
}

/// The seeded choices of the order properties: splitmix64, as super-host's doc_fuzz.rs draws them.
#[cfg(not(target_arch = "wasm32"))]
struct Rng(u64);

#[cfg(not(target_arch = "wasm32"))]
impl Rng {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }

    fn below(&mut self, n: usize) -> usize {
        (self.next() % n.max(1) as u64) as usize
    }

    fn chance(&mut self) -> bool {
        self.next() & 1 == 1
    }
}

/// The seed and the number of cases of a seeded test, as the workspace's property tests take them: `PROPTEST_RNG_SEED`
/// (package-check.ps1 fixes it, the nightly varies it) and `PROPTEST_CASES`, else `cases`.
#[cfg(not(target_arch = "wasm32"))]
fn seed_and_cases(cases: u64) -> (u64, u64) {
    let read = |name: &str| {
        std::env::var(name)
            .ok()
            .and_then(|v| v.trim().parse::<u64>().ok())
    };
    (
        read("PROPTEST_RNG_SEED").unwrap_or(20_261_124),
        read("PROPTEST_CASES").unwrap_or(cases),
    )
}

#[test]
#[cfg(not(target_arch = "wasm32"))]
fn the_math_families_are_those_whose_font_file_has_a_math_table() {
    let bytes = std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/fonts/SourceSans3-Regular.ttf"
    ))
    .unwrap();
    let dir = std::env::temp_dir().join(format!("super-fonts-math-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let (plain, math) = (dir.join("plain"), dir.join("math"));
    std::fs::create_dir_all(&plain).unwrap();
    std::fs::create_dir_all(&math).unwrap();
    std::fs::write(plain.join("Plain.ttf"), &bytes).unwrap();
    std::fs::write(math.join("Math.ttf"), with_math_table(&bytes)).unwrap();

    let none = FontDb::with_font_dirs(vec![plain]);
    assert!(
        none.math_families().iter().all(|f| f != "Source Sans 3"),
        "a file without a MATH record is not a math font"
    );
    let some = FontDb::with_font_dirs(vec![math]);
    assert!(
        some.math_families().iter().any(|f| f == "Source Sans 3"),
        "{:?}",
        some.math_families()
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// cambria.ttc holds Cambria Regular and Cambria Math, so a lookup of Cambria Math loaded part of Cambria, and Cambria Bold
/// then resolved to that Regular, which layout emboldens (font-resolution.md, "What is wrong": weight 700 in a new database).
#[test]
#[cfg(not(target_arch = "wasm32"))]
fn cambria_bold_is_bold_after_cambria_math() {
    let fresh = || FontDb::with_font_dirs(system_font_dirs());
    let probe = fresh();
    if !probe.has_family("Cambria") || !probe.has_family("Cambria Math") {
        eprintln!("skipped: Cambria is not installed");
        return;
    }
    let db = fresh();
    db.face("Cambria Math", "Regular");
    let bold = db.face("Cambria", "Bold");
    assert_eq!(
        (bold.family.as_str(), bold.style.as_str(), bold.weight),
        ("Cambria", "Bold", 700.0)
    );
}

/// A Han ideograph the run's own fonts lack falls back to DengXian, whatever covering face loaded first: Word drew
/// font-pages-wide.docx's ruby base 漢, whose run names no East Asian font, in DengXian (Word 16.0.20527, with MS
/// Mincho, Meiryo and Batang among Office's cloud fonts), while Super fell back to whichever covering face had loaded first, so
/// the parity test changed when Office downloaded Meiryo. MS Mincho and Meiryo are the two fonts that were
/// first in that incident; on Windows they resolve through Office's cloud fonts folder, which `system_font_dirs` holds.
#[test]
#[cfg(not(target_arch = "wasm32"))]
fn han_fallback_is_dengxian_whatever_loaded_first() {
    let han = '\u{6F22}';
    let fresh = |first: Option<&str>| {
        let db = FontDb::with_font_dirs(system_font_dirs());
        if let Some(f) = first {
            db.face(f, "Regular");
        }
        db
    };
    if !fresh(None).has_family("DengXian") {
        eprintln!("skipped: DengXian is not installed");
        return;
    }
    for first in [
        None,
        Some("MS Gothic"),
        Some("SimSun"),
        Some("Microsoft YaHei"),
        Some("Meiryo"),
        Some("MS Mincho"),
    ] {
        let one = fresh(first).fallback_for(han, 0).map(|f| f.family.clone());
        assert_eq!(
            one.as_deref(),
            Some("DengXian"),
            "one character, {first:?} loaded first"
        );
        let run = fresh(first)
            .fallback_for_run(&[han, '\u{5B57}'], 0, false, false)
            .map(|f| f.family.clone());
        assert_eq!(
            run.as_deref(),
            Some("DengXian"),
            "a run, {first:?} loaded first"
        );
    }
}

/// What a fallback or a lookup by name answered: the face's family and style.
#[cfg(not(target_arch = "wasm32"))]
type Answer = Option<(String, String)>;

#[cfg(not(target_arch = "wasm32"))]
fn answer(face: Option<Arc<FontFace>>) -> Answer {
    face.map(|f| (f.family.clone(), f.style.clone()))
}

/// A Hebrew word: Liberation Sans, Serif and Mono have Hebrew, and no built-in face does.
#[cfg(not(target_arch = "wasm32"))]
const HEBREW_RUN: &[char] = &['\u{5E9}', '\u{5DC}', '\u{5D5}', '\u{5DD}'];

/// One question the order property asks of a database.
#[cfg(not(target_arch = "wasm32"))]
#[derive(Clone, Copy, Debug)]
enum Query {
    /// `fallback_styled(char, nothing excluded, bold, italic)`.
    Char(char, bool, bool),
    /// `fallback_for_run(chars, nothing excluded, bold, italic)`.
    Run(&'static [char], bool, bool),
    /// `face(family, style)`.
    Name(&'static str, &'static str),
}

#[cfg(not(target_arch = "wasm32"))]
impl Query {
    fn ask(self, db: &FontDb) -> Answer {
        match self {
            Query::Char(c, bold, italic) => answer(db.fallback_styled(c, u32::MAX, bold, italic)),
            Query::Run(chars, bold, italic) => {
                answer(db.fallback_for_run(chars, u32::MAX, bold, italic))
            }
            Query::Name(family, style) => answer(Some(db.face(family, style))),
        }
    }
}

/// The order property's queries: Hebrew plain, bold and italic, one character and a word; characters a built-in face has; one
/// no face has; the Simplified Chinese family name 共享体, which two installed families share (`english_family`); and a missing
/// family drawn in the fallback family, which the folder installs a style of beside the built-in ones.
#[cfg(not(target_arch = "wasm32"))]
const ORDER_QUERIES: &[Query] = &[
    Query::Char('\u{5D0}', false, false),
    Query::Char('\u{5D0}', true, false),
    Query::Char('\u{5D0}', false, true),
    Query::Char('\u{20AA}', false, false),
    Query::Char('\u{416}', false, true),
    Query::Char('A', true, false),
    Query::Char('\u{F0001}', false, false),
    Query::Run(HEBREW_RUN, false, false),
    Query::Run(HEBREW_RUN, true, false),
    Query::Run(HEBREW_RUN, true, true),
    Query::Name("\u{5171}\u{4EAB}\u{4F53}", "Regular"),
    Query::Name("\u{5171}\u{4EAB}\u{4F53}", "Bold"),
    Query::Name("\u{5171}\u{4EAB}\u{4F53}", "Italic"),
    Query::Name("Ordfont Missing", "Black"),
];

/// The families the order property may load first, by name.
#[cfg(not(target_arch = "wasm32"))]
const ORDER_LOADABLE: &[&str] = &[
    "Ordfont Liber",
    "Ordfont Serif",
    "Ordfont Mono",
    "Ordfont Carli",
    "Ordfont Calad",
    FALLBACK_FAMILY,
];

/// The order property's font folder: files made from the repository's open fonts under other family names, in path order.
/// Liberation Sans, Serif and Mono have Hebrew; Ordfont Carli and Ordfont Calad share the family name 共享体 in Simplified
/// Chinese; and a Source Sans 3 Black is installed beside the built-in Source Sans 3.
#[cfg(not(target_arch = "wasm32"))]
fn order_folder(name: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("super-fonts-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("a temporary font folder");
    let shared: &[(u16, &str)] = &[(0x0804, "\u{5171}\u{4EAB}\u{4F53}")];
    let liberation = "src/vendor/fonts/liberation";
    let files: [(&str, String, &str, &str, &[(u16, &str)]); 9] = [
        (
            "1-liber.ttf",
            format!("{liberation}/LiberationSans-Regular.ttf"),
            "Ordfont Liber",
            "Regular",
            &[],
        ),
        (
            "2-liber-bold.ttf",
            format!("{liberation}/LiberationSans-Bold.ttf"),
            "Ordfont Liber",
            "Bold",
            &[],
        ),
        (
            "3-liber-italic.ttf",
            format!("{liberation}/LiberationSans-Italic.ttf"),
            "Ordfont Liber",
            "Italic",
            &[],
        ),
        (
            "4-serif.ttf",
            format!("{liberation}/LiberationSerif-Regular.ttf"),
            "Ordfont Serif",
            "Regular",
            &[],
        ),
        (
            "5-mono.ttf",
            format!("{liberation}/LiberationMono-Regular.ttf"),
            "Ordfont Mono",
            "Regular",
            &[],
        ),
        (
            "6-carli.ttf",
            "src/vendor/fonts/carlito/Carlito-Regular.ttf".into(),
            "Ordfont Carli",
            "Regular",
            shared,
        ),
        (
            "7-carli-bold.ttf",
            "src/vendor/fonts/carlito/Carlito-Bold.ttf".into(),
            "Ordfont Carli",
            "Bold",
            shared,
        ),
        (
            "8-calad.ttf",
            "src/vendor/fonts/caladea/Caladea-Regular.ttf".into(),
            "Ordfont Calad",
            "Regular",
            shared,
        ),
        (
            "9-sans-black.ttf",
            "engine/assets/fonts/SourceSans3-Bold.ttf".into(),
            FALLBACK_FAMILY,
            "Black",
            &[],
        ),
    ];
    for (file, from, family, style, local) in files {
        std::fs::write(
            dir.join(file),
            with_names(&repo_font(&from), family, style, local),
        )
        .expect("a font in the temporary folder");
    }
    dir
}

/// What the order property does to a database before it asks its queries.
#[cfg(not(target_arch = "wasm32"))]
#[derive(Clone, Copy, Debug)]
enum Before {
    /// Look the family up by name, which loads it.
    Load(&'static str),
    /// Add the document font of that index.
    Embed(usize),
    /// Add the fetched font of that index.
    Fetch(usize),
    /// Ask the query of that index.
    Ask(usize),
}

/// The fallback and the lookups by name a database gives depend on the installed fonts and the given ones only, never on what
/// loaded first (docs/plans/engine/font-resolution.md, "The invariant" and "Proof"): for seeded choices of families loaded
/// first, document and fetched fonts added first and earlier queries, every query answers as it does in a new database. The
/// document and fetched faces are no fallback, and none has a name a query asks for.
#[test]
#[cfg(not(target_arch = "wasm32"))]
fn fallback_and_lookups_do_not_depend_on_what_loaded_first() {
    let dir = order_folder("order");
    let liberation = "src/vendor/fonts/liberation";
    // A document's own face with Hebrew, and its bold of an installed family that has no bold.
    let embedded: Vec<(Vec<u8>, String)> = vec![
        (
            with_names(
                &repo_font(&format!("{liberation}/LiberationSans-Regular.ttf")),
                "Ordfont Embed",
                "Regular",
                &[],
            ),
            "Ordfont Embed".into(),
        ),
        (
            with_names(
                &repo_font(&format!("{liberation}/LiberationSerif-Bold.ttf")),
                "Ordfont Serif",
                "Bold",
                &[],
            ),
            "Ordfont Serif".into(),
        ),
    ];
    // A fetched face with Hebrew.
    let fetched: Vec<Vec<u8>> = vec![with_names(
        &repo_font(&format!("{liberation}/LiberationMono-Bold.ttf")),
        "Ordfont Fetch",
        "Regular",
        &[],
    )];
    // Each query in a database of its own: nothing ran before it.
    let new: Vec<Answer> = ORDER_QUERIES
        .iter()
        .map(|q| q.ask(&FontDb::with_font_dirs(vec![dir.clone()])))
        .collect();
    assert!(
        new.first().is_some_and(Option::is_some),
        "an installed font has Hebrew"
    );
    let (seed, cases) = seed_and_cases(12);
    for case in 0..cases {
        let mut rng = Rng(seed.wrapping_add(case));
        let mut steps: Vec<Before> = Vec::new();
        steps.extend(
            ORDER_LOADABLE
                .iter()
                .filter(|_| rng.chance())
                .map(|f| Before::Load(f)),
        );
        steps.extend(
            (0..embedded.len())
                .filter(|_| rng.chance())
                .map(Before::Embed),
        );
        steps.extend(
            (0..fetched.len())
                .filter(|_| rng.chance())
                .map(Before::Fetch),
        );
        steps.extend(
            (0..ORDER_QUERIES.len())
                .filter(|_| rng.below(4) == 0)
                .map(Before::Ask),
        );
        for i in (1..steps.len()).rev() {
            steps.swap(i, rng.below(i + 1));
        }
        let db = FontDb::with_font_dirs(vec![dir.clone()]);
        for step in &steps {
            match *step {
                Before::Load(family) => {
                    db.face(family, "Regular");
                }
                Before::Embed(i) => {
                    db.add_document_fonts(vec![embedded[i].clone()]);
                }
                Before::Fetch(i) => {
                    db.add_font_files(vec![fetched[i].clone()]);
                }
                Before::Ask(i) => {
                    ORDER_QUERIES[i].ask(&db);
                }
            }
        }
        for (query, want) in ORDER_QUERIES.iter().zip(&new) {
            assert_eq!(
                &query.ask(&db),
                want,
                "{query:?} after {steps:?} (PROPTEST_RNG_SEED={seed}, case {case})"
            );
        }
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// The bold and italic step reads the installed faces of the fallback family, never a document's: an installed family without
/// an italic, and a document's italic of it, give an italic fallback the installed Regular before and after the document's
/// face arrives (font-resolution.md, "Structure" 3).
#[test]
#[cfg(not(target_arch = "wasm32"))]
fn an_italic_fallback_never_takes_a_documents_italic() {
    let dir = std::env::temp_dir().join(format!("super-fonts-styled-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("a temporary font folder");
    let liberation = "src/vendor/fonts/liberation";
    let regular = repo_font(&format!("{liberation}/LiberationSans-Regular.ttf"));
    std::fs::write(
        dir.join("styl.ttf"),
        with_names(&regular, "Stylfont Liber", "Regular", &[]),
    )
    .expect("a font in the temporary folder");
    let db = FontDb::with_font_dirs(vec![dir.clone()]);
    let italic = || {
        (
            answer(db.fallback_styled('\u{5D0}', u32::MAX, false, true)),
            answer(db.fallback_for_run(HEBREW_RUN, u32::MAX, false, true)),
        )
    };
    let installed = Some(("Stylfont Liber".to_string(), "Regular".to_string()));
    assert_eq!(italic(), (installed.clone(), installed.clone()), "before");
    let document = with_names(
        &repo_font(&format!("{liberation}/LiberationSans-Italic.ttf")),
        "Stylfont Liber",
        "Italic",
        &[],
    );
    assert_eq!(
        db.add_document_fonts(vec![(document, "Stylfont Liber".into())]),
        1
    );
    assert_eq!(
        italic(),
        (installed.clone(), installed),
        "after the document's italic"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// The app's script font is the last tier: an embedded face that maps a Han ideograph is no fallback, the script is reported,
/// and once the script font arrives it draws; with a Han face installed its arrival changes nothing. A document's face named
/// as the script font is refused whether it comes before or after the fetched one, so it can neither stop the fetch nor shadow
/// the fetched face (font-resolution.md, "Structure" 2 and minor objection s-embedded-shadow).
#[test]
#[cfg(not(target_arch = "wasm32"))]
fn the_app_script_font_is_the_last_tier_and_no_document_shadows_it() {
    let _one_at_a_time = super::scope::tests::SCRIPT_FONTS_TESTS
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    set_script_fonts(vec![("Hant".into(), vec!["Hanfont Fetch".into()])]);
    let han = '\u{6F22}';
    let sans = repo_font("engine/assets/fonts/SourceSans3-Regular.ttf");
    let font = |family: &str| {
        with_cmap(
            &with_names(&sans, family, "Regular", &[]),
            &[(0x20, 0x7e), (0x6f22, 0x6f22)],
        )
    };
    let fetched = font("Hanfont Fetch");
    let family = |db: &FontDb| db.fallback_for(han, u32::MAX).map(|f| f.family.clone());

    // No Han face installed: the document's face is no candidate, so the script is missing until its font arrives.
    let db = FontDb::with_font_dirs(Vec::new());
    assert_eq!(
        db.add_document_fonts(vec![(font("Hanfont Embed"), "Hanfont Embed".into())]),
        1
    );
    assert_eq!(family(&db), None, "a document's face is no fallback");
    assert_eq!(db.take_missing_scripts(), ["Hant"]);
    assert!(db.add_font_files(vec![fetched.clone()]) > 0);
    assert_eq!(family(&db).as_deref(), Some("Hanfont Fetch"));

    // A Han face installed: it draws before and after the script font arrives.
    let dir = std::env::temp_dir().join(format!("super-fonts-last-tier-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("a temporary font folder");
    std::fs::write(dir.join("han.ttf"), font("Hanfont Inst"))
        .expect("a font in the temporary folder");
    let db = FontDb::with_font_dirs(vec![dir.clone()]);
    assert_eq!(family(&db).as_deref(), Some("Hanfont Inst"));
    assert!(db.add_font_files(vec![fetched.clone()]) > 0);
    assert_eq!(
        family(&db).as_deref(),
        Some("Hanfont Inst"),
        "the arrival changes nothing"
    );

    // A document's copy of the script font, before and after the fetched one.
    for copy_first in [true, false] {
        let db = FontDb::with_font_dirs(Vec::new());
        let copy = (
            with_names(&fetched, "Hanfont Fetch", "Regular", &[]),
            "Hanfont Fetch".to_string(),
        );
        if copy_first {
            assert_eq!(
                db.add_document_fonts(vec![copy.clone()]),
                0,
                "refused before the fetch"
            );
            assert!(
                !db.has_family("Hanfont Fetch"),
                "so the fetch is still asked for"
            );
        }
        assert!(
            db.add_font_files(vec![fetched.clone()]) > 0,
            "copy first: {copy_first}"
        );
        if !copy_first {
            assert_eq!(
                db.add_document_fonts(vec![copy]),
                0,
                "refused after the fetch"
            );
        }
        let f = db
            .fallback_for(han, u32::MAX)
            .expect("the fetched script font");
        assert_eq!(
            (f.family.as_str(), f.source),
            ("Hanfont Fetch", Source::Fetched),
            "copy first: {copy_first}"
        );
    }
    set_script_fonts(Vec::new());
    let _ = std::fs::remove_dir_all(&dir);
}

/// The design's first table, one character a row: Devanagari, hiragana, Hangul, Thai, two emoji, Hebrew and Han.
#[cfg(not(target_arch = "wasm32"))]
const ROWS: [char; 8] = [
    '\u{915}',
    '\u{3042}',
    '\u{AC00}',
    '\u{E01}',
    '\u{1F600}',
    '\u{2705}',
    '\u{5D0}',
    '\u{6F22}',
];

/// The order property on this machine's own fonts: one character of each row of the design's first table falls back to the
/// same face, plain and bold, whichever of a handful of installed families loaded first (those not installed are skipped).
/// `right_to_left_fallback_does_not_depend_on_load_order` and `han_fallback_is_dengxian_whatever_loaded_first` made general.
#[test]
#[cfg(not(target_arch = "wasm32"))]
fn installed_fallback_does_not_depend_on_what_loaded_first() {
    let fresh = || FontDb::with_font_dirs(system_font_dirs());
    let probe = fresh();
    // Families the design's probe found to change an answer when loaded first, and the laptop's Noto Sans.
    let firsts: Vec<&str> = [
        "Mangal",
        "Noto Sans",
        "MS Gothic",
        "Yu Gothic",
        "Batang",
        "Tahoma",
        "Segoe UI Symbol",
        "Arial",
    ]
    .into_iter()
    .filter(|f| probe.has_family(f))
    .collect();
    let answers = |db: &FontDb| -> Vec<Answer> {
        let mut v = Vec::new();
        for c in ROWS {
            for bold in [false, true] {
                v.push(answer(db.fallback_styled(c, u32::MAX, bold, false)));
            }
        }
        v
    };
    let new = answers(&fresh());
    for first in firsts {
        let db = fresh();
        db.face(first, "Regular");
        assert_eq!(answers(&db), new, "{first} loaded first");
    }
}

/// Devanagari falls back to the first installed family of its list whose faces have it and shape it (GSUB), with a covering
/// face of another family loaded first: the design's order ("Structure" 2, tier 2.1), read from the installed fonts.
#[test]
#[cfg(not(target_arch = "wasm32"))]
fn devanagari_falls_back_to_the_first_installed_family_of_its_list() {
    let ka = '\u{915}';
    let fresh = || FontDb::with_font_dirs(system_font_dirs());
    let probe = fresh();
    let shapes = |family: &str| {
        probe.has_family(family) && {
            let f = probe.face(family, "Regular");
            f.family.eq_ignore_ascii_case(family) && f.covers(ka) && f.has_layout_tables()
        }
    };
    let list = crate::script_fallbacks(ka);
    let Some(want) = list.iter().copied().find(|f| shapes(f)) else {
        eprintln!("skipped: no family of the Devanagari list is installed");
        return;
    };
    // Covering families loaded first: the list's later ones, and others that have Devanagari.
    let covering =
        |family: &&str| probe.has_family(family) && probe.face(family, "Regular").covers(ka);
    let firsts: Vec<&str> = list
        .iter()
        .copied()
        .skip_while(|f| *f != want)
        .skip(1)
        .chain(["Noto Sans", "Aparajita", "Kokila", "Utsaah"])
        .filter(covering)
        .collect();
    if firsts.is_empty() {
        eprintln!("skipped: no other installed family has Devanagari");
        return;
    }
    for first in firsts {
        let db = fresh();
        db.face(first, "Regular");
        assert_eq!(
            db.fallback_for(ka, u32::MAX)
                .map(|f| f.family.clone())
                .as_deref(),
            Some(want),
            "{first} loaded first"
        );
    }
}

/// Hangul falls back to Batang where Batang is installed, with another covering family loaded first, alone and with a Han
/// character in one run: Word drew Hangul body text in Arial runs in Batang (scripts/word-ref/probes/complex-lists.py, and
/// font-resolution.md "What Word does"), and a run of hanja and Hangul reads the Hangul character's row (tier 2.1) after the
/// Han list's DengXian lacks the Hangul.
#[test]
#[cfg(not(target_arch = "wasm32"))]
fn hangul_falls_back_to_batang_whatever_loaded_first() {
    let (ga, han) = ('\u{AC00}', '\u{6F22}');
    let fresh = || FontDb::with_font_dirs(system_font_dirs());
    let probe = fresh();
    let covers = |family: &str, chars: &[char]| {
        probe.has_family(family) && {
            let f = probe.face(family, "Regular");
            f.family.eq_ignore_ascii_case(family) && chars.iter().all(|c| f.covers(*c))
        }
    };
    if !covers("Batang", &[ga, han]) {
        eprintln!("skipped: Batang is not installed");
        return;
    }
    let firsts: Vec<&str> = [
        "Malgun Gothic",
        "Gulim",
        "Dotum",
        "Noto Sans KR",
        "Noto Sans CJK KR",
    ]
    .into_iter()
    .filter(|f| covers(f, &[ga]))
    .collect();
    if firsts.is_empty() {
        eprintln!("skipped: no other installed family has Hangul");
        return;
    }
    let family = |f: Option<Arc<FontFace>>| f.map(|f| f.family.clone());
    for first in firsts {
        let db = fresh();
        db.face(first, "Regular");
        assert_eq!(
            family(db.fallback_for(ga, u32::MAX)).as_deref(),
            Some("Batang"),
            "U+AC00, {first} loaded first"
        );
        assert_eq!(
            family(db.fallback_for_run(&[ga, han], u32::MAX, false, false)).as_deref(),
            Some("Batang"),
            "U+AC00 with U+6F22, {first} loaded first"
        );
    }
}

/// Emoji fall back to a colour emoji family, also those a built-in face maps (Source Sans 3 maps U+2615, U+1F4A9, U+1F512 and
/// U+1F916, JetBrains Mono U+26A1, Inter U+2B1C) and with Segoe UI Symbol, which has many of them in black and white, loaded
/// first: the first installed family of the colour emoji list that has the character (font-resolution.md, "Structure" 2).
#[test]
#[cfg(not(target_arch = "wasm32"))]
fn emoji_fall_back_to_a_colour_emoji_family() {
    let fresh = || FontDb::with_font_dirs(system_font_dirs());
    let probe = fresh();
    for c in [
        '\u{2615}',
        '\u{1F4A9}',
        '\u{1F512}',
        '\u{1F916}',
        '\u{26A1}',
        '\u{2B1C}',
        '\u{1F600}',
        '\u{2705}',
    ] {
        assert!(crate::is_emoji(c), "U+{:04X}", u32::from(c));
        let Some(want) = crate::script_fallbacks(c)
            .iter()
            .copied()
            .find(|f| probe.has_family(f) && probe.face(f, "Regular").covers(c))
        else {
            eprintln!(
                "skipped U+{:04X}: no colour emoji family has it",
                u32::from(c)
            );
            continue;
        };
        let db = fresh();
        db.face("Segoe UI Symbol", "Regular");
        assert_eq!(
            db.fallback_for(c, u32::MAX)
                .map(|f| f.family.clone())
                .as_deref(),
            Some(want),
            "U+{:04X}",
            u32::from(c)
        );
    }
}
