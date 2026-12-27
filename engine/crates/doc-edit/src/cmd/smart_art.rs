//! Insert › SmartArt and the SmartArt Design tab: insert a SmartArt graphic, edit its items (the
//! Text Pane, Add Shape, Promote, Demote), change its layout and colours, reset it.
//!
//! A SmartArt graphic is an inline [`InlineObject::Graphic`] whose graphic keeps its model
//! ([`SmartArtSpec`]); EasyWriter lays it out and draws it (see `ew_docx::smart_art_items`)
//! and saves it as diagram parts. SmartArt made by other programs is shown as it is; these
//! commands only edit graphics with a model. Each command is one undo step.

use std::collections::BTreeMap;
use std::sync::Arc;

use ew_doc::graphic::{Graphic, GraphicKind};
use ew_doc::para::{Float, InlineObject};
use ew_doc::props::Rgb;
use ew_doc::shape::PresetName;
use ew_doc::smart_art::{
    ItemLook, MAX_ITEMS, MAX_LEVEL, MAX_LINE, MAX_SCALE, MIN_SCALE, SmartArtColors, SmartArtHang,
    SmartArtItem, SmartArtLayout, SmartArtSpec, SmartArtStyle, clean_text,
};
use serde_json::{Value, json};

use super::delete_selection;
use super::objects::selected;
use crate::{CmdError, CmdResult, CommandSpec, Selection, Session, p};

/// A new graphic's size: 6 × 3.5 inches, points (narrower when the text column is).
pub const DEFAULT_W: f32 = 432.0;
pub const DEFAULT_H: f32 = 252.0;

const LAYOUTS: &str = "basicList|process|cycle|orgChart|hierarchy|radial|venn|matrix|pyramid|pictureGrid|alternatingPictureBlocks|snapshotPictureList|captionedPictures|bendingPictureCaption";
const COLORS: &str = "accent1|accent2|accent3|accent4|accent5|accent6|colorful";
const STYLES: &str = "simpleFill|whiteOutline|subtleEffect|moderateEffect|intenseEffect";
const ITEMS: &str = r#"[string | {"text": string, "level"?: 0-7, "assistant"?: bool, "hang"?: "standard|both|left|right", "picture"?: media key}] (a string's leading tabs are its level)"#;

pub fn specs() -> Vec<CommandSpec> {
    vec![
        CommandSpec::new("insert.smartArt", "SmartArt", "Insert › Illustrations", insert).params(
            r#"{"layout"?: "basicList|process|cycle|orgChart|hierarchy|radial|venn|matrix|pyramid|pictureGrid|alternatingPictureBlocks|snapshotPictureList|captionedPictures|bendingPictureCaption", "items"?: [string | {"text": string, "level"?: 0-7}], "colors"?: "accent1…accent6|colorful", "width"?: pt, "height"?: pt} (no items: sample items for the layout)"#,
        ),
        CommandSpec::new("smartArt.items", "Edit Items", "SmartArt Design › Create Graphic", |s, v| {
            let items = items_of(v.get("items").ok_or_else(|| CmdError::Params(format!("`items` is required: {ITEMS}")))?, &s.doc.media)?;
            edit(s, move |g| {
                g.items = items.clone();
                Ok(())
            })
        })
        .params(r#"{"items": [string | {"text": string, "level"?: 0-7, "assistant"?: bool, "hang"?: "standard|both|left|right", "picture"?: media key}]} (replaces the outline)"#)
        .when(has_smart_art),
        CommandSpec::new("smartArt.textPane", "Text Pane", "SmartArt Design › Create Graphic", |s, v| {
            let on = p::bool(v, "value").unwrap_or(!s.view.smart_art_pane);
            s.view.smart_art_pane = on;
            Ok(json!({"value": on}))
        })
        .params(r#"{"value"?: bool} (no value: show or hide the Text Pane)"#)
        .pure(),
        CommandSpec::new("smartArt.addShape", "Add Shape", "SmartArt Design › Create Graphic", |s, v| {
            let after = index(v, "after")?;
            let text = p::str(v, "text").map(clean_text).unwrap_or_default();
            let below = p::bool(v, "below").unwrap_or(false);
            edit(s, move |g| {
                if g.items.len() >= MAX_ITEMS {
                    return Err(CmdError::Failed(format!("a SmartArt graphic holds at most {MAX_ITEMS} items")));
                }
                let Some(last) = g.items.len().checked_sub(1) else {
                    g.items.push(SmartArtItem::new(text.clone(), 0));
                    return Ok(());
                };
                let at = after.unwrap_or(last).min(last);
                let level = g.items.get(at).map_or(0, |it| it.level);
                if below {
                    // Under the item: its first sub-item.
                    g.items.insert(at + 1, SmartArtItem::new(text.clone(), level.saturating_add(1).min(MAX_LEVEL)));
                } else {
                    // After the item and everything under it, at its level.
                    let end = g.descendants(at).end;
                    g.items.insert(end, SmartArtItem::new(text.clone(), level));
                }
                Ok(())
            })
        })
        .params(r#"{"after"?: item index (default: the last), "text"?: string, "below"?: bool (a sub-item instead of the next item)}"#)
        .when(has_smart_art),
        CommandSpec::new("smartArt.promote", "Promote", "SmartArt Design › Create Graphic", |s, v| {
            let i = index(v, "index")?;
            edit(s, move |g| {
                let i = item_at(g, i)?;
                if g.items.get(i).is_none_or(|it| it.level == 0) {
                    return Err(CmdError::Failed("this item is already at the top level".into()));
                }
                for j in std::iter::once(i).chain(g.descendants(i)) {
                    if let Some(it) = g.items.get_mut(j) {
                        it.level = it.level.saturating_sub(1);
                    }
                }
                Ok(())
            })
        })
        .params(r#"{"index"?: item index (default: the last)} (the item and the items under it move up a level)"#)
        .when(has_smart_art),
        CommandSpec::new("smartArt.demote", "Demote", "SmartArt Design › Create Graphic", |s, v| {
            let i = index(v, "index")?;
            edit(s, move |g| {
                let i = item_at(g, i)?;
                let prev = i.checked_sub(1).and_then(|p| g.items.get(p)).map(|it| it.level);
                let level = g.items.get(i).map_or(0, |it| it.level);
                let deepest = std::iter::once(i).chain(g.descendants(i)).filter_map(|j| g.items.get(j)).map(|it| it.level).max().unwrap_or(0);
                if prev.is_none_or(|p| p < level) || deepest >= MAX_LEVEL {
                    return Err(CmdError::Failed("this item can't go down a level (it needs an item before it at its level)".into()));
                }
                for j in std::iter::once(i).chain(g.descendants(i)) {
                    if let Some(it) = g.items.get_mut(j) {
                        it.level = it.level.saturating_add(1);
                    }
                }
                Ok(())
            })
        })
        .params(r#"{"index"?: item index (default: the last)} (the item and the items under it move down a level)"#)
        .when(has_smart_art),
        CommandSpec::new("smartArt.layout", "Change Layout", "SmartArt Design › Layouts", |s, v| {
            let layout = layout_of(v)?;
            let rtl = p::bool(v, "rtl");
            if layout.is_none() && rtl.is_none() {
                return Err(CmdError::Params(format!("`layout` or `rtl` is required: {LAYOUTS}")));
            }
            edit(s, move |g| {
                if let Some(l) = layout {
                    g.layout = l;
                }
                if let Some(r) = rtl {
                    g.rtl = r;
                }
                Ok(())
            })
        })
        .params(r#"{"layout"?: "basicList|process|cycle|orgChart|hierarchy|radial|venn|matrix|pyramid|pictureGrid|alternatingPictureBlocks|snapshotPictureList|captionedPictures|bendingPictureCaption", "rtl"?: bool (mirror the layout)}"#)
        .when(has_smart_art),
        CommandSpec::new("smartArt.colors", "Change Colors", "SmartArt Design › SmartArt Styles", |s, v| {
            let colors = colors_of(v)?.ok_or_else(|| CmdError::Params(format!("`variant` is required: {COLORS}")))?;
            edit(s, move |g| {
                g.colors = colors;
                Ok(())
            })
        })
        .params(r#"{"variant": "accent1|accent2|accent3|accent4|accent5|accent6|colorful"}"#)
        .when(has_smart_art),
        CommandSpec::new("smartArt.style", "Change Style", "SmartArt Design › SmartArt Styles", |s, v| {
            let style = p::str(v, "style")
                .and_then(SmartArtStyle::from_id)
                .ok_or_else(|| CmdError::Params(format!("`style` is required: {STYLES}")))?;
            edit(s, move |g| {
                g.style = style;
                Ok(())
            })
        })
        .params(r#"{"style": "simpleFill|whiteOutline|subtleEffect|moderateEffect|intenseEffect"}"#)
        .when(has_smart_art),
        CommandSpec::new("smartArt.picture", "Insert Picture", "SmartArt Design › Create Graphic", picture)
            .params(r#"{"index": n, "data"?: base64, "path"?: string, "clear"?: bool} (a PNG, JPEG, GIF, BMP, WebP or TIFF in the item's placeholder)"#)
            .when(has_smart_art),
        CommandSpec::new(
            "smartArt.recolorPictures",
            "Recolor Pictures in SmartArt Graphic",
            "SmartArt Design › SmartArt Styles",
            |s, v| {
                let on = p::bool(v, "on").ok_or_else(|| CmdError::Params("`on` is required: true|false".into()))?;
                edit(s, move |g| {
                    g.recolor_pictures = on;
                    Ok(())
                })
            },
        )
        .params(r#"{"on": bool} (pictures in two tones of their item's colour)"#)
        .when(has_smart_art),
        CommandSpec::new("smartArt.reset", "Reset Graphic", "SmartArt Design › Reset", |s, _| {
            edit(s, |g| {
                g.colors = SmartArtColors::default();
                for it in &mut g.items {
                    it.look = None;
                }
                Ok(())
            })
        })
        .params("{} (back to the default colours and shapes; the items and layout stay)")
        .when(has_smart_art),
        CommandSpec::new("smartArt.look", "Format Shape", "SmartArt Format › Shape Styles", look)
            .params(r#"{"items"?: [item index] (default: every item), "fill"?: "RRGGBB"|"none"|null, "line"?: "RRGGBB"|"none"|null, "lineWidth"?: pt|null, "textColor"?: "RRGGBB"|null, "shape"?: preset|null, "scale"?: percent|null} (a key left out stays; null goes back to the layout's)"#)
            .when(has_smart_art),
    ]
}

/// A colour param: a hex colour, `"none"` (the none flag), or null (both cleared).
#[derive(Clone, Copy)]
enum PaintChange {
    Clear,
    None,
    Rgb(Rgb),
}

/// A colour change on a look: null clears the colour and the none flag, `none` sets the flag, a colour sets it.
fn apply(c: Option<PaintChange>, colour: &mut Option<Rgb>, none: &mut bool) {
    match c {
        None => {}
        Some(PaintChange::Clear) => (*colour, *none) = (None, false),
        Some(PaintChange::None) => (*colour, *none) = (None, true),
        Some(PaintChange::Rgb(c)) => (*colour, *none) = (Some(c), false),
    }
}

/// A numeric param `k`: null clears it; a number is `n * factor` rounded and clamped to `lo..=hi`. None when it is left out.
fn number_of(
    v: &Value,
    k: &str,
    factor: f64,
    lo: f64,
    hi: f64,
) -> Result<Option<Option<u16>>, CmdError> {
    match v.get(k) {
        None => Ok(None),
        Some(Value::Null) => Ok(Some(None)),
        Some(x) => {
            let n = x
                .as_f64()
                .ok_or_else(|| CmdError::Params(format!("`{k}` takes a number")))?
                * factor;
            let n = if n.is_finite() {
                n.round().clamp(lo, hi)
            } else {
                lo
            };
            Ok(Some(Some(n as u16)))
        }
    }
}

/// `fill`, `line` or `textColor` of the params as a change, if given.
fn paint_of(v: &Value, k: &str, allow_none: bool) -> Result<Option<PaintChange>, CmdError> {
    let bad: &str = if allow_none {
        "`fill` and `line` take `RRGGBB`, `none` or null"
    } else {
        "`textColor` takes `RRGGBB` or null"
    };
    match v.get(k) {
        None => Ok(None),
        Some(Value::Null) => Ok(Some(PaintChange::Clear)),
        Some(Value::String(s)) if allow_none && s.eq_ignore_ascii_case("none") => {
            Ok(Some(PaintChange::None))
        }
        Some(Value::String(s)) => Rgb::parse(s)
            .map(|c| Some(PaintChange::Rgb(c)))
            .ok_or_else(|| CmdError::Params(bad.into())),
        Some(_) => Err(CmdError::Params(bad.into())),
    }
}

/// The `smartArt.look` command: each named item's own fill, outline, text colour, shape and size.
fn look(s: &mut Session, v: &Value) -> CmdResult {
    let fill = paint_of(v, "fill", true)?;
    let line = paint_of(v, "line", true)?;
    let text = paint_of(v, "textColor", false)?;
    let line_width = number_of(v, "lineWidth", 100.0, 0.0, f64::from(MAX_LINE))?;
    let shape = match v.get("shape") {
        None => None,
        Some(Value::Null) => Some(None),
        Some(Value::String(p)) if PresetName::new(p).is_some() => Some(Some(p.clone())),
        Some(_) => {
            return Err(CmdError::Params(
                "`shape`: a preset shape name of 1 to 40 letters and digits, such as `roundRect` or `cloud`".into(),
            ));
        }
    };
    let scale = number_of(v, "scale", 1.0, f64::from(MIN_SCALE), f64::from(MAX_SCALE))?;
    let items = match v.get("items") {
        None | Some(Value::Null) => None,
        Some(Value::Array(a)) => {
            let mut out = Vec::with_capacity(a.len());
            for x in a {
                let Some(n) = x.as_u64().and_then(|n| usize::try_from(n).ok()) else {
                    return Err(CmdError::Params(
                        "`items`: item indexes (0 is the first)".into(),
                    ));
                };
                out.push(n);
            }
            Some(out)
        }
        Some(_) => {
            return Err(CmdError::Params(
                "`items`: item indexes (0 is the first)".into(),
            ));
        }
    };
    edit(s, move |g| {
        let n = g.items.len();
        let mut targets: Vec<usize> = Vec::with_capacity(n);
        match &items {
            Some(a) => {
                for &i in a {
                    if i >= n {
                        return Err(CmdError::Params(
                            "`items`: an index past the graphic's last item".into(),
                        ));
                    }
                    targets.push(i);
                }
            }
            None => {
                for i in 0..n {
                    targets.push(i);
                }
            }
        }
        for &i in &targets {
            let Some(it) = g.items.get_mut(i) else {
                continue;
            };
            let mut l = ItemLook::parse(it.look.as_deref().unwrap_or(""));
            apply(fill, &mut l.fill, &mut l.no_fill);
            apply(line, &mut l.line, &mut l.no_line);
            match text {
                None => {}
                Some(PaintChange::Clear) | Some(PaintChange::None) => l.text_color = None,
                Some(PaintChange::Rgb(c)) => l.text_color = Some(c),
            }
            if let Some(w) = line_width {
                l.line_width = w;
            }
            if let Some(p) = &shape {
                l.shape = p.clone();
            }
            if let Some(k) = scale {
                l.scale = k;
            }
            it.look = if l.is_empty() { None } else { Some(l.text()) };
        }
        Ok(())
    })
}

/// The `smartArt.picture` command: a picture in a top-level item's placeholder, or with `clear` none. Every check runs before
/// the picture's bytes are stored, so a refused call changes nothing in the document or its media.
fn picture(s: &mut Session, v: &Value) -> CmdResult {
    let spec = selected_smart_art(s)
        .ok_or_else(|| CmdError::Disabled("select a SmartArt graphic first".into()))?;
    if !spec.layout.holds_pictures() {
        return Err(CmdError::Disabled(
            "Insert Picture works on picture layouts".into(),
        ));
    }
    let i = index(v, "index")
        .ok()
        .flatten()
        .filter(|i| *i < spec.items.len())
        .ok_or_else(|| CmdError::Params("`index`: an item of the diagram".into()))?;
    if spec.items.get(i).is_some_and(|it| it.level != 0) {
        return Err(CmdError::Params("`index`: a top-level item".into()));
    }
    let key = if p::bool(v, "clear").unwrap_or(false) {
        None
    } else {
        let bytes = super::objects::picture::picture_bytes(v)?;
        if ew_scene::is_svg(&bytes) {
            return Err(CmdError::Failed(
                "an SVG picture cannot go in a diagram yet".into(),
            ));
        }
        let bytes = ew_geom::picture::upright(&bytes).unwrap_or(bytes);
        ew_geom::picture::probe(&bytes).map_err(|e| match e {
            ew_geom::picture::Refusal::Unsupported(why) => CmdError::Failed(why.into()),
            _ => CmdError::Failed("not a supported image".into()),
        })?;
        let ext = crate::cmd::insert::image_ext(&bytes);
        Some(s.doc.add_media(bytes, ext))
    };
    edit(s, move |g| {
        if let Some(it) = g.items.get_mut(i) {
            it.picture = key.clone();
        }
        Ok(())
    })
}

/// The selected SmartArt graphic's model, when it has one.
pub fn selected_smart_art(s: &Session) -> Option<Arc<SmartArtSpec>> {
    match selected(s) {
        Some((_, InlineObject::Graphic { graphic, .. })) => graphic.smart_art.clone(),
        _ => None,
    }
}

fn has_smart_art(s: &Session) -> Option<&'static str> {
    match selected(s) {
        Some((_, InlineObject::Graphic { graphic, .. })) if graphic.smart_art.is_some() => None,
        Some((_, InlineObject::Graphic { graphic, .. }))
            if graphic.kind == GraphicKind::Diagram =>
        {
            Some("this SmartArt was made in another program: EasyWriter shows it but can't edit it")
        }
        _ => Some("select a SmartArt graphic first"),
    }
}

/// The graphic for `spec` laid out `w` × `h` points in the theme's colours, its item pictures from `media`.
pub fn smart_art_graphic(
    spec: SmartArtSpec,
    theme: &[Rgb],
    media: &BTreeMap<String, Arc<Vec<u8>>>,
    w: f32,
    h: f32,
) -> Graphic {
    let spec = spec.sanitized();
    let items = ew_docx::smart_art_items(&spec, theme, media, w, h);
    Graphic {
        kind: GraphicKind::Diagram,
        items,
        w,
        h,
        source: None,
        chart: None,
        smart_art: Some(Arc::new(spec)),
    }
}

/// Lay the SmartArt graphic of `o` out again at its current size (after a resize), if it has a model.
pub fn redraw(o: &mut InlineObject, theme: &[Rgb], media: &BTreeMap<String, Arc<Vec<u8>>>) {
    if let InlineObject::Graphic { w, h, graphic, .. } = o
        && let Some(spec) = graphic.smart_art.as_deref()
    {
        *graphic = Arc::new(smart_art_graphic(spec.clone(), theme, media, *w, *h));
    }
}

/// `layout` of the params, if given.
fn layout_of(v: &Value) -> Result<Option<SmartArtLayout>, CmdError> {
    match v.get("layout") {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(id)) => SmartArtLayout::from_id(id).map(Some).ok_or_else(|| {
            CmdError::Params(format!("unknown layout `{}`: {LAYOUTS}", clean_text(id)))
        }),
        Some(_) => Err(CmdError::Params(format!("`layout`: {LAYOUTS}"))),
    }
}

/// `variant` (or `colors`) of the params, if given.
fn colors_of(v: &Value) -> Result<Option<SmartArtColors>, CmdError> {
    match v.get("variant").or_else(|| v.get("colors")) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(id)) => SmartArtColors::from_id(id).map(Some).ok_or_else(|| {
            CmdError::Params(format!("unknown colours `{}`: {COLORS}", clean_text(id)))
        }),
        Some(_) => Err(CmdError::Params(format!("`variant`: {COLORS}"))),
    }
}

/// An item index param, if given.
fn index(v: &Value, k: &str) -> Result<Option<usize>, CmdError> {
    match v.get(k) {
        None | Some(Value::Null) => Ok(None),
        Some(_) => p::u64(v, k)
            .map(|i| Some(usize::try_from(i).unwrap_or(usize::MAX)))
            .ok_or_else(|| CmdError::Params(format!("`{k}`: an item index (0 is the first)"))),
    }
}

/// Item `i` of `g` (default: the last).
fn item_at(g: &SmartArtSpec, i: Option<usize>) -> Result<usize, CmdError> {
    let last = g
        .items
        .len()
        .checked_sub(1)
        .ok_or_else(|| CmdError::Failed("the graphic has no items".into()))?;
    match i {
        None => Ok(last),
        Some(i) if i <= last => Ok(i),
        Some(i) => Err(CmdError::Params(format!(
            "no item {i}: the graphic has {} items",
            last + 1
        ))),
    }
}

/// Items from JSON (at most [`MAX_ITEMS`]): strings (leading tabs give the level) or
/// `{"text", "level", "assistant", "hang", "picture"}` objects. A picture is kept only when it names a picture of `media`, so
/// an outline edit never adds one.
fn items_of(
    v: &Value,
    media: &BTreeMap<String, Arc<Vec<u8>>>,
) -> Result<Vec<SmartArtItem>, CmdError> {
    let a = v
        .as_array()
        .ok_or_else(|| CmdError::Params(format!("`items`: {ITEMS}")))?;
    let items = a
        .iter()
        .take(MAX_ITEMS)
        .map(|it| match it {
            Value::String(t) => {
                let tabs = t.chars().take_while(|c| *c == '\t').count();
                Ok(SmartArtItem::new(
                    clean_text(t),
                    u8::try_from(tabs).unwrap_or(MAX_LEVEL).min(MAX_LEVEL),
                ))
            }
            Value::Object(_) => {
                let text = match it.get("text") {
                    Some(Value::String(t)) => clean_text(t),
                    None | Some(Value::Null) => String::new(),
                    Some(other) => clean_text(&other.to_string()),
                };
                let level = p::u64(it, "level").unwrap_or(0).min(u64::from(MAX_LEVEL));
                let mut item = SmartArtItem::new(text, u8::try_from(level).unwrap_or(MAX_LEVEL));
                match it.get("look").filter(|l| !l.is_null()) {
                    // The stored form is the look's text; object.get hands it back as the object the pane draws.
                    Some(Value::String(t)) => item.look = Some(t.clone()),
                    Some(v) if v.is_object() => item.look = Some(v.to_string()),
                    _ => {}
                }
                item.assistant = p::bool(it, "assistant").unwrap_or(false);
                item.hang = match it.get("hang") {
                    None | Some(Value::Null) => None,
                    Some(h) => {
                        Some(h.as_str().and_then(SmartArtHang::from_id).ok_or_else(|| {
                            CmdError::Params("`hang`: standard|both|left|right".into())
                        })?)
                    }
                };
                item.picture = it
                    .get("picture")
                    .and_then(Value::as_str)
                    .filter(|key| media.contains_key(*key))
                    .map(str::to_owned);
                Ok(item)
            }
            _ => Err(CmdError::Params(format!("`items`: {ITEMS}"))),
        })
        .collect::<Result<Vec<_>, _>>()?;
    if items.is_empty() {
        return Err(CmdError::Params("`items` needs at least one item".into()));
    }
    Ok(items)
}

fn insert(s: &mut Session, v: &Value) -> CmdResult {
    let layout = layout_of(v)?.unwrap_or_default();
    let mut spec = SmartArtSpec::sample(layout);
    if let Some(items) = v.get("items").filter(|i| !i.is_null()) {
        spec.items = items_of(items, &s.doc.media)?;
    }
    if let Some(c) = colors_of(v)? {
        spec.colors = c;
    }
    let (w, h) = fitted(
        s,
        p::f32(v, "width").unwrap_or(DEFAULT_W),
        p::f32(v, "height").unwrap_or(DEFAULT_H),
    );
    let graphic = smart_art_graphic(spec, &s.doc.settings.theme_colors, &s.doc.media, w, h);
    let out = json!({"smartArt": graphic.smart_art.as_deref(), "width": w, "height": h});
    let props = s.typing_props();
    let at = delete_selection(s)?;
    let obj = InlineObject::Graphic {
        w,
        h,
        alt: String::new(),
        float: Float::default(),
        graphic: Arc::new(graphic),
    };
    let end = s.doc.insert_object(&at, obj, &props)?;
    s.sel = Selection {
        anchor: at,
        focus: end,
    };
    Ok(out)
}

/// A new graphic's size for `w` by `h` points: each side 36 to 2000 pt, and no wider than the first section's text.
pub(crate) fn fitted(s: &Session, w: f32, h: f32) -> (f32, f32) {
    let max_w = s
        .doc
        .sections()
        .first()
        .map(|(_, sp)| sp.text_width())
        .unwrap_or(468.0)
        .max(36.0);
    (w.clamp(36.0, 2000.0).min(max_w), h.clamp(36.0, 2000.0))
}

/// Change the selected graphic's model with `f`, then lay it out again at its size.
fn edit(s: &mut Session, f: impl Fn(&mut SmartArtSpec) -> Result<(), CmdError>) -> CmdResult {
    let (pos, obj) =
        selected(s).ok_or_else(|| CmdError::Disabled("select a SmartArt graphic first".into()))?;
    let InlineObject::Graphic { w, h, graphic, .. } = obj else {
        return Err(CmdError::Disabled("select a SmartArt graphic first".into()));
    };
    let mut spec = graphic
        .smart_art
        .as_deref()
        .cloned()
        .ok_or_else(|| CmdError::Disabled("this SmartArt graphic can't be edited".into()))?;
    f(&mut spec)?;
    let next = Arc::new(smart_art_graphic(
        spec,
        &s.doc.settings.theme_colors,
        &s.doc.media,
        w,
        h,
    ));
    let out = json!({"smartArt": next.smart_art.as_deref()});
    let para = s.doc.para_mut(pos.story, &pos.path)?;
    if let Some(InlineObject::Graphic { graphic, .. }) = para.object_at_mut(pos.off) {
        *graphic = next;
    }
    para.touch();
    Ok(out)
}
