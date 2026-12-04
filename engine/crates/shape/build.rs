//! Compiles the preset shape definitions (src/vendor/ooxml-presets, ECMA-376 Part 1 §20.1.10.56) into static tables, so
//! the crate reads no XML at run time. The file is vendored and fixed: a shape the tables cannot say is a build failure.
use std::fmt::Write as _;
use std::path::Path;

use quick_xml::XmlVersion;
use quick_xml::events::{BytesStart, Event};
use quick_xml::reader::Reader;

const XML: &str = "../../../src/vendor/ooxml-presets/presetShapeDefinitions.xml";

struct Node {
    name: String,
    attrs: Vec<(String, String)>,
    kids: Vec<Node>,
}

impl Node {
    fn of(e: &BytesStart) -> Node {
        let attrs = e
            .attributes()
            .map(|a| {
                let a = a.expect("a well-formed attribute");
                let key = String::from_utf8_lossy(a.key.local_name().as_ref()).into_owned();
                let value = a
                    .normalized_value(XmlVersion::Explicit1_0)
                    .expect("an attribute value")
                    .into_owned();
                (key, value)
            })
            .filter(|(k, _)| k != "xmlns")
            .collect();
        Node {
            name: String::from_utf8_lossy(e.local_name().as_ref()).into_owned(),
            attrs,
            kids: Vec::new(),
        }
    }

    fn attr(&self, name: &str) -> Option<&str> {
        self.attrs
            .iter()
            .find(|(k, _)| k == name)
            .map(|(_, v)| v.as_str())
    }

    fn need(&self, name: &str) -> &str {
        self.attr(name)
            .unwrap_or_else(|| panic!("<{}> without `{name}`", self.name))
    }

    fn child(&self, name: &str) -> Option<&Node> {
        self.kids.iter().find(|k| k.name == name)
    }
}

fn parse(xml: &str) -> Node {
    let mut reader = Reader::from_str(xml);
    let mut stack: Vec<Node> = vec![Node {
        name: String::new(),
        attrs: Vec::new(),
        kids: Vec::new(),
    }];
    loop {
        match reader.read_event().expect("well-formed XML") {
            Event::Start(e) => stack.push(Node::of(&e)),
            Event::Empty(e) => {
                let node = Node::of(&e);
                stack.last_mut().expect("an open element").kids.push(node);
            }
            Event::End(_) => {
                let node = stack.pop().expect("an open element");
                stack.last_mut().expect("a parent").kids.push(node);
            }
            Event::Eof => break,
            _ => {}
        }
    }
    let mut document = stack.pop().expect("the document");
    document.kids.pop().expect("a root element")
}

fn guides(out: &mut String, list: Option<&Node>) {
    out.push_str("&[");
    for gd in list.iter().flat_map(|l| &l.kids) {
        assert_eq!(gd.name, "gd", "a guide list holds guides");
        write!(
            out,
            "Guide {{ name: {:?}, fmla: {:?} }},",
            gd.need("name"),
            gd.need("fmla")
        )
        .expect("writes to a string");
    }
    out.push(']');
}

fn pt(p: &Node) -> String {
    assert_eq!(p.name, "pt", "a path point");
    format!("Pt {{ x: {:?}, y: {:?} }}", p.need("x"), p.need("y"))
}

fn pts(cmd: &Node, n: usize) -> String {
    assert_eq!(cmd.kids.len(), n, "<{}> has {n} points", cmd.name);
    let list: Vec<String> = cmd.kids.iter().map(pt).collect();
    list.join(", ")
}

fn dimension(path: &Node, name: &str) -> String {
    match path.attr(name) {
        None => "None".to_string(),
        Some(v) => {
            let v: i64 = v.trim().parse().expect("a whole path size");
            if v > 0 {
                format!("Some({v})")
            } else {
                "None".to_string()
            }
        }
    }
}

/// The presets with a filled path whose subpaths wind the same way where one lies inside another. Word (16.0, build
/// 16.0.20625) fills every shape path even-odd in its PDF, so the inner subpath cuts a hole there, which non-zero would
/// fill (scripts/word-ref/shapes.py reads it).
const EVEN_ODD: [&str; 8] = [
    "actionButtonBackPrevious",
    "actionButtonBeginning",
    "actionButtonDocument",
    "actionButtonEnd",
    "actionButtonHelp",
    "actionButtonInformation",
    "horizontalScroll",
    "verticalScroll",
];

fn path(out: &mut String, preset: &str, p: &Node) {
    assert_eq!(p.name, "path", "a path list holds paths");
    assert!(
        p.kids.first().is_some_and(|c| c.name == "moveTo"),
        "a path starts with a moveTo"
    );
    let filled = p.attr("fill") != Some("none");
    let stroked = p.attr("stroke") != Some("false");
    let subpaths = p.kids.iter().filter(|c| c.name == "moveTo").count();
    let rule = if EVEN_ODD.contains(&preset) && filled && subpaths > 1 {
        "EvenOdd"
    } else {
        "NonZero"
    };
    write!(
        out,
        "PathDef {{ w: {}, h: {}, filled: {filled}, stroked: {stroked}, rule: FillRule::{rule}, cmds: &[",
        dimension(p, "w"),
        dimension(p, "h"),
    )
    .expect("writes to a string");
    for cmd in &p.kids {
        let text = match cmd.name.as_str() {
            "moveTo" => format!("Cmd::MoveTo({})", pts(cmd, 1)),
            "lnTo" => format!("Cmd::LineTo({})", pts(cmd, 1)),
            "cubicBezTo" => format!("Cmd::Cubic([{}])", pts(cmd, 3)),
            "quadBezTo" => format!("Cmd::Quad([{}])", pts(cmd, 2)),
            "arcTo" => format!(
                "Cmd::Arc {{ wr: {:?}, hr: {:?}, st: {:?}, sw: {:?} }}",
                cmd.need("wR"),
                cmd.need("hR"),
                cmd.need("stAng"),
                cmd.need("swAng")
            ),
            "close" => "Cmd::Close".to_string(),
            other => panic!("a path command the tables cannot say: <{other}>"),
        };
        out.push_str(&text);
        out.push(',');
    }
    out.push_str("] },");
}

fn main() {
    println!("cargo::rerun-if-changed={XML}");
    let xml = std::fs::read_to_string(XML).expect(XML);
    let root = parse(&xml);
    let mut defs: Vec<&Node> = root.kids.iter().collect();
    defs.sort_by(|a, b| a.name.cmp(&b.name));
    assert!(
        defs.windows(2).all(|w| w[0].name != w[1].name),
        "each preset is defined once"
    );
    let mut out = String::from("pub(crate) static DEFINITIONS: &[Definition] = &[\n");
    for def in defs {
        write!(out, "Definition {{ name: {:?}, av: ", def.name).expect("writes to a string");
        guides(&mut out, def.child("avLst"));
        out.push_str(", gd: ");
        guides(&mut out, def.child("gdLst"));
        out.push_str(", paths: &[");
        for p in def.child("pathLst").iter().flat_map(|l| &l.kids) {
            path(&mut out, &def.name, p);
        }
        out.push_str("] },\n");
    }
    out.push_str("];\n");
    let dir = std::env::var_os("OUT_DIR").expect("OUT_DIR");
    std::fs::write(Path::new(&dir).join("presets.rs"), out).expect("OUT_DIR is writable");
}
