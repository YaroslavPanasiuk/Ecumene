//! A page that shows what was built, to be looked at by people.

use std::collections::HashMap;
use std::fmt::Write;

use geo::{BoundingRect, InteriorPoint, LineString, MultiPolygon, Rect, Simplify};

use super::Dropped;
use super::checks::{Finding, nearest_area};
use super::fit::{Fitted, size};
use super::osm::Unit;
use crate::wikidata::{Capital, Subdivision};

const WIDTH: f64 = 900.0;
const FILLS: [&str; 6] = ["#cfe3c4", "#f3dfb0", "#c9d9ee", "#ecc9c4", "#d9cbe8", "#c5e4e0"];
/// First-level units in the world, for the estimate.
const ALL_UNITS: usize = 3_600;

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
    /// At each level of detail, the coarsest first.
    pub points: [usize; 3],
    pub seconds: f64,
}

impl Done {
    fn state(&self) -> &'static str {
        if self.findings.iter().all(|f| f.approved) { "Checked" } else { "Unchecked" }
    }
}

fn escape(text: &str) -> String {
    text.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

/// Countries by key, each with what was built or why it could not be.
pub fn page(all: &[(String, Result<Done, String>)], snapshot: &str) -> String {
    let mut out = String::from(HEAD);
    summary(&mut out, all, snapshot);
    for (key, result) in all {
        match result {
            Ok(done) => country(&mut out, key, done),
            Err(error) => {
                let _ =
                    writeln!(out, "<h2 id=\"{key}\">{key}: failed</h2>\n<p>{}</p>", escape(error));
            }
        }
    }
    out.push_str(CREDITS);
    out
}

/// Every finding in a line of its own, separated by tabs, to be searched and sorted.
pub fn table(all: &[(String, Result<Done, String>)]) -> String {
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

fn summary(out: &mut String, all: &[(String, Result<Done, String>)], snapshot: &str) {
    let _ = writeln!(out, "<h1>Trial of subdivisions</h1>\n<p>OpenStreetMap as of {snapshot}.</p>");
    out.push_str(
        "<table><tr><th>Country<th>State<th>Units<th>Open findings<th>Approved<th>Gaps<th>Overlaps\
         <th>Points<th>Seconds</tr>\n",
    );
    let (mut units, mut points) = (0, 0);
    for (key, result) in all {
        let Ok(d) = result else {
            let _ = writeln!(out, "<tr><td><a href=\"#{key}\">{key}</a><td colspan=8>Failed</tr>");
            continue;
        };
        let own: usize = d.points.iter().sum();
        units += d.units.len();
        points += own;
        let approved = d.findings.iter().filter(|f| f.approved).count();
        let _ = writeln!(
            out,
            "<tr><td><a href=\"#{key}\">{}</a><td>{}<td>{}<td>{}<td>{approved}<td>{:.2}%<td>{:.2}%\
             <td>{own}<td>{:.1}</tr>",
            escape(&d.name),
            d.state(),
            d.units.len(),
            d.findings.len() - approved,
            d.fitted.gaps * 100.0,
            d.fitted.overlaps * 100.0,
            d.seconds,
        );
    }
    let world = points as f64 / units.max(1) as f64 * ALL_UNITS as f64 * 8.0 / 1e6;
    let _ = writeln!(
        out,
        "</table>\n<p>{points} points at all levels of detail for {units} units. At that rate the \
         world has about {world:.0} MB before compression.</p>"
    );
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

/// Each unit in the first colour that no neighbour has yet.
fn colours(neighbours: &[Vec<usize>]) -> Vec<usize> {
    let mut chosen: Vec<usize> = Vec::new();
    for (i, near) in neighbours.iter().enumerate() {
        let is_free = |c: &usize| near.iter().all(|n| *n >= i || chosen[*n] != *c);
        chosen.push((0..FILLS.len()).find(is_free).unwrap_or(i % FILLS.len()));
    }
    chosen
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
            FILLS[colours[i]],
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
<html lang=en><meta charset=utf-8><title>Trial of subdivisions</title>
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
Dashed red, only to compare: Natural Earth; geoBoundaries for Latvia (Geoportal of Latvia), Norway (Kartverket),
the United Kingdom (Eurostat) and Vietnam (Wikipedia); © EuroGeographics for the administrative boundaries of Slovenia. Facts: Wikidata.</p>
";

#[cfg(test)]
mod tests {
    use super::*;
    use crate::subdivisions::checks::Check;
    use geo::Rect;

    fn done(findings: Vec<Finding>) -> Done {
        let square = |x: f64| MultiPolygon(vec![Rect::new((x, 0.0), (x + 1.0, 1.0)).to_polygon()]);
        let unit = |i: usize| Unit {
            code: format!("AA-{i}"),
            name: "x".into(),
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
            neighbours: vec![vec![1], vec![0]],
            points: [4, 6, 8],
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
        page(&[("AAA".into(), Ok(done(findings)))], "2026-12-01T00:00:00Z")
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
        let html = page(&[("AAA".into(), Ok(done))], "2026-12-01T00:00:00Z");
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
        let all = [("AAA".into(), Ok(done(vec![open]))), ("BBB".into(), Err("it is open".into()))];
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
    fn a_country_that_failed_is_shown_beside_the_others() {
        let all = [("AAA".into(), Ok(done(vec![]))), ("BBB".into(), Err("it is <open>".into()))];
        let html = page(&all, "2026-12-01T00:00:00Z");
        assert!(html.contains("Landia") && html.contains("it is &lt;open&gt;"));
    }

    #[test]
    fn the_sources_are_credited() {
        assert!(page_of(vec![]).contains("© OpenStreetMap contributors"));
        assert!(page_of(vec![]).contains("2026-12-01"));
    }
}
