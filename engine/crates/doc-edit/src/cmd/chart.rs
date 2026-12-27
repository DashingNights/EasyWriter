//! Insert › Chart and the Chart Design tab's engine commands: insert a Super chart, read the selected chart, and change its look,
//! its table and its rows and columns.
//!
//! A document's chart is a [`Chart`] that owns its table, held by an [`InlineObject::Graphic`] ([`Graphic::of_chart`]): layout
//! draws it from the model, and a .docx export writes it as a picture. A chart read from a file stays a Word chart, which these
//! commands read as one and do not edit.

use std::collections::BTreeSet;
use std::sync::Arc;

use ew_doc::chart::{Chart, ChartLook, Kind, Series, kept_kind_name};
use ew_doc::graphic::{ChartOf, Embedded, Graphic};
use ew_doc::para::{Float, InlineObject};
use ew_doc::{Pos, StoryRef};
use ew_docx::{Stays, WordChart, word_chart};
use serde_json::{Value, json};

use super::objects::selected;
use super::{delete_selection, sel_result};
use crate::{CmdError, CmdResult, CommandSpec, Selection, Session, p};

/// A new chart's size: 15 × 7.5 cm, points.
pub const DEFAULT_W: f32 = 15.0 / 2.54 * 72.0;
pub const DEFAULT_H: f32 = 7.5 / 2.54 * 72.0;

const DATA: &str = r#"{"categories": [string], "series": [{"name": string, "values": [number|null], "color"?: number}]}"#;
/// `insert.chart`'s arguments before a document's chart was Super's model.
const RETIRED: [&str; 5] = ["type", "data", "title", "legend", "dataLabels"];
const TOO_BIG: &str =
    "This chart is too big: a chart holds at most 255 series, 4,000 rows and 100,000 values.";
const NO_CHART: &str = "Select a chart first.";
const WORD_CHART: &str = "Convert this Word chart to an EasyWriter chart to change it.";
const NO_WORD_CHART: &str = "This document has no Word chart.";
const SELECT_WORD_CHART: &str = "Select a Word chart first.";
const ONE_STAYS: &str = "EasyWriter cannot draw this chart, so it stays a Word chart.";
const ALL_STAY: &str = "EasyWriter cannot draw these charts, so they stay Word charts.";

pub fn specs() -> Vec<CommandSpec> {
    vec![
        CommandSpec::new("insert.chart", "Chart", "Insert › Illustrations", insert).params(
            r#"{"kind"?: "column|stackedColumn|percentColumn|bar|stackedBar|percentBar|line|lineMarkers|area|stackedArea|percentArea|pie|doughnut|scatter|radar", "chart"?: Chart (a whole chart, as chart.get gives it), "width"?: pt, "height"?: pt} (neither kind nor chart: the chart type picker)"#,
        ),
        CommandSpec::new("chart.get", "Chart", "Chart Design", |s, _| Ok(chart_json(s)))
            .pure()
            .state(|s| (Value::Null, chart_json(s)))
            .when(any_chart),
        CommandSpec::new("chart.list", "Charts", "Chart Design", |s, _| Ok(list_json(s)))
            .pure()
            .state(|s| (Value::Null, list_json(s)))
            .params(r#"{} -> [{"n": number, "id": number, "page": number|null, "of": "super|word", "selected": bool, "title": string|null, "type": string|null, "canConvert": bool, "leftOut": [string], "stays": null|{"kind": string, "why": "kind|combo|noNumbers|noPart|tooBig|secondAxis"}}] (every chart in reading order)"#),
        CommandSpec::new("chart.convert", "Convert to EasyWriter chart", "Chart Design", convert)
            .params(r#"{"scope": "selected|all", "id"?: number} (id: the drawing id chart.list gives; without it, the selected chart)"#)
            .when(has_word_chart),
        CommandSpec::new("chart.look", "Chart Look", "Chart Design", |s, v| {
            let look: ChartLook = serde_json::from_value(v.get("look").cloned().unwrap_or(Value::Null))
                .map_err(|e| CmdError::Params(format!("`look`: {e}")))?;
            if look.hidden_cells.is_some() {
                return Err(CmdError::Params("A document chart has no hidden cells.".into()));
            }
            edit(s, |c| {
                look.apply(c);
                Ok(())
            })
        })
        .params(r#"{"look": {"kind"?: {"column": "standard|stacked|percent"}|"pie"|..., "title"?: string, "description"?: string, "legend"?: "hidden|top|bottom|left|right", "labels"?: "hidden|values", "palette"?: "theme"|{"monochrome": number}, "category"?: {"shown"?, "title"?, "format"?, "majorGridlines"?, "minorGridlines"?}, "value"?: {...}, "blanks"?: "gap|zero|span"}} (a text of nothing takes a title away, or links an axis format to the table)"#)
        .when(has_chart),
        CommandSpec::new("chart.editData", "Edit Data", "Chart Design › Data", |s, v| {
            let d = v.get("data").unwrap_or(v);
            let (cats, series) = (d.get("categories"), d.get("series"));
            if cats.is_none() && series.is_none() {
                return Err(CmdError::Params(format!("`data` is required: {DATA}")));
            }
            let cats = cats.map(categories).transpose()?;
            let series = series.map(series_list).transpose()?;
            edit(s, move |c| {
                if let Some(cats) = cats {
                    c.categories = cats;
                }
                if let Some(series) = series {
                    c.series = series;
                }
                // A scatter's x values come from its first column: kept ones would rebuild it as it was.
                for s in &mut c.series {
                    s.x_values = None;
                }
                fits(c)
            })
        })
        .params(r#"{"data": {"categories"?: [string], "series"?: [{"name": string, "values": [number|null], "color"?: number}]}} (a series sent with no color takes the smallest index no other holds)"#)
        .when(has_chart),
        CommandSpec::new("chart.switch", "Switch Row/Column", "Chart Design › Data", |s, _| {
            edit(s, |c| {
                *c = c.switched().ok_or_else(|| {
                    CmdError::Params("Scatter charts keep their x values in the first column.".into())
                })?;
                fits(c)
            })
        })
        .when(has_chart),
    ]
}

/// `{chart, of, canConvert, kind, why}`: the selected Super chart with each series' colour that is none given as its place, what
/// chart the selection is ("super", "word" or null), and for a Word chart whether it converts, or its kind and why it stays.
/// `chart.get` answers it as a command and as a state, which is how the ribbon reads it.
fn chart_json(s: &Session) -> Value {
    match selected_graphic(s).as_deref().map(Graphic::chart_of) {
        Some(ChartOf::Super(chart)) => {
            let mut shown = serde_json::to_value(chart).unwrap_or(Value::Null);
            if let Some(series) = shown.get_mut("series").and_then(Value::as_array_mut) {
                for (place, s) in series.iter_mut().enumerate() {
                    if s.get("color").is_none_or(Value::is_null) {
                        s["color"] = place.into();
                    }
                }
            }
            json!({"chart": shown, "of": "super", "canConvert": false, "kind": null, "why": null})
        }
        Some(ChartOf::Word(source)) => match read_word(s, source) {
            WordChart::Converts { .. } => {
                json!({"chart": null, "of": "word", "canConvert": true, "kind": null, "why": null})
            }
            WordChart::Stays { kind, why } => {
                json!({"chart": null, "of": "word", "canConvert": false,
                "kind": kept_kind_name(&kind), "why": why_id(why)})
            }
        },
        Some(ChartOf::No) | None => {
            json!({"chart": null, "of": null, "canConvert": false, "kind": null, "why": null})
        }
    }
}

/// A chart the walk finds: a Super chart, or a Word chart with its source (None when the file gave it none).
#[derive(Clone, Copy)]
enum Found<'a> {
    Super(&'a Chart),
    Word(Option<&'a Embedded>),
}

/// A chart of the document: where it is, its drawing id (0 until the document's ids are given) and what it is.
struct Entry<'a> {
    pos: Pos,
    id: u32,
    chart: Found<'a>,
}

/// Every Super and Word chart of the document in reading order: the body, then each part (headers, footers, notes, comments,
/// text boxes) in key order, each story's paragraphs in order, tables and containers included.
fn charts(s: &Session) -> Vec<Entry<'_>> {
    let mut out = Vec::new();
    let stories =
        std::iter::once(StoryRef::Body).chain(s.doc.parts.keys().map(|k| StoryRef::Part(*k)));
    for story in stories {
        for path in s.doc.para_paths(story) {
            let Some(p) = s.doc.para(story, &path) else {
                continue;
            };
            // ponytail: a group's members are not walked; the docx reader puts no chart in a group.
            for (off, o) in p.objects_with_offsets() {
                let InlineObject::Graphic { float, graphic, .. } = o else {
                    continue;
                };
                let chart = match graphic.chart_of() {
                    ChartOf::Super(chart) => Found::Super(chart),
                    ChartOf::Word(source) => Found::Word(source),
                    ChartOf::No => continue,
                };
                out.push(Entry {
                    pos: Pos::new(story, path.clone(), off),
                    id: float.id.0,
                    chart,
                });
            }
        }
    }
    out
}

/// A Word chart read as a Super chart, or why it stays one.
// ponytail: parses a Word chart's part each time chart.get answers with it selected and for every chart on each chart.list (the
// conversion dialog, a double click on a drawing, a .docx export); cache by part name if a document of many charts makes those
// slow.
fn read_word(s: &Session, source: Option<&Embedded>) -> WordChart {
    match source {
        Some(source) => word_chart(&s.doc, source),
        None => WordChart::Stays {
            kind: String::new(),
            why: Stays::NoPart,
        },
    }
}

/// Why a chart stays a Word chart, as `chart.get`, `chart.list` and `chart.convert` name it.
fn why_id(why: Stays) -> &'static str {
    match why {
        Stays::Kind => "kind",
        Stays::Combo => "combo",
        Stays::SecondAxis => "secondAxis",
        Stays::NoNumbers => "noNumbers",
        Stays::NoPart => "noPart",
        Stays::TooBig => "tooBig",
    }
}

/// `chart.list`: one row a chart of [`charts`], numbered from 1 in that order. The page is the last layout's, null before one.
fn list_json(s: &Session) -> Value {
    let at = selected(s).map(|(pos, _)| pos);
    let layout = s.last_layout();
    let mut rows = Vec::new();
    for (place, entry) in charts(s).into_iter().enumerate() {
        let page = layout.as_ref().and_then(|l| {
            l.caret(&entry.pos)
                .and_then(|c| l.pages.get(c.page))
                .map(|p| p.number)
        });
        let mut row = json!({"n": place + 1, "id": entry.id, "page": page, "selected": at.as_ref() == Some(&entry.pos),
            "title": null, "type": null, "canConvert": false, "leftOut": [], "stays": null});
        match entry.chart {
            Found::Super(chart) => {
                row["of"] = "super".into();
                row["title"] = json!(chart.title);
                row["type"] = chart.kind.id().into();
            }
            Found::Word(source) => {
                row["of"] = "word".into();
                match read_word(s, source) {
                    WordChart::Converts { chart, left_out } => {
                        row["title"] = json!(chart.title);
                        row["type"] = chart.kind.id().into();
                        row["canConvert"] = true.into();
                        row["leftOut"] = json!(left_out);
                    }
                    WordChart::Stays { kind, why } => {
                        row["stays"] = json!({"kind": kept_kind_name(&kind), "why": why_id(why)});
                    }
                }
            }
        }
        rows.push(row);
    }
    Value::Array(rows)
}

/// `chart.convert`'s gate: the document holds a Word chart. It reads no chart part.
fn has_word_chart(s: &Session) -> Option<&'static str> {
    let any = charts(s)
        .iter()
        .any(|entry| matches!(entry.chart, Found::Word(_)));
    (!any).then_some(NO_WORD_CHART)
}

/// Which charts `chart.convert` takes.
enum Scope {
    /// The chart with this drawing id, or the selected chart.
    Selected(Option<u32>),
    /// Every Word chart.
    All,
}

/// Each Word chart in scope that Super can draw becomes a Super chart in its place: only the object's `graphic` changes, and the
/// Word chart's parts stay in the passthrough, so undo brings it back. Answers what each left out or why it stayed.
fn convert(s: &mut Session, v: &Value) -> CmdResult {
    let id = match v.get("id") {
        None | Some(Value::Null) => None,
        Some(id) => Some(
            id.as_u64()
                .and_then(|id| u32::try_from(id).ok())
                .ok_or_else(|| CmdError::Params("`id` is a drawing id from chart.list.".into()))?,
        ),
    };
    let scope = match v.get("scope").and_then(Value::as_str) {
        Some("selected") => Scope::Selected(id),
        Some("all") => Scope::All,
        _ => {
            return Err(CmdError::Params(
                r#"`scope` is "selected" or "all"."#.into(),
            ));
        }
    };
    let list = charts(s);
    let words: Vec<(usize, &Pos, Option<&Embedded>)> = match scope {
        Scope::All => list
            .iter()
            .enumerate()
            .filter_map(|(place, entry)| match entry.chart {
                Found::Word(source) => Some((place + 1, &entry.pos, source)),
                Found::Super(_) => None,
            })
            .collect(),
        Scope::Selected(id) => {
            let at = selected(s).map(|(pos, _)| pos);
            let (place, entry) = match id {
                Some(id) => list
                    .iter()
                    .enumerate()
                    .find(|(_, entry)| entry.id == id)
                    .ok_or_else(|| CmdError::Params(format!("No chart has the id {id}.")))?,
                None => list
                    .iter()
                    .enumerate()
                    .find(|(_, entry)| at.as_ref() == Some(&entry.pos))
                    .ok_or_else(|| CmdError::Disabled(SELECT_WORD_CHART.into()))?,
            };
            let Found::Word(source) = entry.chart else {
                return Err(CmdError::Disabled(SELECT_WORD_CHART.into()));
            };
            vec![(place + 1, &entry.pos, source)]
        }
    };
    let (mut converted, mut stayed, mut next) = (Vec::new(), Vec::new(), Vec::new());
    for &(n, pos, source) in &words {
        match read_word(s, source) {
            WordChart::Converts { chart, left_out } => {
                converted.push(json!({"n": n, "leftOut": left_out}));
                next.push((pos.clone(), chart));
            }
            WordChart::Stays { kind, why } => {
                stayed.push(json!({"n": n, "kind": kept_kind_name(&kind), "why": why_id(why)}));
            }
        }
    }
    if next.is_empty() {
        let why = if words.len() == 1 {
            ONE_STAYS
        } else {
            ALL_STAY
        };
        return Err(CmdError::Disabled(why.into()));
    }
    for (pos, mut chart) in next {
        chart.sanitize();
        let para = s.doc.para_mut(pos.story, &pos.path)?;
        if let Some(InlineObject::Graphic { graphic, .. }) = para.object_at_mut(pos.off) {
            *graphic = Arc::new(Graphic::of_chart(chart));
        }
        para.touch();
    }
    Ok(json!({"converted": converted, "stayed": stayed}))
}

fn selected_graphic(s: &Session) -> Option<Arc<Graphic>> {
    match selected(s) {
        Some((_, InlineObject::Graphic { graphic, .. })) => Some(graphic),
        _ => None,
    }
}

/// The selected Super chart.
pub fn selected_chart(s: &Session) -> Option<Arc<Chart>> {
    selected_graphic(s).and_then(|g| g.chart.clone())
}

/// `chart.get`'s gate: a Super chart or a Word chart is selected.
fn any_chart(s: &Session) -> Option<&'static str> {
    match selected_graphic(s).as_deref().map(Graphic::chart_of) {
        Some(ChartOf::Super(_) | ChartOf::Word(_)) => None,
        Some(ChartOf::No) | None => Some(NO_CHART),
    }
}

/// The editing commands' gate: a Super chart is selected.
fn has_chart(s: &Session) -> Option<&'static str> {
    match selected_graphic(s).as_deref().map(Graphic::chart_of) {
        Some(ChartOf::Super(_)) => None,
        Some(ChartOf::Word(_)) => Some(WORD_CHART),
        Some(ChartOf::No) | None => Some(NO_CHART),
    }
}

/// Refuses a chart whose table does not fit, before `sanitize` would cut it.
fn fits(c: &Chart) -> Result<(), CmdError> {
    if c.fits_table() {
        Ok(())
    } else {
        Err(CmdError::Params(TOO_BIG.into()))
    }
}

fn insert(s: &mut Session, v: &Value) -> CmdResult {
    if RETIRED.iter().any(|k| v.get(k).is_some()) {
        return Err(CmdError::Params(
            "`type`, `data`, `title`, `legend` and `dataLabels` are gone: pass `kind` (a chart type id) or `chart` (a whole chart)."
                .into(),
        ));
    }
    let mut chart = match (v.get("kind"), v.get("chart")) {
        (Some(_), Some(_)) => {
            return Err(CmdError::Params("Pass `kind` or `chart`, not both.".into()));
        }
        // Neither: Insert › Chart's picker, as the ribbon button does.
        (None, None) => {
            s.push_ui_request(json!({"open": "insertChart"}));
            return sel_result(s);
        }
        (Some(kind), None) => {
            let kind = kind.as_str().and_then(Kind::from_id).ok_or_else(|| {
                let id = kind
                    .as_str()
                    .map_or_else(|| kind.to_string(), str::to_owned);
                let ids: Vec<&str> = Kind::ALL.iter().map(|k| k.id()).collect();
                CmdError::Params(format!("unknown chart kind `{id}`: {}", ids.join("|")))
            })?;
            Chart {
                title: Some("Chart Title".to_string()),
                description: None,
                ..Chart::sample(kind)
            }
        }
        (None, Some(chart)) => {
            let chart: Chart = serde_json::from_value(chart.clone())
                .map_err(|e| CmdError::Params(format!("`chart`: {e}")))?;
            fits(&chart)?;
            chart
        }
    };
    chart.sanitize();
    // Fitted to the text width, as Word sizes a new chart.
    let max_w = s
        .doc
        .sections()
        .first()
        .map(|(_, sp)| sp.text_width())
        .unwrap_or(468.0)
        .max(36.0);
    let w = p::f32(v, "width")
        .unwrap_or(DEFAULT_W)
        .clamp(36.0, 2000.0)
        .min(max_w);
    let h = p::f32(v, "height").unwrap_or(DEFAULT_H).clamp(36.0, 2000.0);
    let out = json!({"chart": &chart, "width": w, "height": h});
    let props = s.typing_props();
    let at = delete_selection(s)?;
    let obj = InlineObject::Graphic {
        w,
        h,
        alt: String::new(),
        float: Float::default(),
        graphic: Arc::new(Graphic::of_chart(chart)),
    };
    let end = s.doc.insert_object(&at, obj, &props)?;
    s.sel = Selection {
        anchor: at,
        focus: end,
    };
    Ok(out)
}

/// Change the selected Super chart with `f`, then sanitize it and put it in place: one undo step.
fn edit(s: &mut Session, f: impl FnOnce(&mut Chart) -> Result<(), CmdError>) -> CmdResult {
    let no_chart = || CmdError::Disabled(NO_CHART.into());
    let (pos, obj) = selected(s).ok_or_else(no_chart)?;
    let InlineObject::Graphic { graphic, .. } = obj else {
        return Err(no_chart());
    };
    let mut chart = match graphic.chart_of() {
        ChartOf::Super(chart) => chart.clone(),
        ChartOf::Word(_) => return Err(CmdError::Disabled(WORD_CHART.into())),
        ChartOf::No => return Err(no_chart()),
    };
    f(&mut chart)?;
    chart.sanitize();
    let out = json!({"chart": &chart});
    let next = Arc::new(Graphic::of_chart(chart));
    let para = s.doc.para_mut(pos.story, &pos.path)?;
    if let Some(InlineObject::Graphic { graphic, .. }) = para.object_at_mut(pos.off) {
        *graphic = next;
    }
    para.touch();
    Ok(out)
}

/// Category labels from JSON: strings, or numbers written as text.
fn categories(v: &Value) -> Result<Vec<String>, CmdError> {
    let a = v
        .as_array()
        .ok_or_else(|| CmdError::Params("`categories`: an array of strings".into()))?;
    Ok(a.iter().map(cell_text).collect())
}

fn cell_text(v: &Value) -> String {
    match v {
        Value::String(t) => t.clone(),
        Value::Null => String::new(),
        other => other.to_string(),
    }
}

/// Series from JSON: `[{"name", "values": [number|null|numeric string], "color"?}]`. A series sent with no colour takes the
/// smallest index no other series sent holds.
fn series_list(v: &Value) -> Result<Vec<Series>, CmdError> {
    let a = v
        .as_array()
        .ok_or_else(|| CmdError::Params(format!("`series`: {DATA}")))?;
    let mut series = a
        .iter()
        .map(|s| {
            let values = match s.get("values") {
                Some(Value::Array(vals)) => vals.iter().map(number).collect(),
                None | Some(Value::Null) => Vec::new(),
                Some(_) => {
                    return Err(CmdError::Params(
                        "`values`: an array of numbers (null for none)".into(),
                    ));
                }
            };
            let color = match s.get("color") {
                None | Some(Value::Null) => None,
                Some(c) => Some(
                    c.as_u64()
                        .and_then(|c| usize::try_from(c).ok())
                        .ok_or_else(|| {
                            CmdError::Params("`color`: a colour index, 0 or more, or null.".into())
                        })?,
                ),
            };
            Ok(Series {
                name: s.get("name").map(cell_text).unwrap_or_default(),
                values,
                x_values: None,
                color,
            })
        })
        .collect::<Result<Vec<Series>, CmdError>>()?;
    let mut taken: BTreeSet<usize> = series.iter().filter_map(|s| s.color).collect();
    for s in &mut series {
        if s.color.is_none() {
            let mut free = 0;
            while taken.contains(&free) {
                free += 1;
            }
            taken.insert(free);
            s.color = Some(free);
        }
    }
    Ok(series)
}

/// A value: a number, or text that reads as one; anything else (or not finite) is no value.
fn number(v: &Value) -> Option<f64> {
    match v {
        Value::Number(n) => n.as_f64(),
        Value::String(t) => t.trim().parse::<f64>().ok(),
        _ => None,
    }
    .filter(|x| x.is_finite())
}
