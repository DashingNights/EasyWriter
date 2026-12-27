//! EasyWriter engine-gaps-pictures: Compress Pictures (probe dialogs/compress-pictures.json): the selected picture, or every
//! picture in the body, resampled to a resolution of its drawn size and with its cropped areas deleted, in one undo step.
//! A photo goes back as a JPEG, a picture with clear pixels as a PNG, and a picture that would not get smaller keeps its
//! data unless its crop was deleted. Metafiles and other pictures the engine cannot decode are left alone, as Word compresses
//! no vector picture. EasyWriter engine-pictures-3: both work on the picture's source (the bitmap under Word 2010's
//! corrections), which are drawn on it again, so the next correction keeps them. The resampling is ew-geom's
//! `picture::compress`, which the deck's Compress Pictures also runs.

use super::picture::{Change, adjust, edit_pixels};
use super::select::{all_objects, selected};
use super::{CmdError, CmdResult, InlineObject, Session, Value, json, p};

/// Most pictures one compression rewrites.
const MAX_PICTURES: usize = 2000;

pub(super) fn compress(s: &mut Session, v: &Value) -> CmdResult {
    // The original form: the longest side capped at `maxPixels`.
    if let Some(max) = p::u64(v, "maxPixels") {
        let max = max.clamp(32, 20000) as u32;
        return adjust(s, Change::Resample, move |img| {
            Ok(if img.width().max(img.height()) > max {
                img.resize(max, max, image::imageops::FilterType::Lanczos3)
            } else {
                img
            })
        });
    }
    let ppi = p::f32(v, "ppi");
    let bake = p::bool(v, "deleteCropped").unwrap_or(false);
    let targets: Vec<_> = if p::bool(v, "all").unwrap_or(false) {
        all_objects(s)
            .into_iter()
            .filter(|(_, o)| matches!(o, InlineObject::Image { .. }))
            .take(MAX_PICTURES)
            .collect()
    } else {
        match selected(s) {
            Some(t @ (_, InlineObject::Image { .. })) => vec![t],
            _ => return Err(CmdError::Disabled("no picture".into())),
        }
    };
    let mut done = 0;
    for (pos, o) in targets {
        let InlineObject::Image { w, crop, .. } = &o else {
            continue;
        };
        let w = *w;
        let cut = ew_geom::picture::deletes_cropped(*crop, bake);
        // A picture that cannot be decoded is left alone.
        let change = if cut { Change::Cut } else { Change::Resample };
        if let Ok(Some(_)) = edit_pixels(&mut *s, &pos, None, change, |bytes, img, crop| {
            ew_geom::picture::compress(bytes, img, crop, w, ppi, cut)
                .map_err(|e| CmdError::Failed(e.to_string()))
        }) {
            done += 1;
        }
    }
    Ok(json!({"compressed": done}))
}
