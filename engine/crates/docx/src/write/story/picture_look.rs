//! EasyWriter engine-gaps-pictures: a picture's outline and effects into its `pic:spPr`, after its geometry and in the
//! schema's order (`a:ln`, `a:effectLst`, `a:scene3d`, `a:sp3d`), as Word writes Picture Border and Picture Effects.

use ew_doc::adjust::{PictureAdjust, Recolor};
use ew_doc::effects::{Bevel, Rotation3d, ShapeEffects};
use ew_doc::line_dash::Outline;
use ew_doc::para::KeptLook;
use ew_doc::props::{Rgb, ThemeScope};

use crate::read::{
    EW_DRAWING_NS, IMG_PROPS_URI, LOCAL_DPI_URI, SVG_URI, WORD_COPY_URI, shown_digest,
};
use crate::xml::El;

use super::{W, emu, n};

/// The outline, effects, 3-D format and properties' extensions of a picture.
pub(super) fn picture_look(
    w: &mut W,
    outline: Option<&Outline>,
    fx: &ShapeEffects,
    kept: Option<&KeptLook>,
    scope: ThemeScope,
) {
    if let Some(o) = outline {
        line(w, o);
    }
    super::drawing::effect_list(w, fx, super::drawing::SchemeWrite::Value(scope));
    solid(w, fx, kept);
}

/// `a:ln`: a solid colour, its dashes and, when sketched, Word 365's sketched-line extension (which Word versions before it
/// leave out, drawing the line plainly).
fn line(w: &mut W, o: &Outline) {
    w.open("a:ln", &[("w", &emu(o.width()))]);
    w.open("a:solidFill", &[]);
    w.empty("a:srgbClr", &[("val", &o.color.hex())]);
    w.close("a:solidFill");
    super::drawing::line_dash(w, &o.dash);
    if let Some(kind) = o.sketch.ooxml() {
        w.open("a:extLst", &[]);
        w.open("a:ext", &[("uri", crate::SKETCH_URI)]);
        // `sd` seeds Word's hand-drawn wobble; any number draws.
        w.open(
            "ask:lineSketchStyleProps",
            &[
                (
                    "xmlns:ask",
                    "http://schemas.microsoft.com/office/drawing/2018/sketchyshapes",
                ),
                ("sd", "1219033472"),
            ],
        );
        w.open("a:prstGeom", &[("prst", "rect")]);
        w.empty("a:avLst", &[]);
        w.close("a:prstGeom");
        w.open("ask:type", &[]);
        w.empty(&format!("ask:{kind}"), &[]);
        w.close("ask:type");
        w.close("ask:lineSketchStyleProps");
        w.close("a:ext");
        w.close("a:extLst");
    }
    w.close("a:ln");
}

/// `a:scene3d` (the camera, Word's three-point light from the top) and `a:sp3d` (the top bevel), when there is a rotation or a
/// bevel.
pub fn three_d(w: &mut W, fx: &ShapeEffects) {
    let fx = fx.sanitized();
    if fx.rotation.is_none() && fx.bevel.is_none() {
        return;
    }
    scene3d(w, fx.rotation.unwrap_or_default());
    if let Some(b) = fx.bevel {
        w.open("a:sp3d", &[]);
        bevel_t(w, b);
        w.close("a:sp3d");
    }
}

/// `a:scene3d`: the camera for `rot` and Word's three-point light from the top.
fn scene3d(w: &mut W, rot: Rotation3d) {
    w.open("a:scene3d", &[]);
    camera(w, rot);
    w.empty("a:lightRig", &[("rig", "threePt"), ("dir", "t")]);
    w.close("a:scene3d");
}

/// `a:camera` for `rot`: Word's preset with its angles, or a perspective or parallel camera with them in `a:rot`.
fn camera(w: &mut W, rot: Rotation3d) {
    let deg = |v: f32| n((v * 60_000.0).round() as i64 % 21_600_000);
    let (prst, angles) = rot.camera();
    let mut attrs = vec![("prst", prst.to_string())];
    if rot.fov > 0.0 && (rot.fov - ew_doc::effects::DEFAULT_FOV).abs() > 0.05 {
        attrs.push(("fov", deg(rot.fov)));
    }
    let attrs: Vec<(&str, &str)> = attrs.iter().map(|(k, v)| (*k, v.as_str())).collect();
    match angles {
        Some([lat, lon, rev]) => {
            w.open("a:camera", &attrs);
            w.empty(
                "a:rot",
                &[("lat", &deg(lat)), ("lon", &deg(lon)), ("rev", &deg(rev))],
            );
            w.close("a:camera");
        }
        None => w.empty("a:camera", &attrs),
    }
}

/// A drawing's 3-D format and properties' extensions after its effects: with nothing `kept`, [`three_d`]'s; else each kept
/// element as the file wrote it, `a:scene3d`, `a:sp3d`, then `a:extLst`. A typed camera or top bevel in `now` that differs
/// from the one read from the file is the person's change and is written in place of the file's, and the rest of the file's
/// element stays.
pub(super) fn solid(w: &mut W, now: &ShapeEffects, kept: Option<&KeptLook>) {
    let Some(kept) = kept else {
        three_d(w, now);
        return;
    };
    let now = now.sanitized();
    let els: Vec<El> = kept
        .xml
        .iter()
        .map(String::as_str)
        .filter_map(kept_el)
        .collect();
    let kept_named = |name: &str| els.iter().find(|e| e.name == name);
    let typed_camera = |w: &mut W| camera(w, now.rotation.unwrap_or_default());
    match kept_named("a:scene3d") {
        Some(el) if now.rotation != kept.rotation => rewrite(w, el, "a:camera", &typed_camera),
        Some(el) => w.raw(&el.to_xml()),
        None if now.rotation.is_some() || now.bevel.is_some() => {
            scene3d(w, now.rotation.unwrap_or_default())
        }
        None => {}
    }
    let typed_bevel = |w: &mut W| {
        if let Some(b) = now.bevel {
            bevel_t(w, b);
        }
    };
    match kept_named("a:sp3d") {
        Some(el) if now.bevel != kept.bevel => rewrite(w, el, "a:bevelT", &typed_bevel),
        Some(el) => w.raw(&el.to_xml()),
        None if now.bevel.is_some() => {
            w.open("a:sp3d", &[]);
            typed_bevel(w);
            w.close("a:sp3d");
        }
        None => {}
    }
    if let Some(el) = kept_named("a:extLst") {
        w.raw(&crate::read::story::picture_look::kept_xml(el));
    }
}

fn bevel_t(w: &mut W, b: Bevel) {
    w.empty(
        "a:bevelT",
        &[
            ("w", &emu(b.width)),
            ("h", &emu(b.height)),
            ("prst", b.kind.ooxml()),
        ],
    );
}

/// `el` as kept, with what `typed` writes in place of its child `name`, or as its first child when it has none.
fn rewrite(w: &mut W, el: &El, name: &str, typed: &dyn Fn(&mut W)) {
    let attrs: Vec<(&str, &str)> = el
        .attrs
        .iter()
        .filter(|(k, _)| !k.starts_with("?:"))
        .map(|(k, v)| (k.as_str(), v.as_str()))
        .collect();
    w.open(&el.name, &attrs);
    if el.child(name).is_none() {
        typed(w);
    }
    for child in el.els() {
        if child.name == name {
            typed(w);
        } else {
            w.raw(&child.to_xml());
        }
    }
    w.close(&el.name);
}

/// A kept element's text parsed again: `text` must be one whole element named `a:scene3d`, `a:sp3d` or `a:extLst`, a
/// picture's blip extension `a:ext`, or a shape's `wps:style`. It is parsed inside a root that declares every namespace the
/// crate knows, as the kept text holds prefixes and no declarations.
fn kept_el(text: &str) -> Option<El> {
    let decls: Vec<String> = crate::xml::NAMESPACES
        .iter()
        .map(|(p, uri)| format!("xmlns:{p}=\"{uri}\""))
        .collect();
    let root =
        crate::xml::parse_strict(format!("<k {}>{text}</k>", decls.join(" ")).as_bytes()).ok()?;
    let mut els = root.els();
    let el = els.next()?;
    (els.next().is_none()
        && matches!(
            el.name.as_str(),
            "a:scene3d" | "a:sp3d" | "a:extLst" | "a:ext" | "wps:style"
        ))
    .then(|| el.clone())
}

/// The style references (`wps:style`) a shape's file gave it, from its kept look.
pub(super) fn kept_style(kept: &KeptLook) -> Option<El> {
    kept.xml
        .iter()
        .map(String::as_str)
        .filter_map(kept_el)
        .find(|e| e.name == "wps:style")
}

/// The local DPI mark (`a:ext` with [`LOCAL_DPI_URI`]) a drawing's file gave its blip, from its kept look.
pub(super) fn kept_local_dpi(kept: Option<&KeptLook>) -> Option<El> {
    kept.into_iter()
        .flat_map(|k| k.xml.iter())
        .map(String::as_str)
        .filter_map(kept_el)
        .find(|e| e.name == "a:ext" && e.attr("uri") == Some(LOCAL_DPI_URI))
}

/// The relationship type of the picture Word 2010's corrections were drawn from (`a14:imgLayer`).
pub const HDPHOTO: &str = "http://schemas.microsoft.com/office/2007/relationships/hdphoto";

/// EasyWriter engine-pictures-2: a picture's `a:blip` (`attrs`: its `r:embed` and `r:link`) with its colour settings as
/// Word writes them: Word 2007's blip effects, which Word draws live, then Word 2010's corrections over the picture `layer`
/// (the relationship of the picture they were drawn from; the shown one when the file gave none), and the SVG picture
/// `svg` the blip is the PNG copy of; EasyWriter's `copy` (the relationship of the picture Word showed over an HD Photo
/// original, the settings Word drew into it and the byte length of the blip's own picture) after them, and, last, the local
/// DPI mark the file gave it (`kept`).
pub(super) fn blip(
    w: &mut W,
    attrs: &[(&str, &str)],
    a: &PictureAdjust,
    layer: Option<&str>,
    svg: Option<&str>,
    copy: Option<(&str, &PictureAdjust, &[u8])>,
    kept: Option<&KeptLook>,
) {
    let main = attrs.iter().find(|(k, _)| *k == "r:embed").map(|(_, v)| *v);
    let layer = layer.or(main).filter(|_| a.in_pixels());
    let live = a.lum.is_some() || a.recolor.is_some() || a.transparency > 0.0 || a.clear.is_some();
    let dpi = kept_local_dpi(kept);
    if !live && layer.is_none() && svg.is_none() && dpi.is_none() {
        w.empty("a:blip", attrs);
        return;
    }
    w.open("a:blip", attrs);
    blip_effects(w, a);
    if layer.is_some() || svg.is_some() || dpi.is_some() {
        w.open("a:extLst", &[]);
        if let Some(l) = layer {
            img_props_ext(w, a, l);
        }
        if let Some(s) = svg {
            w.open("a:ext", &[("uri", SVG_URI)]);
            w.empty(
                "asvg:svgBlip",
                &[
                    (
                        "xmlns:asvg",
                        "http://schemas.microsoft.com/office/drawing/2016/SVG/main",
                    ),
                    ("r:embed", s),
                ],
            );
            w.close("a:ext");
        }
        if let (Some((rid, word, shown)), Some(_)) = (copy, layer) {
            w.open("a:ext", &[("uri", WORD_COPY_URI)]);
            let shown = shown_digest(shown);
            w.open(
                "ew:wordCopy",
                &[
                    ("xmlns:ew", EW_DRAWING_NS),
                    (
                        "xmlns:a14",
                        "http://schemas.microsoft.com/office/drawing/2010/main",
                    ),
                    ("r:embed", rid),
                    ("sha256", &shown),
                ],
            );
            img_effects(w, word);
            w.close("ew:wordCopy");
            w.close("a:ext");
        }
        if let Some(el) = &dpi {
            w.raw(&el.to_xml());
        }
        w.close("a:extLst");
    }
    w.close("a:blip");
}

/// Word 2007's blip effects of `a`, which Word draws live: `a:clrChange`, `a:grayscl`, `a:biLevel` or `a:duotone`, `a:lum`
/// and `a:alphaModFix`, in that order.
pub fn blip_effects(w: &mut W, a: &PictureAdjust) {
    if let Some(c) = a.clear {
        w.open("a:clrChange", &[]);
        w.open("a:clrFrom", &[]);
        w.empty("a:srgbClr", &[("val", &c.hex())]);
        w.close("a:clrFrom");
        w.open("a:clrTo", &[]);
        w.open("a:srgbClr", &[("val", &c.hex())]);
        w.empty("a:alpha", &[("val", "0")]);
        w.close("a:srgbClr");
        w.close("a:clrTo");
        w.close("a:clrChange");
    }
    match a.recolor {
        Some(Recolor::Grayscale) => w.empty("a:grayscl", &[]),
        Some(Recolor::BlackWhite(t)) => w.empty("a:biLevel", &[("thresh", &pct(t))]),
        Some(Recolor::Duotone(from, to)) => {
            w.open("a:duotone", &[]);
            for c in [from, to] {
                // Word's own black and white ends are preset colours.
                match c {
                    Rgb::BLACK => w.empty("a:prstClr", &[("val", "black")]),
                    Rgb::WHITE => w.empty("a:prstClr", &[("val", "white")]),
                    c => w.empty("a:srgbClr", &[("val", &c.hex())]),
                }
            }
            w.close("a:duotone");
        }
        None => {}
    }
    if let Some([b, c]) = a.lum {
        empty_with(w, "a:lum", &[("bright", b), ("contrast", c)]);
    }
    if a.transparency > 0.0 {
        w.empty("a:alphaModFix", &[("amt", &pct(100.0 - a.transparency))]);
    }
}

/// The `a:ext` holding `a14:imgProps`: Word 2010's corrections of `a`, drawn over the picture whose relationship is `layer`.
pub fn img_props_ext(w: &mut W, a: &PictureAdjust, layer: &str) {
    w.open("a:ext", &[("uri", IMG_PROPS_URI)]);
    w.open(
        "a14:imgProps",
        &[(
            "xmlns:a14",
            "http://schemas.microsoft.com/office/drawing/2010/main",
        )],
    );
    w.open("a14:imgLayer", &[("r:embed", layer)]);
    img_effects(w, a);
    w.close("a14:imgLayer");
    w.close("a14:imgProps");
    w.close("a:ext");
}

/// A percentage in Word's thousandths of a percent.
fn pct(v: f32) -> String {
    n((v * 1000.0).round() as i64)
}

/// Empty element `name` with the shares in `vals` that are not zero, in thousandths of a percent.
fn empty_with(w: &mut W, name: &str, vals: &[(&str, f32)]) {
    let vals: Vec<(&str, String)> = vals
        .iter()
        .filter(|(_, v)| *v != 0.0)
        .map(|(k, v)| (*k, pct(*v)))
        .collect();
    let attrs: Vec<(&str, &str)> = vals.iter().map(|(k, v)| (*k, v.as_str())).collect();
    w.empty(name, &attrs);
}

/// Word 2010's corrections, each in its own `a14:imgEffect`, in Word's order.
fn img_effects(w: &mut W, a: &PictureAdjust) {
    let open = |w: &mut W| w.open("a14:imgEffect", &[]);
    if let Some(e) = &a.artistic {
        let vals: Vec<(String, String)> = e.attrs.iter().map(|(k, v)| (k.clone(), n(*v))).collect();
        let attrs: Vec<(&str, &str)> = vals.iter().map(|(k, v)| (k.as_str(), v.as_str())).collect();
        open(w);
        w.empty(&format!("a14:artistic{}", e.effect), &attrs);
        w.close("a14:imgEffect");
    }
    if a.sharpen != 0.0 {
        open(w);
        empty_with(w, "a14:sharpenSoften", &[("amount", a.sharpen)]);
        w.close("a14:imgEffect");
    }
    if let Some(t) = a.temperature {
        open(w);
        w.empty(
            "a14:colorTemperature",
            &[("colorTemp", &n(t.round() as i64))],
        );
        w.close("a14:imgEffect");
    }
    if let Some(s) = a.saturation {
        open(w);
        w.empty("a14:saturation", &[("sat", &pct(s))]);
        w.close("a14:imgEffect");
    }
    if a.brightness != 0.0 || a.contrast != 0.0 {
        open(w);
        empty_with(
            w,
            "a14:brightnessContrast",
            &[("bright", a.brightness), ("contrast", a.contrast)],
        );
        w.close("a14:imgEffect");
    }
}
