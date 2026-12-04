//! A story: the engine's model of a text as JSON, `{blocks: [{kind, text, runs: [{len, props}], props}], parts, styles:
//! {styles: [...]}, numbering}`, as a board's text item and a plan ticket's description keep it. A picture it names is named by its
//! content key.

use serde_json::{Value, json};

use crate::BlobRef;
use crate::para::OBJ;

/// The longest extension a content key may end in.
const MAX_EXT: usize = 8;

fn blocks_of(holder: &Value) -> &[Value] {
    holder
        .get("blocks")
        .and_then(Value::as_array)
        .map_or(&[][..], Vec::as_slice)
}

/// The story's text, paragraphs joined with '\n' (look.mjs:100 to 102).
pub fn plain_of(story: &Value) -> String {
    blocks_of(story)
        .iter()
        .map(|b| b.get("text").and_then(Value::as_str).unwrap_or(""))
        .collect::<Vec<_>>()
        .join("\n")
}

/// Text as a story of one paragraph per line, each run's `len` counting UTF-8 bytes, the engine's offset unit (look.mjs:145 to
/// 152). The styles are an object, `{styles: []}`, as the stored form has them.
pub fn text_story(text: &str) -> Value {
    let blocks: Vec<Value> = text
        .split('\n')
        .map(|line| {
            let runs = if line.is_empty() {
                json!([])
            } else {
                json!([{ "len": line.len() }])
            };
            json!({ "kind": "para", "text": line, "runs": runs })
        })
        .collect();
    json!({ "blocks": blocks, "parts": {}, "styles": { "styles": [] }, "numbering": { "abstracts": [], "nums": [] } })
}

/// The text of every paragraph under `blocks`, at any depth (a table's cells, a container's title and blocks), one line each, in
/// document order, without U+FFFC.
pub fn text_of(story: &Value) -> String {
    let mut lines: Vec<String> = Vec::new();
    let mut todo: Vec<&Value> = blocks_of(story).iter().rev().collect();
    while let Some(block) = todo.pop() {
        let inner: Vec<&Value> = match block.get("kind").and_then(Value::as_str) {
            Some("para") => {
                let text: &str = block.get("text").and_then(Value::as_str).unwrap_or("");
                lines.push(text.replace(OBJ, ""));
                continue;
            }
            Some("table") => block
                .get("rows")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .filter_map(|row| row.get("cells").and_then(Value::as_array))
                .flatten()
                .flat_map(blocks_of)
                .collect(),
            Some("container") => block
                .get("title")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .chain(blocks_of(block))
                .collect(),
            _ => Vec::new(),
        };
        todo.extend(inner.into_iter().rev());
    }
    lines.join("\n")
}

/// `<sha256 as 64 lower case hex>.<ext>`.
pub fn content_key(bytes: &[u8], ext: &str) -> String {
    format!("{}.{ext}", BlobRef::of(bytes).0)
}

/// Whether `key` is a content key: 64 lower case hex digits, a dot, and 1 to 8 of `[a-z0-9]`.
pub fn is_content_key(key: &str) -> bool {
    let Some((hash, ext)) = key.split_once('.') else {
        return false;
    };
    BlobRef::is_hash(hash)
        && (1..=MAX_EXT).contains(&ext.len())
        && ext
            .bytes()
            .all(|b| b.is_ascii_digit() || b.is_ascii_lowercase())
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::*;
    use crate::adjust::PictureAdjust;
    use crate::para::{Picture, Run};
    use crate::{Block, Cell, CharProps, Document, Paragraph, Row, Table};

    /// The SHA-256 of `cut` as Python's hashlib writes it (blob.rs's test).
    const CUT: &str = "378bfce5cda2599a6cda399f1cacef861e4e575ec794744dcf0e55e9c4780633";

    #[test]
    fn a_content_key_is_the_sha256_of_the_bytes_and_the_extension() {
        assert_eq!(content_key(b"cut", "png"), format!("{CUT}.png"));
    }

    #[test]
    fn a_content_key_is_64_lower_case_hex_digits_a_dot_and_a_short_extension() {
        assert!(is_content_key(&format!("{CUT}.png")));
        assert!(is_content_key(&format!("{CUT}.jpeg2000")), "8 characters");
        for bad in [
            format!("{CUT}"),
            format!("{CUT}."),
            format!("{CUT}.PNG"),
            format!("{CUT}.png9xyz12"),
            format!("{CUT}.tar.gz"),
            format!("{}.png", &CUT[..63]),
            format!("{}.png", CUT.to_uppercase()),
            "image1.png".to_owned(),
        ] {
            assert!(!is_content_key(&bad), "{bad} is not a content key");
        }
    }

    #[test]
    fn the_text_of_a_story_is_every_paragraph_at_any_depth_without_object_characters() {
        let para = |text: &str| json!({ "kind": "para", "text": text, "runs": [] });
        let story = json!({
            "blocks": [
                para("Intro \u{FFFC}picture"),
                { "kind": "table", "rows": [
                    { "cells": [ { "blocks": [para("A1")] }, { "blocks": [
                        { "kind": "table", "rows": [ { "cells": [ { "blocks": [para("inner")] } ] } ] },
                    ] } ] },
                    { "cells": [ { "blocks": [para("A2"), para("A2 again")] } ] },
                ] },
                { "kind": "container", "title": [para("Note")], "blocks": [para("Body")] },
                para("End"),
            ],
            "parts": {}, "styles": { "styles": [] }, "numbering": {},
        });
        assert_eq!(
            text_of(&story),
            "Intro picture\nA1\ninner\nA2\nA2 again\nNote\nBody\nEnd"
        );
    }

    fn holding(p: Paragraph) -> Document {
        let mut doc = Document::new();
        doc.body = vec![Arc::new(Block::Para(p))];
        doc
    }

    fn text_para(text: &str) -> Paragraph {
        let mut p = Paragraph::new();
        p.text = text.to_owned();
        p.runs = vec![Run {
            len: text.len(),
            props: CharProps::default(),
        }];
        p
    }

    #[test]
    fn named_media_finds_every_key_a_picture_names_its_layer_and_fallback_too() {
        let mut p = text_para("\u{FFFC}");
        p.objects = vec![
            Picture {
                media: "a.png".into(),
                adjust: PictureAdjust {
                    brightness: 40.0,
                    ..Default::default()
                },
                layer: Some("b.png".into()),
                fallback: Some("c.png".into()),
                ..Default::default()
            }
            .build(),
        ];
        let doc = holding(p);
        let keys: Vec<String> = doc.named_media().into_iter().collect();
        assert_eq!(keys, ["a.png", "b.png", "c.png"]);
        assert!(
            Document::new().named_media().is_empty(),
            "no object, no key"
        );
    }

    #[test]
    fn plain_text_has_no_formatting_object_table_or_line_break() {
        let mut story = text_story("One\n\nTwo");
        let body = story["blocks"].take();
        let from_text: Document = serde_json::from_value(json!({ "body": body }))
            .expect("a story's blocks read as a body");
        assert_eq!(from_text.body.len(), 3, "a paragraph a line");
        assert!(from_text.is_plain_text(), "what text_story makes is plain");
        assert!(holding(text_para("a")).is_plain_text());

        let mut bold = text_para("bold");
        bold.runs[0].props.bold = Some(true);
        assert!(!holding(bold).is_plain_text(), "a bold run");

        let mut marked = text_para("");
        marked.mark.italic = Some(true);
        assert!(!holding(marked).is_plain_text(), "a mark");

        let mut table = Document::new();
        table.body = vec![Arc::new(Block::Table(Table {
            rows: vec![Row {
                cells: vec![Cell::empty()],
                ..Default::default()
            }],
            ..Default::default()
        }))];
        assert!(!table.is_plain_text(), "a table");

        assert!(
            !holding(text_para("a\nb")).is_plain_text(),
            "a manual line break"
        );
    }
}
