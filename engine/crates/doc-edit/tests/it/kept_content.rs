//! What a document keeps through every save and Super cannot edit (`file.kept`), and Clear of one kind (`file.clearKept`): every
//! item of the kind goes from every story in one undo step, Undo puts them back, and the next .docx save writes neither the items
//! nor the parts only they named. Expected values come from what each test puts in: an OLE object is ECMA-376 Part 1 17.3.3.19's
//! `w:object`, an ActiveX control the same element holding 17.3.3.6's `w:control`.
//!   cargo test -p ew-doc-edit --test it kept_content::

use std::collections::BTreeMap;
use std::io::{Cursor, Read, Write};
use std::sync::Arc;

use ew_doc::graphic::{Graphic, GraphicKind};
use ew_doc::para::Float;
use ew_doc::{Block, CharProps, Document, InlineObject, Paragraph, PartKind, Path, Pos, StoryRef};
use ew_doc_edit::Session;
use ew_doc_edit::io::{open_bytes, save_bytes};
use serde_json::{Value, json};

const W_NS: &str = r#"xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships" xmlns:v="urn:schemas-microsoft-com:vml" xmlns:o="urn:schemas-microsoft-com:office:office""#;
const REL: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
const OLE_PART: &str = "word/embeddings/oleObject1.bin";
const CONTROL_PART: &str = "word/activeX/activeX1.xml";

/// An OLE object as Word writes one (Insert > Object), shown as its VML picture.
const OLE: &str = r##"<w:object w:dxaOrig="1440" w:dyaOrig="720"><v:shape id="_x0000_i1025" type="#_x0000_t75" style="width:72pt;height:36pt" o:ole=""><v:imagedata r:id="rId8" o:title=""/></v:shape><o:OLEObject Type="Embed" ProgID="Package" ShapeID="_x0000_i1025" DrawAspect="Content" ObjectID="_1000000001" r:id="rId9"/></w:object>"##;
/// An ActiveX check box as Word writes one (Developer > Legacy Tools).
const CONTROL: &str = r##"<w:object w:dxaOrig="1440" w:dyaOrig="360"><v:shape id="_x0000_i1026" type="#_x0000_t75" style="width:72pt;height:18pt" o:ole=""><v:imagedata r:id="rId10" o:title=""/></v:shape><w:control r:id="rId11" w:name="CheckBox1" w:shapeid="_x0000_i1026"/></w:object>"##;

fn zip(entries: &[(&str, &[u8])]) -> Vec<u8> {
    let mut zw = zip::ZipWriter::new(Cursor::new(Vec::new()));
    for (name, bytes) in entries {
        zw.start_file(*name, zip::write::SimpleFileOptions::default())
            .expect("start");
        zw.write_all(bytes).expect("write");
    }
    zw.finish().expect("finish").into_inner()
}

fn unzip(bytes: &[u8]) -> BTreeMap<String, Vec<u8>> {
    let mut z = zip::ZipArchive::new(Cursor::new(bytes)).expect("zip");
    let mut out = BTreeMap::new();
    for i in 0..z.len() {
        let mut f = z.by_index(i).expect("entry");
        let mut b = Vec::new();
        f.read_to_end(&mut b).expect("read entry");
        out.insert(f.name().to_string(), b);
    }
    out
}

/// A package whose body is `body`, with the OLE object's and the control's parts.
fn package(body: &str) -> Vec<u8> {
    let types = r#"<?xml version="1.0" encoding="UTF-8"?><Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/><Default Extension="png" ContentType="image/png"/><Default Extension="bin" ContentType="application/vnd.openxmlformats-officedocument.oleObject"/><Override PartName="/word/document.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml"/><Override PartName="/word/activeX/activeX1.xml" ContentType="application/vnd.ms-office.activeX+xml"/></Types>"#;
    let root = format!(
        r#"<?xml version="1.0" encoding="UTF-8"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="{REL}/officeDocument" Target="word/document.xml"/></Relationships>"#
    );
    let rels = format!(
        r#"<?xml version="1.0" encoding="UTF-8"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId8" Type="{REL}/image" Target="media/image1.png"/><Relationship Id="rId9" Type="{REL}/oleObject" Target="embeddings/oleObject1.bin"/><Relationship Id="rId10" Type="{REL}/image" Target="media/image2.png"/><Relationship Id="rId11" Type="{REL}/control" Target="activeX/activeX1.xml"/></Relationships>"#
    );
    let document = format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><w:document {W_NS}><w:body>{body}</w:body></w:document>"#
    );
    let control = r#"<?xml version="1.0" encoding="UTF-8" standalone="no"?><ax:ocx xmlns:ax="http://schemas.microsoft.com/office/2006/activeX" ax:classid="{8BD21D40-EC42-11CE-9E0D-00AA006002F3}" ax:persistence="persistPropertyBag"/>"#;
    zip(&[
        ("[Content_Types].xml", types.as_bytes()),
        ("_rels/.rels", root.as_bytes()),
        ("word/document.xml", document.as_bytes()),
        ("word/_rels/document.xml.rels", rels.as_bytes()),
        ("word/media/image1.png", b"\x89PNG stand-in one"),
        ("word/media/image2.png", b"\x89PNG stand-in two"),
        (OLE_PART, b"\xd0\xcf opaque OLE storage"),
        (CONTROL_PART, control.as_bytes()),
    ])
}

/// A SmartArt graphic Super cannot edit: a diagram with no model of its own.
fn smart_art() -> InlineObject {
    InlineObject::Graphic {
        w: 144.0,
        h: 72.0,
        alt: String::new(),
        float: Float::default(),
        graphic: Arc::new(Graphic {
            kind: GraphicKind::Diagram,
            ..Graphic::default()
        }),
    }
}

/// The objects of the body's paragraph `i`.
fn objects(doc: &Document, i: usize) -> Vec<InlineObject> {
    doc.para(StoryRef::Body, &Path::top(i))
        .expect("the paragraph")
        .objects
        .clone()
}

/// A paragraph of `text` with `objects` after it.
fn para_with(text: &str, objects: &[InlineObject]) -> Arc<Block> {
    let mut p = Paragraph::with_text(text, CharProps::default());
    for o in objects {
        let end = p.text.len();
        p.insert_object(end, o.clone(), &CharProps::default())
            .expect("the object goes in");
    }
    Arc::new(Block::Para(p))
}

/// A session of a document holding one OLE object, one ActiveX control and one SmartArt graphic Super cannot edit in each of its
/// body, a header and a text box, among text.
fn session() -> Session {
    let body = format!(
        r#"<w:p><w:r><w:t xml:space="preserve">Before </w:t></w:r><w:r>{OLE}</w:r><w:r><w:t xml:space="preserve"> after</w:t></w:r></w:p><w:p><w:r>{CONTROL}</w:r></w:p><w:p><w:r><w:t>Last</w:t></w:r></w:p>"#
    );
    let mut doc = open_bytes("kept.docx", &package(&body)).expect("the package opens");
    let ole = objects(&doc, 0).remove(0);
    let control = objects(&doc, 1).remove(0);
    assert!(
        matches!(&ole, InlineObject::Image { ole: Some(_), .. }),
        "the OLE object is kept whole: {ole:?}"
    );
    assert!(
        matches!(&control, InlineObject::Image { ole: Some(_), .. }),
        "the control is kept whole: {control:?}"
    );
    let at = Pos {
        story: StoryRef::Body,
        path: Path::top(2),
        off: 0,
    };
    doc.insert_object(&at, smart_art(), &CharProps::default())
        .expect("the graphic goes in");
    let all = [ole, control, smart_art()];
    doc.add_part(PartKind::Header, vec![para_with("Header ", &all)]);
    let mut s = Session::new(doc);
    run(&mut s, "insert.textBox", json!({"text": "Box"}));
    let text_box = s
        .doc
        .parts
        .iter()
        .find(|(_, p)| p.kind == PartKind::TextBox)
        .map(|(id, _)| *id)
        .expect("a text box story");
    for o in all {
        let at = Pos {
            story: StoryRef::Part(text_box),
            path: Path::top(0),
            off: 0,
        };
        s.doc
            .insert_object(&at, o, &CharProps::default())
            .expect("the object goes in the text box");
    }
    s
}

fn run(s: &mut Session, id: &str, args: Value) -> Value {
    s.run(id, &args)
        .unwrap_or_else(|e| panic!("{id} {args}: {e:?}"))
}

/// `file.kept`'s kinds, each with its count.
fn kinds(s: &mut Session) -> Vec<(String, u64)> {
    run(s, "file.kept", json!({}))["kinds"]
        .as_array()
        .expect("a list of kinds")
        .iter()
        .map(|k| {
            (
                k["kind"].as_str().expect("a kind").to_owned(),
                k["count"].as_u64().expect("a count"),
            )
        })
        .collect()
}

/// Every story's text, objects left out.
fn texts(doc: &Document) -> Vec<String> {
    std::iter::once(StoryRef::Body)
        .chain(doc.parts.keys().map(|k| StoryRef::Part(*k)))
        .map(|story| doc.plain_text(story).replace('\u{FFFC}', ""))
        .collect()
}

fn all_three() -> Vec<(String, u64)> {
    ["embedded", "controls", "smartArt"]
        .into_iter()
        .map(|k| (k.to_owned(), 3))
        .collect()
}

#[test]
fn the_kept_list_names_each_kind_with_its_count_in_every_story() {
    let mut s = session();
    assert_eq!(kinds(&mut s), all_three());
}

#[test]
fn a_document_made_in_super_keeps_nothing() {
    let mut s = Session::new(Document::from_text("Plain text."));
    assert_eq!(kinds(&mut s), Vec::new());
}

#[test]
fn the_kept_list_names_the_pages_its_items_are_on() {
    let body = format!(
        r#"<w:p><w:r>{OLE}</w:r></w:p><w:p><w:pPr><w:pageBreakBefore/></w:pPr><w:r>{OLE}</w:r></w:p>"#
    );
    let doc = open_bytes("pages.docx", &package(&body)).expect("the package opens");
    let mut s = Session::new(doc);
    let kept = run(&mut s, "file.kept", json!({}));
    assert_eq!(
        kept["kinds"],
        json!([{"kind": "embedded", "count": 2, "pages": [1, 2]}])
    );
}

#[test]
fn clear_takes_every_item_of_its_kind_from_every_story_in_one_undo_step_and_undo_puts_them_back() {
    for (kind, left) in [
        ("embedded", ["controls", "smartArt"]),
        ("controls", ["embedded", "smartArt"]),
        ("smartArt", ["embedded", "controls"]),
    ] {
        let mut s = session();
        let text = texts(&s.doc);
        let depth = s.undo_depth();
        run(&mut s, "file.clearKept", json!({"kind": kind}));
        let want: Vec<(String, u64)> = left.iter().map(|k| ((*k).to_owned(), 3)).collect();
        assert_eq!(kinds(&mut s), want, "{kind}: the other kinds stay");
        assert_eq!(texts(&s.doc), text, "{kind}: the text stays");
        assert_eq!(s.undo_depth(), depth + 1, "{kind}: one undo step");
        run(&mut s, "edit.undo", json!({}));
        assert_eq!(kinds(&mut s), all_three(), "{kind}: Undo puts them back");
        assert_eq!(texts(&s.doc), text, "{kind}: and the text is as it was");
    }
}

#[test]
fn a_save_after_clear_holds_neither_the_items_nor_the_parts_only_they_named() {
    let mut s = session();
    let saved = |s: &Session| unzip(&save_bytes("kept.docx", &s.doc).expect("it saves"));
    let before = saved(&s);
    assert!(
        before.contains_key(OLE_PART),
        "the object's part is written while it is there"
    );
    assert!(before.contains_key(CONTROL_PART), "so is the control's");

    run(&mut s, "file.clearKept", json!({"kind": "embedded"}));
    let cleared = saved(&s);
    let body = String::from_utf8_lossy(&cleared["word/document.xml"]).into_owned();
    assert!(!body.contains("o:OLEObject"), "the object is not written");
    assert!(
        !cleared.contains_key(OLE_PART),
        "nor the part only it named"
    );
    assert!(
        cleared.contains_key(CONTROL_PART),
        "the control and its part stay"
    );

    run(&mut s, "file.clearKept", json!({"kind": "controls"}));
    assert!(
        !saved(&s).contains_key(CONTROL_PART),
        "the control's part goes with it"
    );

    run(&mut s, "edit.undo", json!({}));
    run(&mut s, "edit.undo", json!({}));
    let back = saved(&s);
    assert_eq!(
        back.get(OLE_PART),
        before.get(OLE_PART),
        "a save after Undo writes the object's part again"
    );
    assert_eq!(
        back.get(CONTROL_PART),
        before.get(CONTROL_PART),
        "and the control's"
    );
}

#[test]
fn clear_is_refused_while_the_document_tracks_changes_and_changes_nothing() {
    let mut s = session();
    s.doc.settings.track_changes = true;
    assert!(
        s.run("file.clearKept", &json!({"kind": "embedded"}))
            .is_err(),
        "a removal with no revision to show for it is refused"
    );
    assert_eq!(kinds(&mut s), all_three());
}

#[test]
fn clear_is_refused_in_a_protected_document_in_every_mode() {
    for mode in ["readOnly", "forms", "comments", "trackedChanges"] {
        let mut s = session();
        run(&mut s, "review.restrict", json!({"mode": mode}));
        assert!(
            s.run("file.clearKept", &json!({"kind": "embedded"}))
                .is_err(),
            "{mode}: a protected document took the removal"
        );
        assert_eq!(kinds(&mut s), all_three(), "{mode}");
    }
}

#[test]
fn clear_refuses_a_kind_it_does_not_know() {
    let mut s = session();
    assert!(s.run("file.clearKept", &json!({"kind": "macros"})).is_err());
    assert_eq!(kinds(&mut s), all_three());
}
