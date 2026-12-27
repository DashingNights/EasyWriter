//! A picture's colour and corrections as the document's Picture Format commands change them, for any editor that
//! holds a [`PictureAdjust`]: the change each gallery makes, the copy of a picture drawn with its in-pixel settings, and
//! the settings in the Format Picture pane's terms.

use ew_doc::adjust::{PictureAdjust, WASHOUT};
use serde::Deserialize;
use serde_json::Value;

use crate::cmd::objects::picture::{adjust_json, artistic_of, color_change, in_pixels};
use crate::p;

/// Which of Picture Format's Adjust galleries a change comes from.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum AdjustKind {
    Corrections,
    Color,
    Effects,
    Transparency,
}

/// Applies the change gallery `kind` makes with `params` (the parameters of the document's `picture.corrections`,
/// `picture.color`, `picture.effects` or `picture.transparency`); a parameter left out takes that command's default.
pub fn change(a: &mut PictureAdjust, kind: AdjustKind, params: &Value) {
    match kind {
        AdjustKind::Corrections => {
            // Each one given replaces its own; one left out stays (a Sharpen item keeps the brightness), as in Word's gallery.
            a.brightness = p::f32(params, "brightness").unwrap_or(a.brightness);
            a.contrast = p::f32(params, "contrast").unwrap_or(a.contrast);
            a.sharpen = p::f32(params, "sharpen").unwrap_or(a.sharpen);
            // Word's corrections take the place of a file's own brightness and contrast (a:lum), not of Washout.
            a.lum = a.lum.filter(|l| *l == WASHOUT);
        }
        AdjustKind::Color => {
            let mode = p::str(params, "mode").unwrap_or("grayscale");
            color_change(a, mode, params);
        }
        AdjustKind::Effects => {
            // One effect at a time, as in Word: a second one replaces the first (#2052).
            let e = p::str(params, "effect").unwrap_or("blur");
            a.artistic = artistic_of(e);
        }
        AdjustKind::Transparency => a.transparency = p::f32(params, "percent").unwrap_or(50.0),
    }
}

/// `bytes`, a picture, drawn with the settings of `a` that are in its pixels, as a PNG.
pub fn bake(bytes: &[u8], a: &PictureAdjust) -> Result<Vec<u8>, String> {
    let img =
        ew_geom::picture::decode(bytes, ew_geom::MAX_DECODED_BYTES).map_err(|e| e.to_string())?;
    ew_geom::picture::png(&in_pixels(img, a)).map_err(|e| e.to_string())
}

/// Whether `bytes` are a picture the engine can decode (Office's HD Photo originals are not).
pub fn decodes(bytes: &[u8]) -> bool {
    ew_geom::picture::probe(bytes).is_ok()
}

/// `a` in the Format Picture pane's terms (percent, kelvin, the Recolor gallery's name), as `object.get` reports a
/// document picture's.
pub fn pane_json(a: &PictureAdjust) -> Value {
    adjust_json(a)
}

#[cfg(test)]
mod tests {
    use ew_doc::adjust::PictureAdjust;
    use serde_json::json;

    use super::{AdjustKind, bake, change};

    #[test]
    fn a_brightness_correction_is_set_in_the_pictures_pixels() {
        let mut a = PictureAdjust::default();
        change(
            &mut a,
            AdjustKind::Corrections,
            &json!({"brightness": 20, "contrast": 0}),
        );
        assert_eq!(a.brightness, 20.0, "the correction's brightness");
        assert!(a.in_pixels(), "brightness is drawn into the pixels");
    }

    /// Word's probed `lum` (ew_doc::adjust::lum): with contrast 0, brightness 20 adds 51 to a channel.
    #[test]
    fn bake_draws_brightness_twenty_as_fifty_one_more_on_each_channel() {
        let img = image::RgbaImage::from_fn(2, 1, |x, _| {
            if x == 0 {
                image::Rgba([255, 0, 0, 255])
            } else {
                image::Rgba([255, 255, 0, 255])
            }
        });
        let png = ew_geom::picture::png(&image::DynamicImage::ImageRgba8(img)).expect("png");
        let a = PictureAdjust {
            brightness: 20.0,
            ..PictureAdjust::default()
        };
        let out = bake(&png, &a).expect("bakes");
        let drawn = ew_geom::picture::decode(&out, ew_geom::MAX_DECODED_BYTES)
            .expect("decodes")
            .to_rgba8();
        assert_eq!(drawn.get_pixel(0, 0).0, [255, 51, 51, 255], "red");
        assert_eq!(drawn.get_pixel(1, 0).0, [255, 255, 51, 255], "yellow");
    }
}
