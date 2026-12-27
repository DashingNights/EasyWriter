//! Format crates registered with the I/O dispatcher.

use ew_doc::Document;

/// Open a format other than plain text / JSON; files that give no page size (Markdown, HTML)
/// start on `page`.
pub fn open(
    ext: &str,
    bytes: &[u8],
    page: &ew_doc::SectionProps,
) -> Option<Result<Document, String>> {
    match ext {
        "docx" | "docm" | "dotx" | "dotm" => Some(ew_docx::read(bytes).map_err(|e| e.to_string())),
        "doc" | "dot" => Some(ew_docbin::read(bytes).map_err(|e| e.to_string())),
        // Word XML Document (Flat OPC) or Word 2003 XML, told apart by the root element.
        "xml" => Some(ew_docx::read_xml(bytes).map_err(|e| e.to_string())),
        // HTML, Markdown, ODT, RTF…: pictures fit the text width (see `io::fit_pictures`).
        other => ew_formats::import_on(other, bytes, page).map(|r| {
            r.map(|mut doc| {
                crate::io::fit_pictures(&mut doc);
                doc
            })
        }),
    }
}

/// Save to a format other than plain text / JSON.
pub fn save(
    ext: &str,
    doc: &Document,
    opts: &crate::io::ExportOptions,
) -> Option<Result<Vec<u8>, String>> {
    // .docx/.docm/.dotx/.dotm: the extension picks the package flavour Word expects; .xml is Word 2003 XML or flat XML. A Word
    // file holds no Super chart, so each goes out as a picture of itself.
    let flavor = ew_docx::Flavor::from_ext(ext);
    if flavor.is_some() || ext == "xml" {
        let pictured = crate::cmd::objects::charts_as_pictures(doc);
        let doc = pictured.as_ref().unwrap_or(doc);
        let written = match flavor {
            Some(flavor) => ew_docx::write_as(doc, flavor),
            None if opts.word2003 => ew_docx::write_wordml2003(doc),
            None => ew_docx::write_flat(doc),
        };
        return Some(written.map_err(|e| e.to_string()));
    }
    match ext {
        "png" => Some(render_png(doc, 0, 2.0, opts)),
        "pdf" => {
            let pdf = ew_pdf::PdfOptions {
                include_markup: opts.markup,
                comments: opts.markup && opts.comments,
                numeral: opts.numeral,
                // Word's PDF export paints the page colour with "Print background colors and images" off
                // (a probe found it), so an export always paints them; only a print job follows the setting.
                backgrounds: true,
                ..Default::default()
            };
            Some(ew_pdf::export(doc, &pdf).map_err(|e| e.to_string()))
        }
        // EasyWriter engine-pictures-2: HTML has pictures but no drawings, so shapes, groups and boxes go out as pictures of
        // themselves; HTML, ODT and RTF have no picture colour settings, so a picture goes out as it is shown.
        "html" | "htm" | "xhtml" | "odt" | "rtf" => {
            let pictured = matches!(ext, "html" | "htm" | "xhtml")
                .then(|| crate::cmd::objects::drawings_as_pictures(doc))
                .flatten();
            let base = pictured.as_ref().unwrap_or(doc);
            let shown = crate::cmd::objects::shown_pictures(base);
            ew_formats::export_with(
                ext,
                shown.as_ref().unwrap_or(base),
                &ew_formats::ExportOptions {
                    comments: opts.markup && opts.comments,
                },
            )
        }
        other => ew_formats::export_with(
            other,
            doc,
            &ew_formats::ExportOptions {
                comments: opts.markup && opts.comments,
            },
        ),
    }
}

/// Render page `page` as PNG at `scale` px/pt. With Print Markup's comments the page has its
/// markup area with the comments in balloons (page images always show tracked changes).
pub fn render_png(
    doc: &Document,
    page: usize,
    scale: f32,
    opts: &crate::io::ExportOptions,
) -> Result<Vec<u8>, String> {
    let lo = ew_doc_layout::LayoutOptions {
        comment_balloons: opts.markup && opts.comments,
        numeral: opts.numeral,
        ..Default::default()
    };
    let l = ew_doc_layout::layout(doc, &mut ew_doc_layout::LayoutCache::new(), &lo);
    let p = l
        .pages
        .get(page)
        .ok_or_else(|| format!("no page {}", page + 1))?;
    let img = ew_doc_layout::display::render_page(doc, p, scale, &Default::default());
    Ok(img.to_png())
}

/// Longest side of a preview, pixels.
const PREVIEW_SIDE: u32 = 512;
/// Most bytes a preview's PNG takes.
const PREVIEW_BYTES: usize = 256 * 1024;

/// Page one as a PNG whose long side is [`PREVIEW_SIDE`] pixels, drawn smaller when that would
/// take more than [`PREVIEW_BYTES`]: a template's preview.
// ponytail: lays the whole document out for its first page; lay out one page if long templates make previews slow.
pub fn preview_png(doc: &Document) -> Result<Vec<u8>, String> {
    let l = ew_doc_layout::layout(
        doc,
        &mut ew_doc_layout::LayoutCache::new(),
        &ew_doc_layout::LayoutOptions::default(),
    );
    let page = l.pages.first().ok_or("no page 1")?;
    // One step under the exact scale, so the rounded-up pixel size cannot pass the limit.
    let mut scale = (PREVIEW_SIDE as f32 / page.w.max(page.h)).next_down();
    let draw = |scale: f32| {
        ew_doc_layout::display::render_page(doc, page, scale, &Default::default()).to_png()
    };
    let mut png = draw(scale);
    while png.len() > PREVIEW_BYTES {
        // A PNG's size follows the pixel count, so the side follows its square root.
        scale *= 0.9 * (PREVIEW_BYTES as f32 / png.len() as f32).sqrt();
        png = draw(scale);
    }
    Ok(png)
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use crate::Session;

    /// A page filled with a picture of noise, which PNG cannot compress, is drawn smaller until its
    /// preview fits the byte limit.
    #[test]
    fn a_preview_too_large_to_keep_is_drawn_smaller() {
        let (w, h) = (400u32, 500u32);
        let mut seed = 0x9e37_79b9_u32;
        let mut pixels = Vec::with_capacity((w * h * 4) as usize);
        for _ in 0..w * h {
            seed ^= seed << 13;
            seed ^= seed >> 17;
            seed ^= seed << 5;
            let [r, g, b, _] = seed.to_le_bytes();
            pixels.extend([r, g, b, 255]);
        }
        let noise = ew_scene::Rendered {
            width: w,
            height: h,
            pixels,
        }
        .to_png();
        let mut doc = ew_doc::Document::new();
        let page = &mut doc.last_section;
        page.margin_top = 0.0;
        page.margin_bottom = 0.0;
        page.margin_left = 0.0;
        page.margin_right = 0.0;
        let mut s = Session::new(doc);
        s.run(
            "insert.picture",
            &json!({"data": crate::cmd::insert::base64_encode(&noise), "width": 1000}),
        )
        .expect("a picture");
        let preview = super::preview_png(&s.doc).expect("a preview");
        assert!(
            preview.len() <= super::PREVIEW_BYTES,
            "{} bytes",
            preview.len()
        );
        let shown = image::load_from_memory(&preview).expect("a PNG");
        assert!(
            shown.width().max(shown.height()) < super::PREVIEW_SIDE,
            "drawn smaller than {} px: {}×{}",
            super::PREVIEW_SIDE,
            shown.width(),
            shown.height()
        );
    }
}
