//! View tab and status bar: views, zoom, show/hide, panes.

use ew_doc::{Zoom, ZoomFit};
use ew_doc_layout::{NumeralMode, ViewMode};
use serde_json::{Value, json};

use super::sel_result;
use crate::{CmdError, CmdResult, CommandSpec, Session, p};

fn toggle(s: &mut Session, v: &Value, f: fn(&mut crate::ViewState) -> &mut bool) -> CmdResult {
    let cur = *f(&mut s.view);
    *f(&mut s.view) = p::bool(v, "value").unwrap_or(!cur);
    Ok(json!({"value": *f(&mut s.view)}))
}

pub fn specs() -> Vec<CommandSpec> {
    vec![
        CommandSpec::new("view.marks", "Show/Hide ¶", "Home › Paragraph", |s, v| {
            let r = toggle(s, v, |x| &mut x.marks);
            s.relayout();
            r
        })
        .key("Mod+Shift+8 / Mod+8")
        .state(|s| (json!(s.view.marks), Value::Null))
        .pure(),
        CommandSpec::new("view.printLayout", "Print Layout", "View › Views", |s, _| mode(s, ViewMode::Print, false))
            .key("Mod+Alt+P")
            .state(|s| (json!(s.view.mode == ViewMode::Print), Value::Null))
            .pure(),
        CommandSpec::new("view.webLayout", "Web Layout", "View › Views", |s, _| mode(s, ViewMode::Web, false))
            .state(|s| (json!(s.view.mode == ViewMode::Web && !s.view.immersive && !s.view.read_mode), Value::Null))
            .pure(),
        CommandSpec::new("view.draft", "Draft", "View › Views", |s, _| mode(s, ViewMode::Draft, false))
            .key("Mod+Alt+N")
            .state(|s| (json!(s.view.mode == ViewMode::Draft && !s.view.read_mode), Value::Null))
            .pure(),
        // The body as an outline of its headings, with the Outlining tab (`outline.*`).
        CommandSpec::new("view.outline", "Outline", "View › Views", |s, _| mode(s, ViewMode::Outline, false))
            .key("Mod+Alt+O")
            .state(|s| (json!(s.view.mode == ViewMode::Outline), Value::Null))
            .pure(),
        CommandSpec::new("view.readMode", "Read Mode", "View › Views", |s, _| mode(s, ViewMode::Print, true))
            .state(|s| (json!(s.view.read_mode), Value::Null))
            .pure(),
        // EasyWriter engine-gaps-views: Immersive Reader, the text alone in a column (Web Layout's flow at `reader_width`).
        CommandSpec::new("view.immersiveReader", "Immersive Reader", "View › Immersive", |s, v| {
            let on = p::bool(v, "value").unwrap_or(!s.view.immersive);
            let r = mode(s, if on { ViewMode::Web } else { ViewMode::Print }, false)?;
            s.view.immersive = on;
            Ok(json!({"value": on, "mode": r["mode"]}))
        })
        .params(r#"{"value"?: bool}"#)
        .state(|s| {
            let v = &s.view;
            let options = json!({"spacing": v.reader_spacing, "syllables": v.reader_syllables, "reader": v.reader_width, "pageColor": v.read_page_color, "lineFocus": v.line_focus});
            (json!(v.immersive), options)
        })
        .pure(),
        CommandSpec::new("view.readerSpacing", "Text Spacing", "Immersive Reader", |s, v| reader_toggle(s, v, |x| &mut x.reader_spacing))
            .params(r#"{"value"?: bool}"#)
            .state(|s| (json!(s.view.reader_spacing), Value::Null))
            .pure(),
        CommandSpec::new("view.readerSyllables", "Syllables", "Immersive Reader", |s, v| reader_toggle(s, v, |x| &mut x.reader_syllables))
            .params(r#"{"value"?: bool}"#)
            .state(|s| (json!(s.view.reader_syllables), Value::Null))
            .pure(),
        CommandSpec::new("view.lineFocus", "Line Focus", "Immersive Reader", line_focus)
            .params(r#"{"value"?: 0|1|3|5} → {"lines": n}"#)
            .pure(),
        // The view's room, which the continuous views flow to: Web Layout (and Draft with wrap to window) at `web`, Read Mode's
        // screen pages at `read` [w, h], the Reader's column at `reader` (null: the page's text width), and the room round the
        // text at `margin`. Points. A width that changes the current view's layout lays it out again when it is next asked for.
        CommandSpec::new("view.window", "View Size", "View", window)
            .params(r#"{"web"?: pt, "read"?: [w, h], "reader"?: pt | null, "margin"?: pt (0-144), "wrap"?: bool}"#)
            .pure(),
        CommandSpec::new("view.readColumnWidth", "Reading Column Width", "Reading › Layout", read_column_width)
            .params(r#"{"value": "auto" | "narrow" | "medium" | "wide" | "page"}"#)
            .pure(),
        CommandSpec::new("view.readTextSize", "Reading Text Size", "Reading › Layout", read_text_size)
            .params(r#"{"value": percent (75–150)}"#)
            .pure(),
        CommandSpec::new("view.readLineSpacing", "Reading Line Spacing", "Reading › Layout", read_line_spacing)
            .params(r#"{"value": "document" | 1.0 | 1.25 | 1.5 | 2.0}"#)
            .pure(),
        CommandSpec::new("view.readPageColor", "Reading Page Color", "Reading › Layout", read_page_color)
            .params(r#"{"value": "none" | "sepia" | "inverse"}"#)
            .state(|s| (Value::Null, json!(s.view.read_page_color)))
            .pure(),
        // Print Layout: hide the white space (margins, headers, footers) between pages. Screen only.
        CommandSpec::new("view.hideWhiteSpace", "Hide White Space", "View › Show", |s, v| toggle(s, v, |x| &mut x.hide_white_space))
            .params(r#"{"value"?: bool}"#)
            .pure(),
        // Focus and Full Screen View (#1678) fill the screen; turning one on turns the other off.
        // Full Screen View has no key of its own: Customize Keyboard binds one.
        CommandSpec::new("view.focus", "Focus", "View › Immersive", |s, v| {
            let r = toggle(s, v, |x| &mut x.focus_mode);
            s.view.full_screen_view &= !s.view.focus_mode;
            r
        })
        .params(r#"{"value"?: bool}"#)
        .pure(),
        CommandSpec::new("view.fullScreenView", "Full Screen View", "View › Immersive", |s, v| {
            let r = toggle(s, v, |x| &mut x.full_screen_view);
            s.view.focus_mode &= !s.view.full_screen_view;
            r
        })
        .params(r#"{"value"?: bool}"#)
        .pure(),
        CommandSpec::new("view.ruler", "Ruler", "View › Show", |s, v| toggle(s, v, |x| &mut x.ruler)).pure(),
        // The drawing grid over the page (screen only; never printed or exported).
        CommandSpec::new("view.gridlines", "Gridlines", "View › Show", |s, v| toggle(s, v, |x| &mut x.gridlines))
            .params(r#"{"value"?: bool}"#)
            .state(|s| (json!(s.view.gridlines), Value::Null))
            .pure(),
        // Outlines of table cells (screen only; never printed or exported).
        CommandSpec::new("table.viewGridlines", "View Gridlines", "Table Layout › Table", |s, v| toggle(s, v, |x| &mut x.table_gridlines))
            .params(r#"{"value"?: bool}"#)
            .pure(),
        CommandSpec::new("view.navigationPane", "Navigation Pane", "View › Show", |s, v| toggle(s, v, |x| &mut x.nav_pane)).pure(),
        CommandSpec::new("view.zoom", "Zoom", "View › Zoom", zoom)
            .params(r#"{"value": percent (10-500) | "pageWidth" | "onePage" | "multiplePages"}"#)
            .pure(),
        CommandSpec::new("view.zoom100", "100%", "View › Zoom", |s, _| zoom(s, &json!({"value": 100}))).pure(),
        CommandSpec::new("view.zoomIn", "Zoom In", "View › Zoom", |s, _| {
            let z = ((s.view.zoom * 10.0).round() / 10.0 + 0.1).min(5.0);
            zoom(s, &json!({"value": z * 100.0}))
        })
        .pure(),
        CommandSpec::new("view.zoomOut", "Zoom Out", "View › Zoom", |s, _| {
            let z = ((s.view.zoom * 10.0).round() / 10.0 - 0.1).max(0.1);
            zoom(s, &json!({"value": z * 100.0}))
        })
        .pure(),
        CommandSpec::new("view.onePage", "One Page", "View › Zoom", |s, _| zoom(s, &json!({"value": "onePage"}))).pure(),
        CommandSpec::new("view.multiplePages", "Multiple Pages", "View › Zoom", |s, _| zoom(s, &json!({"value": "multiplePages"}))).pure(),
        CommandSpec::new("view.pageWidth", "Page Width", "View › Zoom", |s, _| zoom(s, &json!({"value": "pageWidth"}))).pure(),
        CommandSpec::new("view.darkMode", "Switch Modes", "View › Dark Mode", |s, v| toggle(s, v, |x| &mut x.dark_mode)).pure(),
        // A forum post's theme: its model is dark, so the light theme is a paint remap of the exact palette colours. The tiles
        // repaint when the paint key changes (the worker's sync), as a dark page does.
        CommandSpec::new("view.postTheme", "Post Theme", "View › Dark Mode", |s, v| {
            let light = p::bool(v, "light").unwrap_or(!s.view.post_theme);
            s.view.post_theme = light;
            Ok(json!({"light": light}))
        })
        .params(r#"{"light"?: bool (omit to toggle)}"#)
        .state(|s| (json!(s.view.post_theme), Value::Null))
        .pure(),
        // The interface theme itself (light, dark, or follow the OS), next to dark pages (#1861).
        // The session can't paint: like split and new windows, this queues a request the front
        // end applies to its theme setting (which persists per user). Without a value it toggles
        // light and dark, as the manual switch did.
        CommandSpec::new("view.interfaceTheme", "Interface Theme", "View › Dark Mode", |s, v| match v.get("value") {
            None => {
                s.push_ui_request(json!({"toggle": "interfaceTheme"}));
                Ok(json!({"value": "toggle"}))
            }
            Some(Value::String(name)) => match name.as_str() {
                "light" | "dark" | "system" => {
                    s.push_ui_request(json!({"interfaceTheme": name}));
                    Ok(json!({"value": name}))
                }
                _ => Err(CmdError::Params("interface theme: light|dark|system".into())),
            },
            _ => Err(CmdError::Params("interface theme: light|dark|system".into())),
        })
        .params(r#"{"value"?: "light" | "dark" | "system"; without it, toggles light and dark}"#)
        .pure(),
        CommandSpec::new("view.stylesPane", "Styles Pane", "Home › Styles", |s, v| toggle(s, v, |x| &mut x.styles_pane)).pure(),
        // Where the Styles pane sits: docked right or left, or floating (#1756). No `dock` reads it.
        CommandSpec::new("view.stylesPaneDock", "Styles Pane Position", "Home › Styles", styles_pane_dock)
            .params(r#"{"dock"?: "left" | "right" | "float"}"#)
            .pure(),
        CommandSpec::new("view.commentsPane", "Comments Pane", "Review › Comments", |s, v| toggle(s, v, |x| &mut x.comments_pane)).pure(),
        CommandSpec::new("view.accessibilityPane", "Accessibility Pane", "Review › Accessibility", |s, v| {
            toggle(s, v, |x| &mut x.accessibility_pane)
        })
        .params(r#"{"value"?: bool}"#)
        .pure(),
        CommandSpec::new("view.altTextPane", "Alt Text Pane", "Review › Accessibility", |s, v| toggle(s, v, |x| &mut x.alt_text_pane))
            .params(r#"{"value"?: bool}"#)
            .pure(),
        CommandSpec::new("view.formatShapePane", "Format Shape Pane", "Shape Format › Shape Styles", |s, v| {
            toggle(s, v, |x| &mut x.format_shape_pane)
        })
        .params(r#"{"value"?: bool}"#)
        .pure(),
        CommandSpec::new("view.newWindow", "New Window", "View › Window", |s, _| {
            s.push_ui_request(json!({"open": "newWindow"}));
            sel_result(s)
        })
        .pure(),
        CommandSpec::new("view.switchWindows", "Switch Windows", "View › Window", switch_windows)
            .params(r#"{"id"?: n (make this open document the active one)} → {"documents": [{"id", "title", "path", "dirty", "active"}]} in the order they were opened"#)
            .pure(),
        CommandSpec::new("view.split", "Split", "View › Window", |s, _| {
            s.push_ui_request(json!({"toggle": "split"}));
            sel_result(s)
        })
        .key("Mod+Alt+S")
        .pure(),
        // The window fills the screen, OS-level full screen (#980). F11 as in browsers and most
        // desktop apps; ⌃⌘F first on macOS, where Ctrl is a key of its own (elsewhere Mod is Ctrl,
        // so "Mod+Ctrl+F" would read Ctrl+Ctrl+F). Escape also leaves it. The front end applies it.
        CommandSpec::new("view.fullScreen", "Full Screen", "View › Window", |s, v| toggle(s, v, |x| &mut x.full_screen))
            .params(r#"{"value"?: bool}"#)
            .key(super::mac_or("Mod+Ctrl+F / F11", "F11"))
            .when(full_screen_available)
            .pure(),
        CommandSpec::new("view.state", "View State", "View", |s, _| serde_json::to_value(&s.view).map_err(|e| CmdError::Failed(e.to_string())))
            .pure(),
        // EasyWriter (stage2.md G34): Viewing mode, a backup's preview, Open Read-Only: the session takes no edits.
        CommandSpec::new("view.readOnly", "Viewing", "Review › Editing Mode", |s, v| {
            s.view.read_only = p::bool(v, "value").unwrap_or(!s.view.read_only);
            Ok(json!({"value": s.view.read_only}))
        })
        .params(r#"{"value"?: bool (omit to toggle)}"#)
        .state(|s| (json!(s.view.read_only), Value::Null))
        .pure(),
        // Word › File › Options › Advanced › Numeral: how digits look on screen, in print, PDFs
        // and page images (display only; the document text keeps the typed codepoints).
        CommandSpec::new("view.numeral", "Numerals", "File › Options › Advanced", |s, v| match v.get("value") {
            None => Ok(json!({"value": s.view.numeral})),
            Some(Value::String(name)) => {
                let Some(mode) = NumeralMode::parse(name) else {
                    return Err(CmdError::Params("numeral mode: arabic|hindi|context|system".into()));
                };
                s.view.numeral = mode;
                s.relayout();
                Ok(json!({"value": s.view.numeral}))
            }
            Some(_) => Err(CmdError::Params("numeral mode: arabic|hindi|context|system".into())),
        })
        .params(r#"{"value"?: "arabic|hindi|context|system"}"#)
        .pure(),
    ]
}

/// The browser keeps full screen to itself (its own F11); the web app can't ask for it.
fn full_screen_available(_: &Session) -> Option<&'static str> {
    cfg!(target_arch = "wasm32").then_some("Use the browser's full screen (F11)")
}

fn mode(s: &mut Session, m: ViewMode, read: bool) -> CmdResult {
    if read && !s.view.read_mode {
        // Reading controls are session-only, and reset on each entry to the view.
        s.view.read_column_width = None;
        s.view.read_zoom = 1.0;
        s.view.read_line_spacing = None;
        s.view.read_page_color = ReadPageColor::None;
    }
    s.view.mode = m;
    s.view.read_mode = read;
    s.view.immersive = false;
    s.relayout();
    Ok(json!({"mode": m, "readMode": read}))
}

/// A Reader text option (Immersive Reader's, and Read Mode's View menu): toggled, or set to `value`; the view lays its text out
/// again.
fn reader_toggle(
    s: &mut Session,
    v: &Value,
    f: fn(&mut crate::ViewState) -> &mut bool,
) -> CmdResult {
    let r = toggle(s, v, f)?;
    if s.view.immersive || s.view.read_mode {
        s.relayout();
    }
    Ok(r)
}

/// `view.lineFocus`: the lines Immersive Reader leaves undimmed round the caret, set to `value` or read.
fn line_focus(s: &mut Session, v: &Value) -> CmdResult {
    if let Some(x) = v.get("value") {
        s.view.line_focus = match x.as_u64() {
            Some(n @ (0 | 1 | 3 | 5)) => n as u8,
            _ => return Err(CmdError::Params("line focus is 0, 1, 3 or 5 lines".into())),
        };
    }
    Ok(json!({"lines": s.view.line_focus}))
}

/// The strip of page `page` Line Focus leaves undimmed, in points from the page's top.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FocusBand {
    pub page: usize,
    pub top: f32,
    pub bottom: f32,
}

/// The band Line Focus leaves undimmed round the caret's line in the layout last made: `line_focus` caret lines high with the
/// caret's in the middle, moved inside the page and kept as high as the page allows. None outside Immersive Reader, with Line
/// Focus off, or before a layout.
pub fn line_focus_band(s: &Session) -> Option<FocusBand> {
    if !s.view.immersive || s.view.line_focus == 0 {
        return None;
    }
    let layout = s.last_layout()?;
    let caret = layout.caret(&s.sel.focus)?;
    let page_h = layout.pages.get(caret.page)?.h;
    let n = f32::from(s.view.line_focus);
    let height = (caret.height * n).min(page_h);
    let top = (caret.top - caret.height * (n - 1.0) / 2.0)
        .min(page_h - height)
        .max(0.0);
    Some(FocusBand {
        page: caret.page,
        top,
        bottom: top + height,
    })
}

/// The fills that dim page `page`, `w` by `h` points, round `band`: above and below the band on its page, the whole of any
/// other page.
pub fn focus_dims(band: &FocusBand, page: usize, w: f32, h: f32) -> Vec<crate::render::Draw> {
    let spans = if page == band.page {
        vec![(0.0, band.top), (band.bottom, h)]
    } else {
        vec![(0.0, h)]
    };
    spans
        .into_iter()
        .filter(|(y0, y1)| y1 > y0)
        .map(|(y0, y1)| crate::render::Draw::Fill {
            rect: ew_geom::Rect::new(0.0, y0, w, y1 - y0),
            color: ew_doc::props::Rgb::BLACK,
            alpha: FOCUS_DIM,
            // A text background is dimmed toward black under Inverse, where another fill would turn light.
            text_bg: true,
        })
        .collect()
}

/// How strongly Line Focus dims the lines outside its band (black at this alpha).
const FOCUS_DIM: f32 = 0.5;

/// `view.window`: the room the continuous views flow to (see its spec). Lengths are clamped as the layout clamps a page.
fn window(s: &mut Session, v: &Value) -> CmdResult {
    let len = |x: &Value| {
        x.as_f64()
            .filter(|n| n.is_finite())
            .map(|n| (n as f32).clamp(144.0, 20_000.0))
    };
    let bad = || {
        CmdError::Params(
            "view.window: web, reader and margin are points, read is [width, height] in points"
                .into(),
        )
    };
    if let Some(x) = v.get("web") {
        s.view.web_width = len(x).ok_or_else(bad)?;
    }
    // The room round the text, 0 to 144 points (two inches).
    if let Some(x) = v.get("margin") {
        s.view.web_margin = x
            .as_f64()
            .filter(|n| n.is_finite())
            .map(|n| (n as f32).clamp(0.0, 144.0))
            .ok_or_else(bad)?;
    }
    if let Some(x) = v.get("read") {
        let (Some(w), Some(h)) = (x.get(0).and_then(len), x.get(1).and_then(len)) else {
            return Err(bad());
        };
        (s.view.read_width, s.view.read_height) = (w, h);
    }
    match v.get("reader") {
        Some(Value::Null) => s.view.reader_width = None,
        Some(x) => s.view.reader_width = Some(len(x).ok_or_else(bad)?),
        None => {}
    }
    if let Some(w) = p::bool(v, "wrap") {
        s.view.wrap_to_window = w;
    }
    let v = &s.view;
    Ok(
        json!({"web": v.web_width, "read": [v.read_width, v.read_height], "reader": v.reader_width, "margin": v.web_margin, "wrap": v.wrap_to_window}),
    )
}

fn styles_pane_dock(s: &mut Session, v: &Value) -> CmdResult {
    if let Some(d) = v.get("dock") {
        let Some(dock) = d.as_str().and_then(crate::StylesPaneDock::parse) else {
            return Err(CmdError::Params("dock must be left, right or float".into()));
        };
        s.view.styles_pane_dock = dock;
    }
    Ok(json!({"dock": s.view.styles_pane_dock.name()}))
}

fn read_column_width(s: &mut Session, v: &Value) -> CmdResult {
    let width = match v.get("value").and_then(Value::as_str) {
        Some("auto") => None,
        Some("narrow") => Some(180.0),
        Some("medium") => Some(240.0),
        Some("wide") => Some(350.0),
        Some("page") => Some(612.0),
        _ => {
            return Err(CmdError::Params(
                "column width must be auto, narrow, medium, wide, or page".into(),
            ));
        }
    };
    s.view.read_column_width = width;
    Ok(json!({"width": width}))
}

fn read_text_size(s: &mut Session, v: &Value) -> CmdResult {
    let Some(pct) = v.get("value").and_then(Value::as_f64) else {
        return Err(CmdError::Params(
            "reading text size must be a percentage".into(),
        ));
    };
    if !pct.is_finite() || !(75.0..=150.0).contains(&pct) {
        return Err(CmdError::Params("reading text size must be 75–150%".into()));
    }
    s.view.read_zoom = pct as f32 / 100.0;
    Ok(json!({"percent": pct}))
}

fn read_line_spacing(s: &mut Session, v: &Value) -> CmdResult {
    let value = v.get("value");
    let spacing = match value {
        Some(Value::String(s)) if s == "document" => None,
        Some(Value::Number(n)) if matches!(n.as_f64(), Some(1.0 | 1.25 | 1.5 | 2.0)) => {
            n.as_f64().map(|n| n as f32)
        }
        _ => {
            return Err(CmdError::Params(
                "reading line spacing must be document, 1, 1.25, 1.5, or 2".into(),
            ));
        }
    };
    s.view.read_line_spacing = spacing;
    Ok(json!({"spacing": spacing}))
}

/// Read Mode › View › Page Color, as in Word. Screen only: the document and its own page color
/// are unchanged.
#[derive(
    Clone, Copy, Debug, Default, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize,
)]
#[serde(rename_all = "camelCase")]
pub enum ReadPageColor {
    /// White paper; the document's page color and page picture are not shown.
    #[default]
    None,
    /// Sepia paper (Word's RGB 112, 66, 20 at 80% transparency over white); the text keeps its colors.
    Sepia,
    /// A dark page with light text, as View › Switch Modes draws it.
    Inverse,
}

fn read_page_color(s: &mut Session, v: &Value) -> CmdResult {
    let color = match v.get("value").and_then(Value::as_str) {
        Some("none") => ReadPageColor::None,
        Some("sepia") => ReadPageColor::Sepia,
        Some("inverse") => ReadPageColor::Inverse,
        _ => {
            return Err(CmdError::Params(
                "reading page color must be none, sepia, or inverse".into(),
            ));
        }
    };
    s.view.read_page_color = color;
    Ok(json!({"pageColor": color}))
}

/// The zoom a document is saved with (#995): the fit mode, else the percentage; `None` at 100%.
pub(crate) fn saved_zoom(v: &crate::ViewState) -> Option<Zoom> {
    let fit = match v.fit.as_str() {
        "onePage" => Some(ZoomFit::OnePage),
        "pageWidth" => Some(ZoomFit::PageWidth),
        "textWidth" => Some(ZoomFit::TextWidth),
        _ => None,
    };
    let percent = if v.zoom.is_finite() {
        (v.zoom * 100.0).round().clamp(10.0, 500.0) as u32
    } else {
        100
    };
    Some(Zoom { percent, fit }).filter(|z| z.percent != 100 || z.fit.is_some())
}

/// Show an opened document at the zoom it was saved with.
pub(crate) fn restore_zoom(s: &mut Session, z: Zoom) {
    let fit = match z.fit {
        Some(ZoomFit::OnePage) => "onePage",
        Some(ZoomFit::PageWidth) => "pageWidth",
        Some(ZoomFit::TextWidth) => "textWidth",
        None => "",
    };
    s.view.zoom = z.percent.clamp(10, 500) as f32 / 100.0;
    s.view.fit = fit.into();
    s.view.multi_page = false;
    s.view.single_column = fit == "onePage" || fit == "pageWidth";
}

fn zoom(s: &mut Session, v: &Value) -> CmdResult {
    match v.get("value") {
        Some(Value::String(f))
            if ["pageWidth", "onePage", "multiplePages", "textWidth"].contains(&f.as_str()) =>
        {
            s.view.fit = f.clone();
            s.view.multi_page = f == "multiplePages";
            s.view.single_column = f == "onePage" || f == "pageWidth";
        }
        Some(x) => {
            let pct = x
                .as_f64()
                .ok_or_else(|| CmdError::Params("zoom percent or fit mode".into()))?
                as f32;
            if !(10.0..=500.0).contains(&pct) {
                return Err(CmdError::Params("zoom must be 10–500%".into()));
            }
            s.view.zoom = pct / 100.0;
            s.view.fit.clear();
            s.view.multi_page = false;
        }
        None => {
            s.push_ui_request(json!({"open": "zoom"}));
        }
    }
    Ok(json!({"zoom": s.view.zoom, "fit": s.view.fit}))
}

/// View › Window › Switch Windows: the open documents, or make one of them active.
fn switch_windows(s: &mut Session, v: &Value) -> CmdResult {
    if let Some(x) = v.get("id").filter(|x| !x.is_null()) {
        let id = x
            .as_u64()
            .ok_or_else(|| CmdError::Params("`id` must be an open document's id".into()))?;
        s.activate(id)?;
    }
    Ok(json!({"documents": s.documents()}))
}

/// The page display options the view sets (the viewport's tiles): Show Document Text off leaves the body out of the pages;
/// Display for Review and Track Changes Options say how the changes are drawn (stage2.md G43, G25), and Highlight Merge
/// Fields shades the merge fields. Hide Ink leaves the ink out, and so does Ink Replay while the page area draws the strokes
/// again (engine-tools-2: Word hides the ink before it replays it).
pub fn display_options(s: &Session) -> ew_doc_layout::display::DisplayOptions {
    use crate::view::ReviewDisplay;
    let d = s.view.display_for_review;
    ew_doc_layout::display::DisplayOptions {
        show_document_text: s.view.show_document_text,
        markup: s.view.show_markup,
        simple_markup: d == ReviewDisplay::SimpleMarkup,
        original: d == ReviewDisplay::Original,
        revisions: s.prefs.markup.clone(),
        merge_fields: s.merge.highlight,
        hide_ink: s.view.hide_ink || s.view.draw.replay,
        suggestions: true,
        shaded_fields: shaded_fields(s),
        gridlines: s.view.gridlines,
        ..Default::default()
    }
}

/// The stretches field shading draws on grey under the person's choice (`Prefs::field_shading`): none, the fields the selection
/// is in or touches, or every field of every story shown. The stories are walked once for each document, revision and
/// selection.
pub fn shaded_fields(s: &Session) -> Vec<ew_doc_layout::display::ShadedField> {
    use ew_doc_layout::display::FieldShading;
    let selection = match s.prefs.field_shading {
        FieldShading::Never => return Vec::new(),
        FieldShading::WhenSelected => Some(s.sel.ordered()),
        FieldShading::Always => None,
    };
    let key = (s.document_id(), s.rev(), selection);
    let mut kept = s
        .shaded_fields
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    if let Some((k, pieces)) = kept.as_ref()
        && *k == key
    {
        return pieces.clone();
    }
    let pieces = walk_shaded_fields(s, key.2.as_ref());
    *kept = Some((key, pieces.clone()));
    pieces
}

/// The fields that meet `selection`, or every field of every story shown without one. A range field shades each paragraph it
/// spans, so a table between its ends is shaded cell by cell. Stretches are merged per paragraph, so a field inside another is
/// filled once.
fn walk_shaded_fields(
    s: &Session,
    selection: Option<&(ew_doc::Pos, ew_doc::Pos)>,
) -> Vec<ew_doc_layout::display::ShadedField> {
    use ew_doc::Pos;
    use ew_doc::para::{InlineObject, OBJ};
    use ew_doc_layout::display::ShadedField;
    let obj = OBJ.len_utf8();
    // A field whose markers are at `start` and `end` meets the selection when they overlap, either end included.
    let meets = |start: &Pos, end: &Pos| {
        selection.is_none_or(|(a, b)| {
            start <= b
                && *a
                    <= Pos {
                        off: end.off + obj,
                        ..end.clone()
                    }
        })
    };
    let (stories, simple_in) = match selection {
        // A simple field meets the selection only in a paragraph the selection spans.
        Some((a, b)) => (vec![a.story], Some(s.doc.paths_between(a, b))),
        None => (s.doc.shown_stories(), None),
    };
    let mut pieces: Vec<ShadedField> = Vec::new();
    for story in stories {
        let paths = simple_in.clone().unwrap_or_else(|| s.doc.para_paths(story));
        for path in paths {
            let Some(para) = s.doc.para(story, &path) else {
                continue;
            };
            for off in para.object_offsets() {
                let at = Pos {
                    story,
                    path: path.clone(),
                    off,
                };
                if matches!(para.object_at(off), Some(InlineObject::Field { .. }))
                    && meets(&at, &at)
                {
                    pieces.push(ShadedField {
                        story,
                        path: path.clone(),
                        from: off,
                        to: off + obj,
                    });
                }
            }
        }
        for range in s.doc.field_ranges(story) {
            let (start, end) = (&range.start, &range.end);
            if !meets(start, end) {
                continue;
            }
            for path in s.doc.paths_between(start, end) {
                let len = s.doc.para(story, &path).map_or(0, |p| p.text.len());
                let from = if path == start.path { start.off } else { 0 };
                let to = if path == end.path { end.off + obj } else { len };
                pieces.push(ShadedField {
                    story,
                    path,
                    from,
                    to,
                });
            }
        }
    }
    pieces.sort_by(|x, y| (x.story, &x.path, x.from).cmp(&(y.story, &y.path, y.from)));
    let mut merged: Vec<ShadedField> = Vec::new();
    for piece in pieces {
        match merged.last_mut() {
            Some(last)
                if last.story == piece.story
                    && last.path == piece.path
                    && piece.from <= last.to =>
            {
                last.to = last.to.max(piece.to);
            }
            _ => merged.push(piece),
        }
    }
    merged
}

#[cfg(test)]
mod tests;
