//! `chart_part`: a Super chart written as an Office chart part with its workbook, and read back by `chart_of_part` as the same
//! chart in normal form. The five parts under test/fixtures/charts are chart parts that PowerPoint and Word saved.

use std::collections::HashMap;
use std::io::{Cursor, Read};
use std::time::Instant;

use ew_doc::chart::{
    Axes, Axis, Blanks, Chart, Extra, Grid, Gridlines, Grouping, Kind, Labels, Legend, Markers,
    Palette, Series,
};
use ew_docx::drawingml::{
    ChartPart, DATA_REL_ID, El, Rel, Stays, WordChart, chart_of_part, chart_part, parse_ns, rel,
    zip_entries,
};

const CHART_NS: &str = "http://schemas.openxmlformats.org/drawingml/2006/chart";
const BOOK: &str = "Microsoft_Excel_Sheet1.xlsx";

fn read(xml: &str) -> WordChart {
    let space = parse_ns(xml.as_bytes(), &[]).expect("a chart part");
    let data = Rel {
        id: DATA_REL_ID.to_string(),
        kind: rel::PACKAGE.to_string(),
        target: format!("ppt/embeddings/{BOOK}"),
        external: false,
    };
    chart_of_part(&space, Some(&[data]))
}

/// The chart a part reads as, in normal form, with nothing left out.
fn converts(xml: &str) -> Chart {
    match read(xml) {
        WordChart::Converts { chart, left_out } => {
            assert!(left_out.is_empty(), "{left_out:?}");
            chart.normal()
        }
        other => panic!("stays: {other:?}"),
    }
}

fn back(part: &ChartPart) -> Chart {
    converts(&part.xml)
}

fn why_it_stays(xml: &str) -> Stays {
    match read(xml) {
        WordChart::Stays { why, .. } => why,
        other => panic!("converts: {other:?}"),
    }
}

/// The part without Super's extension.
fn stripped(xml: &str) -> String {
    let (before, rest) = xml.split_once("<c:extLst>").expect("the extension");
    let (_, after) = rest.split_once("</c:extLst>").expect("its end");
    format!("{before}{after}")
}

fn texts(of: &[&str]) -> Vec<String> {
    of.iter().map(|t| t.to_string()).collect()
}

fn series(name: &str, values: &[Option<f64>], color: Option<usize>) -> Series {
    Series {
        name: name.to_string(),
        values: values.to_vec(),
        x_values: None,
        color,
    }
}

/// A chart that sets every field of the model to something a new chart does not have.
fn full(kind: Kind) -> Chart {
    let scatter = kind == Kind::Scatter;
    Chart {
        kind,
        series: vec![
            series(
                "Desktop",
                &[Some(186.0), Some(305.5), None, Some(73.0)],
                None,
            ),
            series(
                "Mobile",
                &[Some(80.0), Some(-2.25), Some(120.0), Some(0.000_000_1)],
                Some(4),
            ),
            series("Tablet", &[None, None, Some(1.0), None], Some(2)),
        ],
        categories: if scatter {
            texts(&["5", "6.5", "", "8"])
        } else {
            texts(&["Jan", "Feb & Mar", "Q<2>", "Apr"])
        },
        title: Some("Visitors & \"views\"".to_string()),
        description: Some("By month".to_string()),
        legend: Legend::Right,
        axes: Axes {
            category: Axis {
                title: Some("Month".to_string()),
                shown: false,
                format: Some("0.0".to_string()),
                source_format: scatter.then(|| "0.00".to_string()),
            },
            value: Axis {
                title: Some("Visits".to_string()),
                shown: true,
                format: Some("#,##0".to_string()),
                source_format: Some("0.000".to_string()),
            },
        },
        gridlines: Gridlines {
            category: Grid {
                major: true,
                minor: false,
            },
            value: Grid {
                major: false,
                minor: true,
            },
        },
        labels: Labels::Values,
        palette: Palette::Monochrome(2),
        blanks: Blanks::Span,
        hidden_cells: false,
        extras: vec![Extra {
            name: "Glow".to_string(),
        }],
    }
}

/// A zip's entries in its order.
fn entries(zipped: &[u8]) -> Vec<(String, Vec<u8>)> {
    let mut zip = zip::ZipArchive::new(Cursor::new(zipped)).expect("a zip");
    (0..zip.len())
        .map(|i| {
            let mut file = zip.by_index(i).expect("an entry");
            let mut bytes = Vec::new();
            file.read_to_end(&mut bytes).expect("its bytes");
            (file.name().to_string(), bytes)
        })
        .collect()
}

fn text_of(entries: &[(String, Vec<u8>)], name: &str) -> Option<String> {
    let (_, bytes) = entries.iter().find(|(n, _)| n == name)?;
    Some(String::from_utf8(bytes.clone()).expect("UTF-8"))
}

fn sheet_of(part: &ChartPart) -> String {
    text_of(&entries(&part.workbook), "xl/worksheets/sheet1.xml").expect("the sheet")
}

/// The sheet's cells by reference, as text.
fn cells(sheet: &str) -> HashMap<String, String> {
    let root = parse_ns(sheet.as_bytes(), &[]).expect("the sheet");
    let mut found = Vec::new();
    all(&root, "c", &mut found);
    found
        .into_iter()
        .map(|c| (c.attr("r").expect("a reference").to_string(), c.deep_text()))
        .collect()
}

/// Every element under `el` with the local name `name`.
fn all<'a>(el: &'a El, name: &str, out: &mut Vec<&'a El>) {
    for child in el.els() {
        if child.local() == name {
            out.push(child);
        }
        all(child, name, out);
    }
}

/// The cells a reference to one column names, in order: `Sheet1!$B$2:$B$5` or `Sheet1!$B$1`.
fn cells_named(reference: &str) -> Vec<String> {
    let cells = reference
        .strip_prefix("Sheet1!$")
        .expect("a cell of Sheet1");
    let (first, last) = cells.split_once(":$").unwrap_or((cells, cells));
    let (column, from) = first.split_once('$').expect("a column and a row");
    let (last_column, to) = last.split_once('$').expect("a column and a row");
    assert_eq!(column, last_column, "one column");
    let row = |r: &str| -> usize { r.parse().expect("a row") };
    (row(from)..=row(to))
        .map(|r| format!("{column}{r}"))
        .collect()
}

#[test]
fn every_kind_comes_back_equal() {
    for kind in Kind::ALL {
        let chart = full(kind);
        assert_eq!(back(&chart_part(&chart)), chart.normal(), "{kind:?}");
    }
}

#[test]
fn the_workbook_holds_what_each_reference_names() {
    let mut charts: Vec<Chart> = Kind::ALL.into_iter().map(full).collect();
    charts.push(Chart {
        categories: texts(&["a", "b", "c"]),
        ..full(Kind::Scatter)
    });
    for chart in charts {
        let kind = chart.kind;
        let part = chart_part(&chart);
        let again = chart_part(&chart);
        assert_eq!(part.xml, again.xml, "{kind:?}");
        assert_eq!(part.workbook, again.workbook, "{kind:?}");

        let names: Vec<String> = entries(&part.workbook).into_iter().map(|e| e.0).collect();
        assert_eq!(
            names,
            [
                "[Content_Types].xml",
                "_rels/.rels",
                "xl/workbook.xml",
                "xl/_rels/workbook.xml.rels",
                "xl/worksheets/sheet1.xml",
                "xl/styles.xml",
            ]
        );

        let mut zip = zip::ZipArchive::new(Cursor::new(&part.workbook)).expect("a zip");
        for i in 0..zip.len() {
            let time = zip.by_index(i).expect("an entry").last_modified();
            let time = time.expect("a time").to_string();
            assert_eq!(time, "1980-01-01 00:00:00", "{kind:?}");
        }

        let sheet = cells(&sheet_of(&part));
        let space = parse_ns(part.xml.as_bytes(), &[]).expect("the part");
        let mut refs = Vec::new();
        all(&space, "strRef", &mut refs);
        all(&space, "numRef", &mut refs);
        assert_eq!(refs.len(), 9, "{kind:?}: a name, a first column and values");
        let mut met = std::collections::HashSet::new();
        for r in refs {
            let mut children = r.els();
            let reference = children.next().expect("c:f").text();
            let cache = children.next().expect("the cache");
            let named = cells_named(&reference);
            let count = cache.child("c:ptCount").and_then(|c| c.attr("val"));
            assert_eq!(count, Some(named.len().to_string().as_str()), "{reference}");
            let points: HashMap<usize, String> = cache
                .children("c:pt")
                .map(|p| {
                    let at = p.attr("idx").expect("a place").parse().expect("a number");
                    (at, p.child("c:v").expect("a value").text())
                })
                .collect();
            for (k, cell) in named.into_iter().enumerate() {
                assert_eq!(sheet.get(&cell), points.get(&k), "{kind:?}: {cell}");
                met.insert(cell);
            }
        }
        assert!(
            sheet.keys().all(|cell| met.contains(cell)),
            "{kind:?}: a cell that no reference names"
        );
    }
}

#[test]
fn blank_and_padded_text_comes_back() {
    let chart = Chart {
        categories: texts(&[" Jan ", "a  b", "   ", ""]),
        series: vec![
            series("", &[Some(1.0), Some(2.0), None, None], None),
            series(" Mobile ", &[Some(3.0), None, Some(4.0), None], None),
        ],
        title: Some("  ".to_string()),
        ..Chart::default()
    };
    let part = chart_part(&chart);
    let read = back(&part);
    assert_eq!(read, chart.normal());
    assert_eq!(read.categories, ["Jan", "a  b", "", ""]);
    let names: Vec<&str> = read.series.iter().map(|s| s.name.as_str()).collect();
    assert_eq!(names, ["", "Mobile"]);
    assert_eq!(read.title, None);
    assert!(
        part.xml.contains(
            r#"<c:f>Sheet1!$B$1</c:f><c:strCache><c:ptCount val="1"/></c:strCache></c:strRef></c:tx>"#
        ),
        "{}",
        part.xml
    );
    let sheet = sheet_of(&part);
    let held = cells(&sheet);
    for blank in ["B1", "A4", "A5"] {
        assert!(!held.contains_key(blank), "{blank}: {sheet}");
    }
    assert!(sheet.contains(r#"<row r="5"></row>"#), "{sheet}");
    assert!(!sheet.contains("xml:space") && !part.xml.contains("xml:space"));
}

#[test]
fn a_styles_part_is_written_only_for_a_held_format() {
    let styles = |chart: &Chart| {
        let book = entries(&chart_part(chart).workbook);
        let types = text_of(&book, "[Content_Types].xml").expect("the types");
        let styles = text_of(&book, "xl/styles.xml");
        assert_eq!(types.contains("/xl/styles.xml"), styles.is_some());
        styles
    };
    let with = |x_code: Option<&str>, value_code: Option<&str>| {
        let mut chart = full(Kind::Scatter);
        chart.axes.category.source_format = x_code.map(str::to_string);
        chart.axes.value.source_format = value_code.map(str::to_string);
        chart
    };
    assert_eq!(styles(&with(None, None)), None);
    assert_eq!(styles(&with(Some("General"), Some("general"))), None);

    let two = with(Some("m/d/yyyy"), Some("#,##0"));
    let text = styles(&two).expect("a styles part");
    assert!(
        text.contains(concat!(
            r##"<numFmts count="2"><numFmt numFmtId="164" formatCode="#,##0"/>"##,
            r#"<numFmt numFmtId="165" formatCode="m/d/yyyy"/></numFmts>"#
        )),
        "{text}"
    );
    assert!(text.contains(r#"<cellXfs count="3">"#), "{text}");
    let sheet = sheet_of(&chart_part(&two));
    assert!(sheet.contains(r#"<c r="A2" s="2"><v>5</v></c>"#), "{sheet}");
    assert!(
        sheet.contains(r#"<c r="B2" s="1"><v>186</v></c>"#),
        "{sheet}"
    );

    let text = styles(&with(Some("0.0"), Some("0.0"))).expect("a styles part");
    assert!(text.contains(r#"<numFmts count="1">"#), "{text}");
    let sheet = sheet_of(&chart_part(&with(Some("0.0"), Some("0.0"))));
    assert!(sheet.contains(r#"<c r="A2" s="1">"#), "{sheet}");

    let mut percent = full(Kind::Column(Grouping::Percent));
    percent.axes.value.format = None;
    let part = chart_part(&percent);
    assert!(
        part.xml
            .contains(r#"<c:numFmt formatCode="0%" sourceLinked="1"/>"#),
        "{}",
        part.xml
    );
    assert_eq!(back(&part), percent.normal());
}

#[test]
fn a_scatters_first_column_comes_back() {
    let scatter = |categories: &[&str]| {
        let values: Vec<Option<f64>> = (0..categories.len()).map(|i| Some(i as f64)).collect();
        Chart {
            kind: Kind::Scatter,
            categories: texts(categories),
            series: vec![series("A", &values, None), series("B", &values, None)],
            ..Chart::default()
        }
    };
    for (categories, form) in [
        (&["5", "6", "", "8"][..], "<c:xVal><c:numRef>"),
        (&["a", "b", "c"], "<c:xVal><c:strRef>"),
        (&["5", "n/a", "7"], "<c:xVal><c:strRef>"),
        (&["", "", ""], "<c:xVal><c:strRef>"),
    ] {
        let chart = scatter(categories);
        let part = chart_part(&chart);
        assert_eq!(part.xml.matches(form).count(), 2, "{categories:?}");
        let read = back(&part);
        assert_eq!(read, chart.normal());
        assert_eq!(read.categories, categories);
    }

    let mut bare = scatter(&["5", "6"]);
    bare.series.clear();
    bare.axes.category.source_format = Some("0.0".to_string());
    let part = chart_part(&bare);
    let sheet = sheet_of(&part);
    for (cell, text) in [("A2", "5"), ("A3", "6")] {
        let want = format!(r#"<c r="{cell}" t="inlineStr"><is><t>{text}</t></is></c>"#);
        assert!(sheet.contains(&want), "{sheet}");
    }
    assert_eq!(text_of(&entries(&part.workbook), "xl/styles.xml"), None);
    let read = back(&part);
    assert!(read.series.is_empty() && read.categories.is_empty());
}

#[test]
fn a_chart_at_the_caps_comes_back() {
    for (columns, rows) in [(25, 4_000), (255, 392)] {
        let values: Vec<Option<f64>> = (0..rows).map(|row| Some(row as f64 + 0.5)).collect();
        let chart = Chart {
            categories: (0..rows).map(|row| format!("Row {row}")).collect(),
            series: (0..columns)
                .map(|i| series(&format!("S {i}"), &values, None))
                .collect(),
            ..Chart::default()
        };
        let start = Instant::now();
        let part = chart_part(&chart);
        let written = start.elapsed();
        let sheet = sheet_of(&part);
        println!(
            "{columns} series of {rows} rows: written in {written:?}, part {} bytes, sheet {} bytes, workbook {} bytes",
            part.xml.len(),
            sheet.len(),
            part.workbook.len()
        );
        assert!(back(&part) == chart.normal(), "{columns} series");
        if columns == 255 {
            assert!(part.xml.contains("<c:f>Sheet1!$IV$2:$IV$393</c:f>"));
            assert!(sheet.contains(r#"<c r="IV393"><v>391.5</v></c>"#));
        }
    }
}

#[test]
fn without_the_extension_the_part_still_says_what_it_can() {
    for kind in Kind::ALL {
        let mut want = full(kind).normal();
        want.description = None;
        want.palette = Palette::Theme;
        want.extras = Vec::new();
        if !kind.has_axes() {
            want.gridlines = Gridlines::default();
            want.axes = Axes {
                category: Axis::default(),
                value: Axis {
                    source_format: want.axes.value.source_format.take(),
                    ..Axis::default()
                },
            };
        }
        assert_eq!(want.series[1].color, Some(4));
        let part = chart_part(&full(kind));
        assert!(
            ["0", "4", "2"].iter().all(|idx| part
                .xml
                .contains(&format!(r#"<c:ser><c:idx val="{idx}"/>"#))),
            "{kind:?}"
        );
        assert_eq!(converts(&stripped(&part.xml)), want, "{kind:?}");
    }
}

#[test]
fn a_chart_with_no_number_comes_back() {
    for kind in Kind::ALL {
        let mut blank = full(kind);
        for s in &mut blank.series {
            s.values.fill(None);
        }
        let mut empty = full(kind);
        empty.series.clear();
        empty.categories.clear();
        empty.axes.category.source_format = None;
        empty.axes.value.source_format = None;
        for chart in [blank, empty] {
            let part = chart_part(&chart);
            assert_eq!(back(&part), chart.normal(), "{kind:?}");
            assert_eq!(
                why_it_stays(&stripped(&part.xml)),
                Stays::NoNumbers,
                "{kind:?}"
            );
        }
    }

    // Office writes a line plot's own marker: on, the plot reads as Line with markers, which the extension does not fit.
    let line = Chart {
        kind: Kind::Line(Markers::Hidden),
        ..Chart::default()
    };
    let marked = |val: &str| {
        chart_part(&line)
            .xml
            .replacen("<c:axId", &format!(r#"<c:marker val="{val}"/><c:axId"#), 1)
    };
    assert_eq!(why_it_stays(&marked("1")), Stays::NoNumbers);
    assert_eq!(converts(&marked("0")), line.normal());
}

#[test]
fn an_extension_that_does_not_fit_is_ignored() {
    let xml = chart_part(&full(Kind::Column(Grouping::Standard))).xml;
    let (before, rest) = xml.split_once("<s:spec>").expect("the extension");
    let (spec, after) = rest.split_once("</s:spec>").expect("its end");
    let with = |spec: &str| converts(&format!("{before}<s:spec>{spec}</s:spec>{after}"));
    assert_eq!(
        with(spec).palette,
        Palette::Monochrome(2),
        "it fits as it is"
    );

    let other_kind = spec.replacen("column", "bar", 1);
    let one_colour_less = spec.replacen("[null,4,2]", "[null,4]", 1);
    assert!(other_kind != spec && one_colour_less != spec);
    let long = format!("{spec}{}", " ".repeat(65_537));
    for bad in [other_kind.as_str(), &one_colour_less, "not JSON", &long] {
        let chart = with(bad);
        assert_eq!(chart.palette, Palette::Theme);
        assert_eq!(chart.description, None);
    }
}

/// The chart of the files Office was asked with: two series over four months, a blank in the first.
fn visitors() -> Chart {
    Chart {
        categories: texts(&["Jan", "Feb", "Mar", "Apr"]),
        series: vec![
            series(
                "Desktop",
                &[Some(186.0), Some(305.0), None, Some(73.0)],
                None,
            ),
            series(
                "Mobile",
                &[Some(80.0), Some(200.0), Some(120.0), Some(190.0)],
                None,
            ),
        ],
        description: Some("Visitors by month".to_string()),
        palette: Palette::Monochrome(2),
        ..Chart::default()
    }
}

fn visitors_with_a_format() -> Chart {
    let mut chart = visitors();
    chart.axes.value.source_format = Some("#,##0".to_string());
    chart
}

fn visitors_scatter() -> Chart {
    Chart {
        kind: Kind::Scatter,
        categories: texts(&["5", "6", "", "8"]),
        ..visitors()
    }
}

fn visitors_text_scatter() -> Chart {
    Chart {
        kind: Kind::Scatter,
        categories: texts(&["a", "b", "c"]),
        series: vec![
            series("Desktop", &[Some(186.0), Some(305.0), Some(73.0)], None),
            series("Mobile", &[Some(80.0), Some(200.0), Some(190.0)], None),
        ],
        ..visitors()
    }
}

fn visitors_blank() -> Chart {
    let mut chart = visitors();
    for s in &mut chart.series {
        s.values.fill(None);
    }
    chart
}

#[test]
#[cfg_attr(
    not(feature = "super-fixtures"),
    ignore = "test/fixtures/charts stays in Super"
)]
fn what_office_saved_reads_as_super_wrote_it() {
    let mut edited = visitors();
    edited.series[0].values[0] = Some(42.0);
    for (file, want) in [
        ("column-powerpoint-edited", edited),
        ("column-word", visitors_with_a_format()),
        ("scatter-powerpoint", visitors_scatter()),
        ("scatter-text-powerpoint", visitors_text_scatter()),
        ("blank-powerpoint", visitors_blank()),
    ] {
        let path = format!(
            "{}/../../../test/fixtures/charts/{file}.xml",
            env!("CARGO_MANIFEST_DIR")
        );
        let xml = std::fs::read_to_string(path).expect("the fixture");
        assert_eq!(converts(&xml), want.normal(), "{file}");
    }
}

fn basic_deck() -> Vec<(String, Vec<u8>)> {
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../../test/fixtures/slides/basic.pptx"
    );
    let bytes = std::fs::read(path).expect("the deck");
    entries(&bytes)
}

/// `types` with a chart part and the workbook's extension.
fn with_chart_types(types: &str, chart: &str) -> String {
    types
        .replace(
            "</Types>",
            &format!(
                r#"<Override PartName="{chart}" ContentType="application/vnd.openxmlformats-officedocument.drawingml.chart+xml"/></Types>"#
            ),
        )
        .replacen(
            "<Override ",
            r#"<Default Extension="xlsx" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.sheet"/><Override "#,
            1,
        )
}

/// A chart part, its relationship to its workbook, and the workbook, under `root` (`ppt` or `word`).
fn chart_files(root: &str, part: &ChartPart) -> [(String, Vec<u8>); 3] {
    let rels = format!(
        concat!(
            "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n",
            r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">"#,
            r#"<Relationship Id="{}" Type="{}" Target="../embeddings/{}"/></Relationships>"#,
        ),
        DATA_REL_ID,
        rel::PACKAGE,
        BOOK
    );
    [
        (
            format!("{root}/charts/chart1.xml"),
            part.xml.clone().into_bytes(),
        ),
        (
            format!("{root}/charts/_rels/chart1.xml.rels"),
            rels.into_bytes(),
        ),
        (format!("{root}/embeddings/{BOOK}"), part.workbook.clone()),
    ]
}

/// basic.pptx with one chart on slide 1.
fn deck(part: &ChartPart) -> Vec<(String, Vec<u8>)> {
    let frame = format!(
        concat!(
            r#"<p:graphicFrame><p:nvGraphicFramePr><p:cNvPr id="100" name="Chart 1"/><p:cNvGraphicFramePr/><p:nvPr/></p:nvGraphicFramePr>"#,
            r#"<p:xfrm><a:off x="508000" y="1270000"/><a:ext cx="6096000" cy="3429000"/></p:xfrm>"#,
            r#"<a:graphic><a:graphicData uri="{ns}"><c:chart xmlns:c="{ns}" r:id="rIdChart"/></a:graphicData></a:graphic></p:graphicFrame>"#,
        ),
        ns = CHART_NS
    );
    let relationship = format!(
        r#"<Relationship Id="rIdChart" Type="{}" Target="../charts/chart1.xml"/></Relationships>"#,
        rel::CHART
    );
    let mut parts = basic_deck();
    for (name, bytes) in &mut parts {
        let edit: &dyn Fn(&str) -> String = match name.as_str() {
            "[Content_Types].xml" => &|t| with_chart_types(t, "/ppt/charts/chart1.xml"),
            "ppt/slides/slide1.xml" => {
                &|t| t.replace("</p:spTree>", &format!("{frame}</p:spTree>"))
            }
            "ppt/slides/_rels/slide1.xml.rels" => &|t| t.replace("</Relationships>", &relationship),
            _ => continue,
        };
        *bytes = edit(std::str::from_utf8(bytes).expect("UTF-8")).into_bytes();
    }
    parts.extend(chart_files("ppt", part));
    parts
}

/// A document of one paragraph with one inline chart, and basic.pptx's theme.
fn document(part: &ChartPart) -> Vec<(String, Vec<u8>)> {
    const DECLARATION: &str = "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n";
    let (_, theme) = basic_deck()
        .into_iter()
        .find(|(name, _)| name == "ppt/theme/theme1.xml")
        .expect("the deck's theme");
    let types = with_chart_types(
        concat!(
            r#"<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types">"#,
            r#"<Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/>"#,
            r#"<Default Extension="xml" ContentType="application/xml"/>"#,
            r#"<Override PartName="/word/document.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml"/>"#,
            r#"<Override PartName="/word/theme/theme1.xml" ContentType="application/vnd.openxmlformats-officedocument.theme+xml"/></Types>"#,
        ),
        "/word/charts/chart1.xml",
    );
    let body = format!(
        concat!(
            r#"<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main" "#,
            r#"xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships" "#,
            r#"xmlns:wp="http://schemas.openxmlformats.org/drawingml/2006/wordprocessingDrawing"><w:body>"#,
            r#"<w:p><w:r><w:drawing><wp:inline distT="0" distB="0" distL="0" distR="0"><wp:extent cx="5486400" cy="3200400"/>"#,
            r#"<wp:docPr id="1" name="Chart 1"/><wp:cNvGraphicFramePr/>"#,
            r#"<a:graphic xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main"><a:graphicData uri="{ns}">"#,
            r#"<c:chart xmlns:c="{ns}" r:id="rIdChart"/></a:graphicData></a:graphic></wp:inline></w:drawing></w:r></w:p>"#,
            r#"<w:sectPr><w:pgSz w:w="12240" w:h="15840"/><w:pgMar w:top="1440" w:right="1440" w:bottom="1440" w:left="1440" "#,
            r#"w:header="720" w:footer="720" w:gutter="0"/></w:sectPr></w:body></w:document>"#,
        ),
        ns = CHART_NS
    );
    let mut parts: Vec<(String, Vec<u8>)> = [
        ("[Content_Types].xml", types),
        (
            "_rels/.rels",
            concat!(
                r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" "#,
                r#"Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="word/document.xml"/></Relationships>"#,
            )
            .to_string(),
        ),
        ("word/document.xml", body),
        (
            "word/_rels/document.xml.rels",
            format!(
                concat!(
                    r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" "#,
                    r#"Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/theme" Target="theme/theme1.xml"/>"#,
                    r#"<Relationship Id="rIdChart" Type="{}" Target="charts/chart1.xml"/></Relationships>"#,
                ),
                rel::CHART
            ),
        ),
    ]
    .into_iter()
    .map(|(name, xml)| (name.to_string(), format!("{DECLARATION}{xml}").into_bytes()))
    .collect();
    parts.push(("word/theme/theme1.xml".to_string(), theme));
    parts.extend(chart_files("word", part));
    parts
}

/// Writes the files that Office is asked with into the folder `SUPER_CHART_PROBE_DIR` names, when it is set. The names are the
/// ones scripts/charts/ask.ps1 knows.
#[test]
#[cfg_attr(
    not(feature = "super-fixtures"),
    ignore = "test/fixtures/slides stays in Super"
)]
fn the_probes_files_are_written_through_chart_part() {
    type Holder = fn(&ChartPart) -> Vec<(String, Vec<u8>)>;
    let files: [(&str, Holder, Chart); 7] = [
        ("book-min.pptx", deck, visitors()),
        ("book-full.pptx", deck, visitors_with_a_format()),
        ("scatter.pptx", deck, visitors_scatter()),
        ("scatter-text.pptx", deck, visitors_text_scatter()),
        ("blank.pptx", deck, visitors_blank()),
        ("book-min.docx", document, visitors()),
        ("book-full.docx", document, visitors_with_a_format()),
    ];
    let folder = std::env::var_os("SUPER_CHART_PROBE_DIR").map(std::path::PathBuf::from);
    if let Some(folder) = &folder {
        std::fs::create_dir_all(folder).expect("the probe's folder");
    }
    for (name, holder, chart) in files {
        let part = chart_part(&chart);
        let bytes = zip_entries(&holder(&part)).expect("a zip");
        let held = entries(&bytes);
        let (root, owner) = if name.ends_with(".pptx") {
            ("ppt", "ppt/slides/_rels/slide1.xml.rels")
        } else {
            ("word", "word/_rels/document.xml.rels")
        };
        let types = text_of(&held, "[Content_Types].xml").expect("the types");
        assert!(types.contains(&format!(r#"PartName="/{root}/charts/chart1.xml""#)));
        assert!(types.contains(r#"Extension="xlsx""#), "{name}");
        let owner = text_of(&held, owner).expect("the owner's relationships");
        assert!(owner.contains("charts/chart1.xml"), "{name}");
        let rels = text_of(&held, &format!("{root}/charts/_rels/chart1.xml.rels"));
        assert!(rels.is_some_and(|r| r.contains(BOOK)), "{name}");
        let book = held
            .iter()
            .find(|(n, _)| *n == format!("{root}/embeddings/{BOOK}"));
        assert!(book.is_some_and(|(_, b)| *b == part.workbook), "{name}");
        let xml = text_of(&held, &format!("{root}/charts/chart1.xml")).expect("the chart part");
        assert_eq!(converts(&xml), chart.normal(), "{name}");
        if let Some(folder) = &folder {
            std::fs::write(folder.join(name), &bytes).expect("the file is written");
        }
    }
}
