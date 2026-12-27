//! A Super chart as an Office chart part (`c:chartSpace`, ECMA-376 Part 1 §21.2) with the workbook that holds its data, for any
//! Office file. The part refers to the workbook's cells and caches what they hold. What its elements cannot say is in Super's own
//! extension ([`FileSpec`]), so [`chart_of_part`](crate::drawingml::chart_of_part) reads the chart back as it was. It holds no
//! fill, font or style: Office draws it in the file's theme. A workbook's chart parts are written by its own exporter from its
//! cells, and read back the same.

use std::collections::HashSet;

use ew_doc::chart::{
    Axis, Blanks, Chart, ExcelPlot, FileSpec, Grid, Kind, Labels, Legend, Markers, SUPER_EXT_NS,
    SUPER_EXT_URI, Series,
};

use crate::package::zip_entries;
use crate::xml::esc;

/// A chart part made from the model, with the workbook that holds its data.
pub struct ChartPart {
    /// The `c:chartSpace` part. Its `c:externalData` names the workbook by the relationship id [`DATA_REL_ID`].
    pub xml: String,
    /// The embedded workbook, an .xlsx. Its bytes depend on the chart alone.
    pub workbook: Vec<u8>,
}

/// The id of the chart part's one relationship, of the package kind, to its workbook.
pub const DATA_REL_ID: &str = "rId1";

const DECLARATION: &str = "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n";
/// The ids of the two axes. A plot names its axes by them, and each axis names the other.
const FIRST_AXIS: u32 = 500_000_001;
const VALUE_AXIS: u32 = 500_000_002;
/// The first number format id a workbook may define itself (ECMA-376 Part 1 §18.8.30 keeps the ones below).
const FIRST_FORMAT_ID: usize = 164;

/// `chart` as an Office chart part and its workbook. Both depend on the chart alone, so two calls give the same bytes.
#[must_use]
pub fn chart_part(chart: &Chart) -> ChartPart {
    let mut chart = chart.clone();
    chart.sanitize();
    let table = Table::of(&chart);
    let workbook = zip_entries(&workbook_parts(&table)).unwrap_or_else(|e| {
        log::warn!("a chart's workbook was not written: {e}");
        Vec::new()
    });
    ChartPart {
        xml: chart_space(&table),
        workbook,
    }
}

/// A sanitized chart with what the part and the workbook both ask of its table: the first column, the rows' values below their
/// names, and the number formats the cells hold.
struct Table<'a> {
    chart: &'a Chart,
    rows: usize,
    /// The numbers of a scatter's X column. None when the first column is text, which it is for every other kind.
    x: Option<&'a [Option<f64>]>,
    x_code: Option<&'a str>,
    value_code: Option<&'a str>,
}

impl<'a> Table<'a> {
    fn of(chart: &'a Chart) -> Table<'a> {
        let x = chart.series.first().and_then(|s| s.x_values.as_deref());
        Table {
            chart,
            rows: chart.points(),
            x,
            x_code: x.and_then(|_| held(&chart.axes.category)),
            value_code: held(&chart.axes.value),
        }
    }

    /// The cells of `column` (0 is the first) that hold the table's rows.
    fn range(&self, column: usize) -> String {
        let column = letters(column);
        match self.rows {
            1 => format!("Sheet1!${column}$2"),
            rows => format!("Sheet1!${column}$2:${column}${}", rows + 1),
        }
    }

    /// The first column as a series' reference: a scatter's numbers, else the labels.
    fn first_column(&self) -> String {
        match self.x {
            Some(x) => num_ref(&self.range(0), self.x_code, x),
            None => str_ref(&self.range(0), &self.chart.categories),
        }
    }

    /// The held number formats, each once: format j is the workbook's cell style j + 1.
    fn codes(&self) -> Vec<&'a str> {
        let mut codes: Vec<&str> = self.value_code.into_iter().collect();
        codes.extend(self.x_code.filter(|code| self.value_code != Some(code)));
        codes
    }
}

/// The number format of an axis's source cells, when it says more than "General".
fn held(axis: &Axis) -> Option<&str> {
    axis.source_format
        .as_deref()
        .filter(|code| !code.trim().is_empty() && !code.eq_ignore_ascii_case("general"))
}

/// The letters of a sheet's column, 0 for A: 25 is Z, 26 is AA and 255 is IV.
fn letters(column: usize) -> String {
    let last = char::from(b'A' + (column % 26) as u8);
    match column / 26 {
        0 => last.to_string(),
        before => format!("{}{last}", letters(before - 1)),
    }
}

fn chart_space(table: &Table<'_>) -> String {
    let chart = table.chart;
    let title = title(chart.title.as_deref());
    let untitled = u8::from(chart.title.is_none());
    let plot = plot(table);
    let axes = axes(table);
    let legend = match chart.legend {
        Legend::Hidden => None,
        Legend::Top => Some("t"),
        Legend::Bottom => Some("b"),
        Legend::Left => Some("l"),
        Legend::Right => Some("r"),
    }
    .map_or_else(String::new, |pos| {
        format!(r#"<c:legend><c:legendPos val="{pos}"/><c:overlay val="0"/></c:legend>"#)
    });
    let blanks = match chart.blanks {
        Blanks::Gap => "gap",
        Blanks::Zero => "zero",
        Blanks::Span => "span",
    };
    let extension = extension(chart);
    format!(
        concat!(
            "{}",
            r#"<c:chartSpace xmlns:c="http://schemas.openxmlformats.org/drawingml/2006/chart" "#,
            r#"xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" "#,
            r#"xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships">"#,
            r#"<c:date1904 val="0"/><c:roundedCorners val="0"/>"#,
            r#"<c:chart>{}<c:autoTitleDeleted val="{}"/>"#,
            r#"<c:plotArea><c:layout/>{}{}</c:plotArea>{}"#,
            r#"<c:plotVisOnly val="1"/><c:dispBlanksAs val="{}"/></c:chart>"#,
            r#"<c:externalData r:id="{}"><c:autoUpdate val="0"/></c:externalData>{}</c:chartSpace>"#,
        ),
        DECLARATION, title, untitled, plot, axes, legend, blanks, DATA_REL_ID, extension
    )
}

/// Super's extension, which keeps what the part's own elements cannot hold.
fn extension(chart: &Chart) -> String {
    match serde_json::to_string(&FileSpec::of(chart)) {
        Ok(json) => format!(
            r#"<c:extLst><c:ext uri="{SUPER_EXT_URI}" xmlns:s="{SUPER_EXT_NS}"><s:spec>{}</s:spec></c:ext></c:extLst>"#,
            esc(&json)
        ),
        Err(e) => {
            log::warn!("a chart part goes without EasyWriter's extension: {e}");
            String::new()
        }
    }
}

fn title(text: Option<&str>) -> String {
    text.map_or_else(String::new, |text| {
        format!(
            concat!(
                "<c:title><c:tx><c:rich><a:bodyPr/><a:lstStyle/><a:p><a:r><a:t>{}</a:t></a:r></a:p></c:rich></c:tx>",
                r#"<c:overlay val="0"/></c:title>"#,
            ),
            esc(text)
        )
    })
}

fn plot(table: &Table<'_>) -> String {
    let chart = table.chart;
    let ExcelPlot {
        element,
        bar_dir,
        grouping,
        vary_colors,
        style,
        ..
    } = chart.kind.excel_plot();
    let val = |name: &str, v: Option<&str>| {
        v.map_or_else(String::new, |v| format!(r#"<c:{name} val="{v}"/>"#))
    };
    let style = match chart.kind {
        Kind::Radar => val("radarStyle", style),
        _ => val("scatterStyle", style),
    };
    let labels = match chart.labels {
        Labels::Hidden => "",
        Labels::Values => concat!(
            r#"<c:dLbls><c:showLegendKey val="0"/><c:showVal val="1"/><c:showCatName val="0"/>"#,
            r#"<c:showSerName val="0"/><c:showPercent val="0"/><c:showBubbleSize val="0"/></c:dLbls>"#,
        ),
    };
    let tail = match chart.kind {
        Kind::Column(_) | Kind::Bar(_) => {
            let stacked = matches!(grouping, Some("stacked" | "percentStacked"));
            let overlap = if stacked { 100 } else { -27 };
            format!(r#"<c:gapWidth val="219"/><c:overlap val="{overlap}"/>"#)
        }
        Kind::Line(Markers::Shown) => r#"<c:marker val="1"/>"#.to_string(),
        Kind::Pie => r#"<c:firstSliceAng val="0"/>"#.to_string(),
        Kind::Doughnut => r#"<c:firstSliceAng val="0"/><c:holeSize val="60"/>"#.to_string(),
        Kind::Line(Markers::Hidden) | Kind::Area(_) | Kind::Scatter | Kind::Radar => String::new(),
    };
    let ids = if chart.kind.has_axes() {
        format!(r#"<c:axId val="{FIRST_AXIS}"/><c:axId val="{VALUE_AXIS}"/>"#)
    } else {
        String::new()
    };
    format!(
        r#"<c:{element}>{}{style}{}<c:varyColors val="{}"/>{}{labels}{tail}{ids}</c:{element}>"#,
        val("barDir", bar_dir),
        val("grouping", grouping),
        u8::from(vary_colors),
        all_series(table)
    )
}

fn all_series(table: &Table<'_>) -> String {
    let chart = table.chart;
    let scatter = chart.kind == Kind::Scatter;
    let before = match chart.kind {
        Kind::Column(_) | Kind::Bar(_) => r#"<c:invertIfNegative val="0"/>"#,
        Kind::Line(Markers::Hidden) => r#"<c:marker><c:symbol val="none"/></c:marker>"#,
        // Without it Office joins a scatter's points with lines.
        Kind::Scatter => r#"<c:spPr><a:ln w="19050"><a:noFill/></a:ln></c:spPr>"#,
        _ => "",
    };
    let after = match chart.kind {
        Kind::Line(_) | Kind::Scatter => r#"<c:smooth val="0"/>"#,
        _ => "",
    };
    let (first, second) = if scatter {
        ("xVal", "yVal")
    } else {
        ("cat", "val")
    };
    // Every series repeats the one first column.
    let first = if table.rows == 0 {
        String::new()
    } else {
        format!("<c:{first}>{}</c:{first}>", table.first_column())
    };
    chart
        .series
        .iter()
        .zip(indices(&chart.series))
        .enumerate()
        .map(|(i, (series, idx))| {
            let name = str_ref(
                &format!("Sheet1!${}$1", letters(i + 1)),
                std::slice::from_ref(&series.name),
            );
            let values = if table.rows == 0 {
                String::new()
            } else {
                let values = num_ref(&table.range(i + 1), table.value_code, &series.values);
                format!("<c:{second}>{values}</c:{second}>")
            };
            format!(
                r#"<c:ser><c:idx val="{idx}"/><c:order val="{i}"/><c:tx>{name}</c:tx>{before}{first}{values}{after}</c:ser>"#
            )
        })
        .collect()
}

/// Each series' `c:idx`, the palette colour Office gives it: the colour it holds, or its place, when those differ over the chart
/// and an `xsd:unsignedInt` holds them, else the places.
fn indices(series: &[Series]) -> Vec<usize> {
    let worn: Vec<usize> = series
        .iter()
        .enumerate()
        .map(|(i, s)| s.color.unwrap_or(i))
        .collect();
    let distinct: HashSet<usize> = worn.iter().copied().collect();
    if distinct.len() == worn.len() && worn.iter().all(|n| u32::try_from(*n).is_ok()) {
        worn
    } else {
        (0..series.len()).collect()
    }
}

fn str_ref(range: &str, texts: &[String]) -> String {
    let points = points(texts, |t| (!t.is_empty()).then(|| esc(t)));
    format!("<c:strRef><c:f>{range}</c:f><c:strCache>{points}</c:strCache></c:strRef>")
}

fn num_ref(range: &str, code: Option<&str>, values: &[Option<f64>]) -> String {
    let code = esc(code.unwrap_or("General"));
    let points = points(values, |v| v.map(|v| v.to_string()));
    format!(
        "<c:numRef><c:f>{range}</c:f><c:numCache><c:formatCode>{code}</c:formatCode>{points}</c:numCache></c:numRef>"
    )
}

/// A cache's points: a blank is counted and has no `c:pt`.
fn points<T>(items: &[T], text: impl Fn(&T) -> Option<String>) -> String {
    let mut out = format!(r#"<c:ptCount val="{}"/>"#, items.len());
    for (k, item) in items.iter().enumerate() {
        if let Some(v) = text(item) {
            out.push_str(&format!(r#"<c:pt idx="{k}"><c:v>{v}</c:v></c:pt>"#));
        }
    }
    out
}

fn axes(table: &Table<'_>) -> String {
    let chart = table.chart;
    if !chart.kind.has_axes() {
        return String::new();
    }
    let percent = chart.kind.excel_plot().grouping == Some("percentStacked");
    let (first_pos, value_pos) = if chart.kind.values_across() {
        ("l", "b")
    } else {
        ("b", "l")
    };
    let first_tag = if chart.kind == Kind::Scatter {
        "valAx"
    } else {
        "catAx"
    };
    let first = AxisXml {
        tag: first_tag,
        id: FIRST_AXIS,
        cross: VALUE_AXIS,
        pos: first_pos,
        axis: &chart.axes.category,
        grid: chart.gridlines.category,
        linked: table.x_code,
    };
    let value = AxisXml {
        tag: "valAx",
        id: VALUE_AXIS,
        cross: FIRST_AXIS,
        pos: value_pos,
        axis: &chart.axes.value,
        grid: chart.gridlines.value,
        linked: if percent {
            Some("0%")
        } else {
            table.value_code
        },
    };
    first.xml() + &value.xml()
}

/// One axis element.
struct AxisXml<'a> {
    tag: &'static str,
    id: u32,
    /// The other axis.
    cross: u32,
    pos: &'static str,
    axis: &'a Axis,
    grid: Grid,
    /// The number format the axis shows when none is chosen.
    linked: Option<&'a str>,
}

impl AxisXml<'_> {
    fn xml(&self) -> String {
        let AxisXml {
            tag,
            id,
            cross,
            pos,
            axis,
            grid,
            linked,
        } = self;
        let major = if grid.major {
            "<c:majorGridlines/>"
        } else {
            ""
        };
        let minor = if grid.minor {
            "<c:minorGridlines/>"
        } else {
            ""
        };
        let chosen = axis.format.as_deref().filter(|f| !f.trim().is_empty());
        let format = chosen
            .map(|code| (code, 0))
            .or(linked.map(|code| (code, 1)))
            .map_or_else(String::new, |(code, linked)| {
                format!(
                    r#"<c:numFmt formatCode="{}" sourceLinked="{linked}"/>"#,
                    esc(code)
                )
            });
        let tail = if *tag == "catAx" {
            r#"<c:auto val="1"/><c:lblAlgn val="ctr"/><c:lblOffset val="100"/><c:noMultiLvlLbl val="0"/>"#
        } else {
            r#"<c:crossBetween val="between"/>"#
        };
        format!(
            concat!(
                r#"<c:{tag}><c:axId val="{id}"/><c:scaling><c:orientation val="minMax"/></c:scaling>"#,
                r#"<c:delete val="{deleted}"/><c:axPos val="{pos}"/>{major}{minor}{title}{format}"#,
                r#"<c:majorTickMark val="none"/><c:minorTickMark val="none"/><c:tickLblPos val="nextTo"/>"#,
                r#"<c:crossAx val="{cross}"/><c:crosses val="autoZero"/>{tail}</c:{tag}>"#,
            ),
            tag = tag,
            id = id,
            deleted = u8::from(!axis.shown),
            pos = pos,
            major = major,
            minor = minor,
            title = title(axis.title.as_deref()),
            format = format,
            cross = cross,
            tail = tail,
        )
    }
}

/// The workbook's parts in the order they are zipped: one sheet, "Sheet1", with the names in row 1 from B1, the first column from
/// A2 and each series below its name, and a styles part when a number format is held.
fn workbook_parts(table: &Table<'_>) -> Vec<(String, Vec<u8>)> {
    let codes = table.codes();
    let styled = !codes.is_empty();
    let style_type = if styled {
        r#"<Override PartName="/xl/styles.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.styles+xml"/>"#
    } else {
        ""
    };
    let style_rel = if styled {
        r#"<Relationship Id="rId2" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/styles" Target="styles.xml"/>"#
    } else {
        ""
    };
    let mut parts = vec![
        (
            "[Content_Types].xml",
            format!(
                concat!(
                    r#"<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types">"#,
                    r#"<Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/>"#,
                    r#"<Default Extension="xml" ContentType="application/xml"/>"#,
                    r#"<Override PartName="/xl/workbook.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.sheet.main+xml"/>"#,
                    r#"<Override PartName="/xl/worksheets/sheet1.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml"/>"#,
                    "{}</Types>",
                ),
                style_type
            ),
        ),
        (
            "_rels/.rels",
            concat!(
                r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">"#,
                r#"<Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="xl/workbook.xml"/>"#,
                "</Relationships>",
            )
            .to_string(),
        ),
        (
            "xl/workbook.xml",
            concat!(
                r#"<workbook xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" "#,
                r#"xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships">"#,
                r#"<sheets><sheet name="Sheet1" sheetId="1" r:id="rId1"/></sheets></workbook>"#,
            )
            .to_string(),
        ),
        (
            "xl/_rels/workbook.xml.rels",
            format!(
                concat!(
                    r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">"#,
                    r#"<Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/worksheet" Target="worksheets/sheet1.xml"/>"#,
                    "{}</Relationships>",
                ),
                style_rel
            ),
        ),
        ("xl/worksheets/sheet1.xml", sheet(table)),
    ];
    if styled {
        parts.push(("xl/styles.xml", styles(&codes)));
    }
    parts
        .into_iter()
        .map(|(name, xml)| (name.to_string(), format!("{DECLARATION}{xml}").into_bytes()))
        .collect()
}

fn sheet(table: &Table<'_>) -> String {
    let chart = table.chart;
    let codes = table.codes();
    let style = |code: Option<&str>| {
        code.and_then(|code| codes.iter().position(|c| *c == code))
            .map_or_else(String::new, |j| format!(r#" s="{}""#, j + 1))
    };
    let (x_style, value_style) = (style(table.x_code), style(table.value_code));
    let columns: Vec<String> = (0..=chart.series.len()).map(letters).collect();
    let mut out = String::from(
        r#"<worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><sheetData><row r="1">"#,
    );
    for (column, series) in columns.iter().skip(1).zip(&chart.series) {
        out.push_str(&text_cell(column, 1, &series.name));
    }
    out.push_str("</row>");
    for k in 0..table.rows {
        let row = k + 2;
        out.push_str(&format!(r#"<row r="{row}">"#));
        match table.x {
            Some(x) => out.push_str(&number_cell("A", row, &x_style, x.get(k))),
            None => {
                let label = chart.categories.get(k).map_or("", String::as_str);
                out.push_str(&text_cell("A", row, label));
            }
        }
        for (column, series) in columns.iter().skip(1).zip(&chart.series) {
            out.push_str(&number_cell(
                column,
                row,
                &value_style,
                series.values.get(k),
            ));
        }
        out.push_str("</row>");
    }
    out.push_str("</sheetData></worksheet>");
    out
}

/// A cell that holds `text`, or no cell for a blank.
fn text_cell(column: &str, row: usize, text: &str) -> String {
    if text.is_empty() {
        return String::new();
    }
    format!(
        r#"<c r="{column}{row}" t="inlineStr"><is><t>{}</t></is></c>"#,
        esc(text)
    )
}

/// A cell that holds a number in `style`, or no cell for a blank.
fn number_cell(column: &str, row: usize, style: &str, value: Option<&Option<f64>>) -> String {
    value.copied().flatten().map_or_else(String::new, |v| {
        format!(r#"<c r="{column}{row}"{style}><v>{v}</v></c>"#)
    })
}

/// The styles part: the default cell style, then one for each of `codes`.
fn styles(codes: &[&str]) -> String {
    let formats: String = codes
        .iter()
        .enumerate()
        .map(|(j, code)| {
            format!(
                r#"<numFmt numFmtId="{}" formatCode="{}"/>"#,
                FIRST_FORMAT_ID + j,
                esc(code)
            )
        })
        .collect();
    let cells: String = (0..codes.len())
        .map(|j| {
            format!(
                r#"<xf numFmtId="{}" fontId="0" fillId="0" borderId="0" xfId="0" applyNumberFormat="1"/>"#,
                FIRST_FORMAT_ID + j
            )
        })
        .collect();
    format!(
        concat!(
            r#"<styleSheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main">"#,
            r#"<numFmts count="{}">{}</numFmts>"#,
            r#"<fonts count="1"><font><sz val="11"/><name val="Calibri"/></font></fonts>"#,
            r#"<fills count="2"><fill><patternFill patternType="none"/></fill><fill><patternFill patternType="gray125"/></fill></fills>"#,
            r#"<borders count="1"><border><left/><right/><top/><bottom/><diagonal/></border></borders>"#,
            r#"<cellStyleXfs count="1"><xf numFmtId="0" fontId="0" fillId="0" borderId="0"/></cellStyleXfs>"#,
            r#"<cellXfs count="{}"><xf numFmtId="0" fontId="0" fillId="0" borderId="0" xfId="0"/>{}</cellXfs>"#,
            r#"<cellStyles count="1"><cellStyle name="Normal" xfId="0" builtinId="0"/></cellStyles></styleSheet>"#,
        ),
        codes.len(),
        formats,
        codes.len() + 1,
        cells
    )
}
