//! A changed smart canvas saves as Word keeps a replaced object, the old drawing inside
//! `w:del` and the new one inside `w:ins`, each with its own stash entry, and reads back as the same pair.

use std::io::Read;
use std::sync::Arc;

use ew_doc::para::{OBJ, ObjectBox};
use ew_doc::props::CharProps;
use ew_doc::{Document, InlineObject, Paragraph, Revision, RevisionKind, para_block};

const D1: &str = "{\"v\":1}";
const D2: &str = "{\"v\":2}";

/// A 1 by 1 PNG.
const PNG: &[u8] = &[
    137, 80, 78, 71, 13, 10, 26, 10, 0, 0, 0, 13, 73, 72, 68, 82, 0, 0, 0, 1, 0, 0, 0, 1, 8, 6, 0,
    0, 0, 31, 21, 196, 137, 0, 0, 0, 13, 73, 68, 65, 84, 120, 218, 99, 248, 255, 255, 63, 0, 5,
    254, 2, 254, 167, 53, 129, 132, 0, 0, 0, 0, 73, 69, 78, 68, 174, 66, 96, 130,
];

fn canvas(d: &mut Document, data: &str, id: u32) -> InlineObject {
    let media = d.add_media(PNG.to_vec(), "png");
    let mut float = ew_doc::para::Float::default();
    float.id = ew_doc::Id(id);
    float.r#box = Some(Arc::new(ObjectBox {
        kind: "canvas".into(),
        data: data.into(),
        ..Default::default()
    }));
    ew_doc::para::Picture {
        media,
        w: 200.0,
        h: 100.0,
        float,
        ..Default::default()
    }
    .build()
}

fn pair() -> Document {
    let mut d = Document::new();
    let del = d.add_revision(Revision::new(
        RevisionKind::Delete,
        "Kelvin",
        "2026-11-09T00:00:00Z",
    ));
    let ins = d.add_revision(Revision::new(
        RevisionKind::Insert,
        "Kelvin",
        "2026-11-09T00:00:00Z",
    ));
    let mut p = Paragraph::new();
    let old = canvas(&mut d, D1, 7);
    let new = canvas(&mut d, D2, 8);
    let marked = |ins, del| CharProps {
        ins,
        del,
        ..Default::default()
    };
    p.insert_object(0, old, &marked(None, Some(del))).unwrap();
    p.insert_object(OBJ.len_utf8(), new, &marked(Some(ins), None))
        .unwrap();
    d.body = vec![para_block(p)];
    d
}

fn document_xml(bytes: &[u8]) -> String {
    let mut z = zip::ZipArchive::new(std::io::Cursor::new(bytes)).unwrap();
    let mut s = String::new();
    z.by_name("word/document.xml")
        .unwrap()
        .read_to_string(&mut s)
        .unwrap();
    s
}

#[test]
fn a_canvas_pair_saves_as_the_old_drawing_deleted_and_the_new_inserted() {
    let bytes = ew_docx::write(&pair()).unwrap();
    let xml = document_xml(&bytes);
    let (del, ins) = (
        xml.find("<w:del ").expect("a w:del"),
        xml.find("<w:ins ").expect("a w:ins"),
    );
    let del_end = xml[del..].find("</w:del>").expect("its end") + del;
    let ins_end = xml[ins..].find("</w:ins>").expect("its end") + ins;
    assert!(del < ins, "the old drawing first");
    assert!(
        xml[del..del_end].contains("<w:drawing>"),
        "the old drawing inside w:del"
    );
    assert!(
        xml[ins..ins_end].contains("<w:drawing>"),
        "the new drawing inside w:ins"
    );
    assert_eq!(xml.matches("<w:drawing>").count(), 2);

    let back = ew_docx::read(&bytes).unwrap();
    let p = back.body[0].as_para().unwrap();
    let got: Vec<(String, String, bool, bool)> = p
        .objects_with_offsets()
        .map(|(off, o)| {
            let (_, _, f) = o.frame().unwrap();
            let b = f.r#box.as_ref().expect("a box from the stash");
            let c = p.props_of_char(off);
            (
                b.kind.clone(),
                b.data.clone(),
                c.ins.is_some(),
                c.del.is_some(),
            )
        })
        .collect();
    assert_eq!(
        got,
        [
            ("canvas".to_owned(), D1.to_owned(), false, true),
            ("canvas".to_owned(), D2.to_owned(), true, false)
        ]
    );
    assert_eq!(p.box_replacement(0), Some(OBJ.len_utf8()), "a pair again");
}
