//! A page that shows what was built, to be looked at by people.

use std::collections::HashMap;
use std::fmt::Write;

use atlas_core::model::Shape;
use geo::{BoundingRect, InteriorPoint, LineString, MultiPolygon, Rect, Simplify};

use super::Dropped;
use super::checks::{Finding, nearest_area};
use super::file::colours;
use super::fit::{Fitted, size};
use super::osm::Unit;
use crate::wikidata::{Capital, Subdivision};

const WIDTH: f64 = 900.0;
const FILLS: [&str; 6] = ["#cfe3c4", "#f3dfb0", "#c9d9ee", "#ecc9c4", "#d9cbe8", "#c5e4e0"];

/// One country, built and checked.
pub struct Done {
    pub name: String,
    /// Where its list comes from.
    pub source: String,
    pub dropped: Vec<Dropped>,
    pub units: Vec<Unit>,
    /// Of each unit, if it is known.
    pub capitals: Vec<Option<Capital>>,
    /// The type of each unit.
    pub kinds: Vec<String>,
    /// Units joined for the quiz: names and positions.
    pub quiz: Vec<(String, Vec<usize>)>,
    pub fitted: Fitted,
    pub names: Vec<String>,
    /// By Wikidata id.
    pub facts: HashMap<String, Subdivision>,
    pub findings: Vec<Finding>,
    pub second: Vec<MultiPolygon<f64>>,
    pub shares: Vec<f64>,
    pub neighbours: Vec<Vec<usize>>,
    pub shapes: Vec<Shape>,
    pub seconds: f64,
}

impl Done {
    pub fn is_checked(&self) -> bool {
        self.findings.iter().all(|f| f.approved)
    }

    fn state(&self) -> &'static str {
        if self.is_checked() { "Checked" } else { "Unchecked" }
    }
}

fn escape(text: &str) -> String {
    text.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

/// What the overview needs of a country, without its shapes.
pub struct Summary {
    pub name: String,
    pub state: &'static str,
    pub units: usize,
    pub findings: Vec<Finding>,
    pub gaps: f64,
    pub overlaps: f64,
    pub points: usize,
    pub seconds: f64,
}

impl Summary {
    fn open(&self) -> usize {
        self.findings.iter().filter(|f| !f.approved).count()
    }
}

impl From<Done> for Summary {
    fn from(d: Done) -> Self {
        Self {
            state: d.state(),
            name: d.name,
            units: d.units.len(),
            findings: d.findings,
            gaps: d.fitted.gaps,
            overlaps: d.fitted.overlaps,
            points: points(&d.shapes),
            seconds: d.seconds,
        }
    }
}

/// At all levels of detail.
fn points(shapes: &[Shape]) -> usize {
    let polygons = shapes.iter().flat_map(|s| s.lods.iter().flatten());
    polygons.flat_map(|p| &p.rings).map(Vec::len).sum()
}

/// Countries by key, each with what was built or why it could not be.
pub type Results = [(String, Result<Summary, String>)];

/// The page about one country.
pub fn page(key: &str, done: &Done) -> String {
    let mut out = HEAD.replace("TITLE", &escape(&done.name));
    country(&mut out, key, done);
    out.push_str(CREDITS);
    out
}

/// Every finding in a line of its own, separated by tabs, to be searched and sorted.
pub fn table(all: &Results) -> String {
    let mut out = String::new();
    let mut line = |cells: [&str; 6]| {
        let _ = writeln!(out, "{}", cells.map(|c| c.replace(['\t', '\n'], " ")).join("\t"));
    };
    for (key, result) in all {
        match result {
            Ok(done) => {
                for f in &done.findings {
                    let amount = f.amount.map_or(String::new(), |a| format!("{a:.1}"));
                    let state = if f.approved { "approved" } else { "open" };
                    line([key, f.check.id(), &f.unit, &amount, state, &f.message]);
                }
            }
            Err(error) => line([key, "failed", "", "", "open", error]),
        }
    }
    out
}

/// A table with links to the pages. What failed is first, then what has the most open findings.
pub fn index(all: &Results, snapshot: &str) -> String {
    let mut out = HEAD.replace("TITLE", "Subdivisions");
    let _ = writeln!(out, "<h1>Subdivisions</h1>\n<p>OpenStreetMap as of {snapshot}.</p>");
    let count = |state: &str| {
        all.iter().filter(|(_, r)| r.as_ref().is_ok_and(|d| d.state == state)).count()
    };
    let failed = all.iter().filter(|(_, r)| r.is_err()).count();
    let _ = writeln!(
        out,
        "<p>{} checked, {} unchecked, {failed} failed.</p>",
        count("Checked"),
        count("Unchecked")
    );
    out.push_str(
        "<table><tr><th>Country<th>State<th>Units<th>Open findings<th>Approved<th>Gaps<th>Overlaps\
         <th>Points<th>Seconds</tr>\n",
    );
    let mut order: Vec<_> = all.iter().collect();
    order.sort_by_key(|(_, r)| std::cmp::Reverse(r.as_ref().map_or(usize::MAX, Summary::open)));
    for (key, result) in order {
        let d = match result {
            Ok(d) => d,
            Err(error) => {
                let _ = writeln!(out, "<tr><td>{key}<td colspan=8>Failed: {}</tr>", escape(error));
                continue;
            }
        };
        let _ = writeln!(
            out,
            "<tr><td><a href=\"{key}.html\">{}</a><td>{}<td>{}<td>{}<td>{}<td>{:.2}%<td>{:.2}%\
             <td>{}<td>{:.1}</tr>",
            escape(&d.name),
            d.state,
            d.units,
            d.open(),
            d.findings.len() - d.open(),
            d.gaps * 100.0,
            d.overlaps * 100.0,
            d.points,
            d.seconds,
        );
    }
    out.push_str("</table>\n");
    out.push_str(CREDITS);
    out
}

fn country(out: &mut String, key: &str, d: &Done) {
    let name = escape(&d.name);
    let _ = writeln!(out, "<h2 id=\"{key}\">{name}: {}</h2>", d.state());
    let source = escape(&d.source);
    let _ =
        writeln!(out, "<p>{} units, from <a href=\"{source}\">{source}</a>.</p>", d.units.len());
    picture(out, d);
    if d.findings.is_empty() {
        out.push_str("<p>Every check passed.</p>\n");
    } else {
        out.push_str("<ul>\n");
        for f in &d.findings {
            let unit = d.units.iter().position(|u| u.code == f.unit);
            let unit = unit.map_or(String::new(), |i| format!("{} {}: ", f.unit, d.names[i]));
            let approved = f.why.as_ref().map_or(String::new(), |(reason, source)| {
                let (reason, source) = (escape(reason), escape(source));
                format!(" (approved: {reason}, <a href=\"{source}\">source</a>)")
            });
            let text = escape(&format!("{unit}{}", f.message));
            let _ = writeln!(out, "<li><b>{}</b> {text}{approved}", f.check.id());
        }
        out.push_str("</ul>\n");
    }
    for d in &d.dropped {
        let [code, reason, source] = [&d.code, &d.reason, &d.source].map(|t| escape(t));
        let _ = writeln!(out, "<p>Without {code}: {reason}, <a href=\"{source}\">source</a>.</p>");
    }
    out.push_str(
        "<details><summary>All units</summary><table><tr><th>Code<th>Name<th>Type<th>Capital<th>km²\
         <th>km² in Wikidata<th>Shape shared</tr>\n",
    );
    for (i, unit) in d.units.iter().enumerate() {
        let facts = d.facts.get(&unit.qid);
        let is = size(&d.fitted.geoms[i]);
        let known = facts.and_then(|f| nearest_area(f, is));
        let known = known.map_or("unknown".into(), |a| format!("{a:.0}"));
        let _ = writeln!(
            out,
            "<tr><td>{}<td>{}<td>{}<td>{}<td>{is:.0}<td>{known}<td>{:.0}%</tr>",
            escape(&unit.code),
            escape(&d.names[i]),
            escape(&d.kinds[i]),
            escape(d.capitals[i].as_ref().map_or("unknown", |(name, _)| name)),
            d.shares[i] * 100.0,
        );
    }
    out.push_str("</table></details>\n");
    for (name, units) in &d.quiz {
        let units: Vec<&str> = units.iter().map(|i| d.names[*i].as_str()).collect();
        let _ = writeln!(out, "<p>{}: {}</p>", escape(name), escape(&units.join(", ")));
    }
}

fn picture(out: &mut String, d: &Done) {
    let boxes = d.fitted.geoms.iter().filter_map(|g| g.bounding_rect());
    let joined = boxes.reduce(|a, b| {
        Rect::new(
            (a.min().x.min(b.min().x), a.min().y.min(b.min().y)),
            (a.max().x.max(b.max().x), a.max().y.max(b.max().y)),
        )
    });
    let Some(bounds) = joined else { return };
    let narrow = bounds.center().y.to_radians().cos();
    let scale = WIDTH / (bounds.width() * narrow);
    let height = bounds.height() * scale;
    let at = |x: f64, y: f64| ((x - bounds.min().x) * narrow * scale, (bounds.max().y - y) * scale);
    let path = |geom: &MultiPolygon<f64>| {
        // A third of a pixel.
        let geom = geom.simplify(0.33 / scale);
        let mut path = String::new();
        let mut ring = |line: &LineString<f64>| {
            for (i, c) in line.0.iter().enumerate() {
                let (x, y) = at(c.x, c.y);
                let _ = write!(path, "{}{x:.1} {y:.1}", if i == 0 { 'M' } else { 'L' });
            }
            path.push('Z');
        };
        for p in &geom.0 {
            std::iter::once(p.exterior()).chain(p.interiors()).for_each(&mut ring);
        }
        path
    };
    let _ = writeln!(out, "<svg viewBox=\"0 0 {WIDTH} {height:.0}\" width=\"{WIDTH}\">");
    let colours = colours(&d.neighbours);
    for (i, geom) in d.fitted.geoms.iter().enumerate() {
        let _ = writeln!(
            out,
            "<path class=u fill=\"{}\" d=\"{}\"><title>{} {}</title></path>",
            FILLS[usize::from(colours[i])],
            path(geom),
            escape(&d.units[i].code),
            escape(&d.names[i]),
        );
    }
    for geom in &d.second {
        let _ = writeln!(out, "<path class=s d=\"{}\"/>", path(geom));
    }
    for (geom, name) in d.fitted.geoms.iter().zip(&d.names) {
        let width = |p: &&geo::Polygon<f64>| p.bounding_rect().map_or(0.0, |b| b.width());
        let Some(main) = geom.0.iter().max_by(|a, b| width(a).total_cmp(&width(b))) else {
            continue;
        };
        let is_wide = width(&main) * narrow * scale > name.chars().count() as f64 * 5.5;
        if let Some(middle) = main.interior_point().filter(|_| is_wide) {
            let (x, y) = at(middle.x(), middle.y());
            let _ = writeln!(out, "<text x=\"{x:.0}\" y=\"{y:.0}\">{}</text>", escape(name));
        }
    }
    out.push_str("</svg>\n");
}

const HEAD: &str = "<!DOCTYPE html>
<html lang=en><meta charset=utf-8><title>TITLE</title>
<style>
body { font: 15px/1.5 sans-serif; max-width: 940px; margin: 2em auto; padding: 0 1em; color: #222; background: #fff }
table { border-collapse: collapse } td, th { text-align: left; padding: .2em .8em .2em 0; border-bottom: 1px solid #ddd }
svg { max-width: 100%; height: auto; background: #f4f7f9 }
.u { stroke: #555; stroke-width: .7; fill-rule: evenodd }
.s { fill: none; stroke: #c22; stroke-width: .7; stroke-dasharray: 3 2; pointer-events: none }
text { font-size: 10px; text-anchor: middle; pointer-events: none }
</style>
";

const CREDITS: &str = "<hr>
<p>Coloured: borders © OpenStreetMap contributors, under the Open Database License, cut to the countries of Natural Earth.
Dashed red, only to compare: Natural Earth; geoBoundaries and the sources it names; © EuroGeographics for the
administrative boundaries of Slovenia. Facts: Wikidata.</p>
";

#[cfg(test)]
pub mod tests {
    use super::*;
    use crate::subdivisions::checks::Check;
    use geo::Rect;

    pub fn done(findings: Vec<Finding>) -> Done {
        let square = |x: f64| MultiPolygon(vec![Rect::new((x, 0.0), (x + 1.0, 1.0)).to_polygon()]);
        let unit = |i: usize| Unit {
            code: format!("AA-{i}"),
            name: "x".into(),
            local: String::new(),
            qid: String::new(),
            geom: square(i as f64),
        };
        Done {
            name: "Landia".into(),
            source: "https://example.org/list?a=1&b=2".into(),
            units: vec![unit(0), unit(1)],
            fitted: Fitted { geoms: vec![square(0.0), square(1.0)], gaps: 0.001, overlaps: 0.0 },
            names: vec!["<b>&".into(), "East".into()],
            facts: HashMap::new(),
            findings,
            second: vec![square(0.0)],
            shares: vec![1.0, 0.0],
            shapes: vec![Shape::default(), Shape::default()],
            neighbours: vec![vec![1], vec![0]],
            seconds: 1.0,
            dropped: vec![],
            capitals: vec![None, None],
            kinds: vec!["province".into(), "city".into()],
            quiz: vec![],
        }
    }

    fn finding(message: &str, approved: bool) -> Finding {
        let why = approved.then(|| ("It is old".into(), "https://example.org/why".into()));
        let [unit, message] = ["AA-1", message].map(String::from);
        Finding { check: Check::Area, unit, message, amount: None, approved, why }
    }

    fn page_of(findings: Vec<Finding>) -> String {
        page("AAA", &done(findings))
    }

    #[test]
    fn the_page_names_what_failed() {
        let html = page_of(vec![finding("too large", false), finding("old source", true)]);
        assert!(html.contains("Landia") && html.contains("too large"));
        let line = html.lines().find(|l| l.contains("old source")).unwrap();
        assert!(line.contains("approved"), "{line}");
        let line = html.lines().find(|l| l.contains("too large")).unwrap();
        assert!(!line.contains("approved"), "{line}");
    }

    #[test]
    fn an_approval_says_why() {
        let mut done = done(vec![finding("old source", true)]);
        let [code, reason, source] =
            ["AA-9", "It is an island", "https://example.org/island"].map(String::from);
        done.dropped = vec![Dropped { code, reason, source }];
        let html = page("AAA", &done);
        for part in [
            "It is old",
            "href=\"https://example.org/why\"",
            "AA-9",
            "It is an island",
            "href=\"https://example.org/island\"",
        ] {
            assert!(html.contains(part), "{part}");
        }
    }

    #[test]
    fn the_findings_are_also_a_table() {
        let mut open = finding("too\tlarge", false);
        open.amount = Some(12.345);
        let all =
            [("AAA".into(), Ok(done(vec![open]).into())), ("BBB".into(), Err("it is open".into()))];
        let expected =
            "AAA\tarea\tAA-1\t12.3\topen\ttoo large\nBBB\tfailed\t\t\topen\tit is open\n";
        assert_eq!(table(&all), expected);
    }

    #[test]
    fn text_is_escaped() {
        let html = page_of(vec![]);
        assert!(html.contains("&lt;b&gt;&amp;") && !html.contains("<b>&"));
        assert!(html.contains("?a=1&amp;b=2"));
    }

    #[test]
    fn a_country_is_checked_only_without_open_findings() {
        let state = |findings| {
            let html = page_of(findings);
            let heading = html.lines().find(|l| l.starts_with("<h2")).unwrap().to_string();
            (heading.contains("Checked"), heading.contains("Unchecked"))
        };
        assert_eq!(state(vec![]), (true, false));
        assert_eq!(state(vec![finding("fine", true)]), (true, false));
        assert_eq!(state(vec![finding("fine", true), finding("bad", false)]), (false, true));
    }

    #[test]
    fn the_worst_countries_are_first_in_the_overview() {
        let all = [
            ("AAA".into(), Ok(done(vec![finding("fine", true)]).into())),
            ("BBB".into(), Ok(done(vec![finding("bad", false)]).into())),
            ("CCC".into(), Err("it is <open>".into())),
        ];
        let html = index(&all, "2026-12-01T00:00:00Z");
        let at = |text: &str| html.find(text).unwrap_or_else(|| panic!("no {text}"));
        assert!(at("it is &lt;open&gt;") < at("BBB.html") && at("BBB.html") < at("AAA.html"));
        assert!(html.contains("1 checked, 1 unchecked, 1 failed"));
        assert!(html.contains("2026-12-01") && html.contains("© OpenStreetMap contributors"));
    }

    #[test]
    fn the_sources_are_credited() {
        assert!(page_of(vec![]).contains("© OpenStreetMap contributors"));
    }
}
