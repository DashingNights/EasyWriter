//! The stash part's name: a .docx Super writes carries its canvases in docProps/super.json, and one written before that name
//! carries them in docProps/easywriter.json, which still reads, and is written again under the new name alone.

use std::io::Cursor;
use std::sync::Arc;

use ew_doc::para::ObjectBox;
use ew_doc::props::CharProps;
use ew_doc::{Document, Paragraph, para_block};

// EasyWriter has the two the other way round (stash.rs).
const NEW: &str = "docProps/easywriter.json";
const OLD: &str = "docProps/super.json";
const DATA: &str = "{\"v\":1}";

/// A 1 by 1 PNG.
const PNG: &[u8] = &[
    137, 80, 78, 71, 13, 10, 26, 10, 0, 0, 0, 13, 73, 72, 68, 82, 0, 0, 0, 1, 0, 0, 0, 1, 8, 6, 0,
    0, 0, 31, 21, 196, 137, 0, 0, 0, 13, 73, 68, 65, 84, 120, 218, 99, 248, 255, 255, 63, 0, 5,
    254, 2, 254, 167, 53, 129, 132, 0, 0, 0, 0, 73, 69, 78, 68, 174, 66, 96, 130,
];

fn with_canvas() -> Document {
    let mut d = Document::new();
    let media = d.add_media(PNG.to_vec(), "png");
    let mut float = ew_doc::para::Float::default();
    float.id = ew_doc::Id(7);
    float.r#box = Some(Arc::new(ObjectBox {
        kind: "canvas".into(),
        data: DATA.into(),
        ..Default::default()
    }));
    let canvas = ew_doc::para::Picture {
        media,
        w: 200.0,
        h: 100.0,
        float,
        ..Default::default()
    }
    .build();
    let mut p = Paragraph::new();
    p.insert_object(0, canvas, &CharProps::default()).unwrap();
    d.body = vec![para_block(p)];
    d
}

fn names(bytes: &[u8]) -> Vec<String> {
    let z = zip::ZipArchive::new(Cursor::new(bytes)).unwrap();
    z.file_names().map(str::to_owned).collect()
}

/// The package with the part `from` named `to`, every byte else as it was.
fn renamed(bytes: &[u8], from: &str, to: &str) -> Vec<u8> {
    let mut z = zip::ZipArchive::new(Cursor::new(bytes)).unwrap();
    let mut out = zip::ZipWriter::new(Cursor::new(Vec::new()));
    for i in 0..z.len() {
        let file = z.by_index_raw(i).unwrap();
        let name = if file.name() == from {
            to.to_owned()
        } else {
            file.name().to_owned()
        };
        out.raw_copy_file_rename(file, name).unwrap();
    }
    out.finish().unwrap().into_inner()
}

/// The canvases of a package, as (kind, data).
fn canvases(bytes: &[u8]) -> Vec<(String, String)> {
    let back = ew_docx::read(bytes).unwrap();
    let p = back.body[0].as_para().unwrap();
    p.objects_with_offsets()
        .filter_map(|(_, o)| o.frame()?.2.r#box.clone())
        .map(|b| (b.kind.clone(), b.data.clone()))
        .collect()
}

#[test]
fn a_canvas_is_stashed_under_the_new_name_and_one_under_the_old_name_still_reads() {
    let canvas = [("canvas".to_owned(), DATA.to_owned())];
    let ours = ew_docx::write(&with_canvas()).unwrap();
    let parts = names(&ours);
    assert!(parts.iter().any(|n| n == NEW), "{parts:?}");
    assert!(!parts.iter().any(|n| n == OLD), "{parts:?}");
    assert_eq!(canvases(&ours), canvas);

    // The writer's hash is over every part but the stash, which is the old rule's too: the same bytes under the old name are a file
    // written before the rename.
    let before = renamed(&ours, NEW, OLD);
    assert!(names(&before).iter().any(|n| n == OLD));
    assert_eq!(canvases(&before), canvas, "the old name reads back");

    let again = ew_docx::write(&ew_docx::read(&before).unwrap()).unwrap();
    let stashes: Vec<String> = names(&again)
        .into_iter()
        .filter(|n| n == NEW || n == OLD)
        .collect();
    assert_eq!(stashes, [NEW], "one stash part, under the new name");
    assert_eq!(canvases(&again), canvas);
}
