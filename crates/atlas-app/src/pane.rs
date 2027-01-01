//! What the side pane says.

use atlas_core::model::*;
use atlas_core::spatial::Hit;
use atlas_core::subdivisions::{OUTDATED, State, Unit};
use gtk::glib;

use crate::hover::{capitalised, grouped, holder, is_outdated, status};
use crate::i18n::{tr, trf};
use crate::map::units::{Country, UnitId};

/// What a link leads to.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Target {
    Hit(Hit),
    Unit(UnitId),
}

#[derive(Debug, Default, PartialEq)]
pub struct PaneModel {
    pub title: String,
    pub subtitle: String,
    pub note: Option<String>,
    pub rows: Vec<(String, String)>,
    /// Headings with what they lead to.
    pub links: Vec<(String, Vec<(String, Target)>)>,
    /// The source's name and address.
    pub source: Option<(String, String)>,
}

pub fn rows(world: &World, hit: &Hit, now: i64) -> PaneModel {
    match *hit {
        Hit::Place(id) => {
            let p = &world.places[id.index()];
            p.past.as_ref().map_or_else(|| place(world, p), |past| state(world, p, past))
        }
        Hit::Dispute { id, .. } => dispute(world, &world.disputes[id.index()]),
        Hit::Control { conflict, area, .. } => {
            control(world, &world.conflicts[conflict.index()], area, now)
        }
    }
}

fn place(world: &World, p: &Place) -> PaneModel {
    let f = &p.facts;
    let list = |l: &[String]| (!l.is_empty()).then(|| l.join(", "));
    let same_head = f.head_of_state.is_some() && f.head_of_state == f.head_of_government;
    let head = if same_head { tr("Head of state and government") } else { tr("Head of state") };
    let rows = [
        (tr("Official name"), f.official_name.clone().filter(|n| *n != p.name)),
        (tr("Recognition"), p.recognition.clone()),
        (tr("Capital"), f.capital.clone()),
        (tr("Population"), f.population.map(grouped)),
        (tr("Area"), f.area_km2.map(area)),
        (tr("Government"), f.government.as_deref().map(capitalised)),
        (head, f.head_of_state.clone()),
        (tr("Head of government"), f.head_of_government.clone().filter(|_| !same_head)),
        (tr("Languages"), list(&f.languages)),
        (tr("Currency"), list(&f.currencies)),
        (tr("GDP"), f.gdp_usd.map(money)),
        (tr("Calling code"), f.calling_code.clone()),
        (tr("Internet domain"), f.tld.clone()),
        (tr("Time zones"), time_zones(&f.time_zones)),
        (tr("Data from"), Some(date(world.built))),
    ];
    let under = Some(p.id);
    // Conflicts in which only the government holds land have no area to show.
    let conflicts =
        world.conflicts.iter().filter(|c| c.places.contains(&p.id) && !c.areas.is_empty());
    let conflicts = conflicts
        .map(|c| (c.name.clone(), Target::Hit(Hit::Control { conflict: c.id, area: 0, under })))
        .collect();
    let disputes = world.disputes.iter().filter(|d| d.places.contains(&p.id) || d.covers == under);
    let disputes =
        disputes.map(|d| (d.name.clone(), Target::Hit(Hit::Dispute { id: d.id, under }))).collect();
    PaneModel {
        title: p.name.clone(),
        subtitle: status(world, p),
        rows: some_rows(rows),
        links: some_links([
            (tr("Conflicts"), conflicts),
            (tr("Disputes"), disputes),
            (tr("Neighbours"), place_links(world, &p.neighbours)),
        ]),
        ..PaneModel::default()
    }
}

/// A subdivision, by its number in its country.
pub fn unit_rows(place: &Place, country: &Country, unit: u16) -> PaneModel {
    let units = &country.units.units;
    let u: &Unit = &units[usize::from(unit)];
    let rows = [
        // Translators: the name of a province or the like in the language of its country.
        (tr("Local name"), u.local_name.clone()),
        (tr("Capital"), u.capital.clone()),
        (tr("Population"), u.population.map(grouped)),
        (tr("Area"), u.area_km2.map(area)),
        (tr("Data from"), day(&country.date)),
    ];
    let note = match country.state {
        _ if OUTDATED.contains(&place.key.as_str()) => {
            Some(tr("Outdated: these are the subdivisions from before a reform."))
        }
        State::Checked => None,
        // Translators: about the borders and facts of a province or the like.
        _ => Some(tr("Not fully checked.")),
    };
    let link = |i: &u16| {
        let id = UnitId { place: place.id, unit: *i };
        (units[usize::from(*i)].name.clone(), Target::Unit(id))
    };
    let mut neighbours: Vec<_> = u.neighbours.iter().map(link).collect();
    neighbours.sort_by(|a, b| a.0.cmp(&b.0));
    PaneModel {
        title: u.name.clone(),
        subtitle: format!("{} · {}", capitalised(&u.kind), place.name),
        note,
        rows: some_rows(rows),
        links: some_links([
            (tr("Country"), vec![(place.name.clone(), Target::Hit(Hit::Place(place.id)))]),
            (tr("Neighbours"), neighbours),
        ]),
        source: None,
    }
}

/// A day such as 2026-12-01 in words.
fn day(iso: &str) -> Option<String> {
    let time = glib::DateTime::from_iso8601(&format!("{iso}T00:00:00Z"), None).ok()?;
    Some(date(time.to_unix()))
}

/// The first year whose borders are known well.
pub const GOOD_BORDERS: i32 = 1815;

/// A state of an earlier year.
fn state(world: &World, p: &Place, past: &Past) -> PaneModel {
    let ruled: Vec<PlaceId> =
        world.places.iter().filter(|o| o.sovereign == Some(p.id)).map(|o| o.id).collect();
    let early = world.old.as_ref().is_some_and(|old| old.year < GOOD_BORDERS);
    PaneModel {
        title: p.name.clone(),
        subtitle: status(world, p),
        note: Some(past.description.clone()),
        // Translators: how well the borders of an old state are known.
        rows: some_rows([
            (tr("Capital"), past.capital.clone()),
            (tr("Flag"), p.has_undated_flag().then(|| tr("Date uncertain"))),
            (tr("Borders"), early.then(|| tr("Estimated"))),
        ]),
        links: some_links([
            (tr("Ruled by"), place_links(world, p.sovereign.as_slice())),
            (tr("Rules over"), place_links(world, &ruled)),
            (tr("Neighbours"), place_links(world, &p.neighbours)),
        ]),
        source: Some((tr("Wikipedia"), wikipedia(&past.article))),
    }
}

fn dispute(world: &World, d: &Dispute) -> PaneModel {
    PaneModel {
        title: d.name.clone(),
        subtitle: tr("Disputed area"),
        note: (!d.summary.is_empty()).then(|| d.summary.clone()),
        rows: vec![
            (tr("Claimed by"), d.claimants.join(", ")),
            (tr("Controlled by"), d.controller.clone()),
            (tr("Data from"), date(world.built)),
        ],
        links: some_links([(tr("Places"), place_links(world, &d.places))]),
        source: None,
    }
}

fn control(world: &World, c: &Conflict, area: usize, now: i64) -> PaneModel {
    let approximate = tr("Approximate area, estimated from who holds nearby towns.");
    let note = if is_outdated(c, now) {
        format!(
            "{} {approximate}",
            tr("Outdated: the source has not been edited for over six months.")
        )
    } else {
        approximate
    };
    let parties: Vec<&str> = c.parties.iter().map(|p| p.name.as_str()).collect();
    PaneModel {
        title: c.name.clone(),
        subtitle: holder(c, area),
        note: Some(note),
        rows: vec![
            (tr("Parties"), parties.join(", ")),
            (tr("Source last edited"), date(c.source_edited)),
        ],
        links: some_links([(tr("Places"), place_links(world, &c.places))]),
        source: Some((tr("Wikipedia"), c.source_url.clone())),
    }
}

/// The address of an article in the English Wikipedia.
fn wikipedia(article: &str) -> String {
    let title = article.replace(' ', "_");
    format!("https://en.wikipedia.org/wiki/{}", glib::Uri::escape_string(&title, None, false))
}

type Links = (String, Vec<(String, Target)>);

/// Those that have a value.
fn some_rows<const N: usize>(rows: [(String, Option<String>); N]) -> Vec<(String, String)> {
    rows.into_iter().filter_map(|(label, value)| Some((label, value?))).collect()
}

fn some_links<const N: usize>(links: [Links; N]) -> Vec<Links> {
    links.into_iter().filter(|(_, l)| !l.is_empty()).collect()
}

fn place_links(world: &World, ids: &[PlaceId]) -> Vec<(String, Target)> {
    let link = |id: &PlaceId| (world.places[id.index()].name.clone(), Target::Hit(Hit::Place(*id)));
    let mut links: Vec<_> = ids.iter().map(link).collect();
    links.sort_by(|a, b| a.0.cmp(&b.0));
    links
}

/// A few zones are listed; many are given as a range. They come sorted from west to east.
fn time_zones(zones: &[String]) -> Option<String> {
    match zones {
        [] => None,
        [first, .., last] if zones.len() > 3 => Some(trf("{} to {}", &[first, last])),
        _ => Some(zones.join(", ")),
    }
}

fn area(km2: f64) -> String {
    let number = if km2 < 10.0 { rounded(km2, 2) } else { grouped(km2.round() as u64) };
    trf("{} km²", &[&number])
}

fn money(usd: f64) -> String {
    if usd >= 1e12 {
        trf("${} trillion", &[&rounded(usd / 1e12, 1)])
    } else if usd >= 1e9 {
        trf("${} billion", &[&rounded(usd / 1e9, if usd < 1e10 { 1 } else { 0 })])
    } else {
        trf("${} million", &[&rounded(usd / 1e6, 0)])
    }
}

/// Rounds, without trailing zeros.
fn rounded(value: f64, digits: usize) -> String {
    let text = format!("{value:.digits$}");
    if digits == 0 { text } else { text.trim_end_matches('0').trim_end_matches('.').to_string() }
}

pub fn date(time: i64) -> String {
    let date = glib::DateTime::from_unix_utc(time).and_then(|d| d.format("%-d %B %Y"));
    date.map(Into::into).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use atlas_core::subdivisions::{State, Units};

    use super::*;
    use crate::map::units::fixtures::unit;
    use atlas_core::fixtures::{tiny_era, tiny_world};

    const BIG: PlaceId = PlaceId(0);

    fn labels(m: &PaneModel) -> Vec<&str> {
        m.rows.iter().map(|r| r.0.as_str()).collect()
    }

    fn value<'a>(m: &'a PaneModel, label: &str) -> &'a str {
        &m.rows.iter().find(|r| r.0 == label).unwrap_or_else(|| panic!("no {label}")).1
    }

    fn full_world() -> World {
        let mut w = tiny_world();
        let text = |s: &str| Some(s.to_string());
        w.places[0].recognition = text("Recognised by most");
        w.places[0].facts = Facts {
            official_name: text("Republic of Bigland"),
            capital: text("Bigland City"),
            population: Some(41_167_335),
            area_km2: Some(603_550.4),
            government: text("parliamentary republic"),
            head_of_state: text("Ann"),
            head_of_government: text("Bo"),
            languages: vec!["Biggish".into(), "Small".into()],
            currencies: vec!["crown".into()],
            gdp_usd: Some(214_233_312_784.0),
            calling_code: text("+999"),
            tld: text(".bg"),
            time_zones: vec!["UTC+02:00".into(), "UTC+03:00".into()],
        };
        w
    }

    #[test]
    fn a_full_place_has_every_row_in_order() {
        let w = full_world();
        let m = rows(&w, &Hit::Place(BIG), w.built);
        assert_eq!((m.title.as_str(), m.subtitle.as_str()), ("Bigland", "UN member state"));
        assert_eq!(
            labels(&m),
            [
                "Official name",
                "Recognition",
                "Capital",
                "Population",
                "Area",
                "Government",
                "Head of state",
                "Head of government",
                "Languages",
                "Currency",
                "GDP",
                "Calling code",
                "Internet domain",
                "Time zones",
                "Data from",
            ]
        );
        assert_eq!(value(&m, "Population"), "41,167,335");
        assert_eq!(value(&m, "Area"), "603,550 km²");
        assert_eq!(value(&m, "Government"), "Parliamentary republic");
        assert_eq!(value(&m, "Languages"), "Biggish, Small");
        assert_eq!(value(&m, "GDP"), "$214 billion");
        assert_eq!(value(&m, "Data from"), "1 December 2026");
    }

    #[test]
    fn missing_facts_have_no_row() {
        let mut w = tiny_world();
        w.places[0].facts = Facts::default();
        assert_eq!(labels(&rows(&w, &Hit::Place(BIG), 0)), ["Data from"]);
    }

    #[test]
    fn repeated_facts_are_folded() {
        let mut w = full_world();
        let f = &mut w.places[0].facts;
        f.official_name = Some("Bigland".into());
        f.head_of_government = f.head_of_state.clone();
        f.time_zones = (2..9).map(|h| format!("UTC+0{h}:00")).collect();
        let m = rows(&w, &Hit::Place(BIG), 0);
        assert!(!labels(&m).contains(&"Official name"));
        assert_eq!(value(&m, "Head of state and government"), "Ann");
        assert_eq!(value(&m, "Time zones"), "UTC+02:00 to UTC+08:00");
    }

    #[test]
    fn a_place_links_to_what_concerns_it() {
        let w = tiny_world();
        let m = rows(&w, &Hit::Place(BIG), 0);
        let under = Some(BIG);
        assert_eq!(
            m.links,
            [
                (
                    "Conflicts".to_string(),
                    vec![(
                        "Redwar".to_string(),
                        Target::Hit(Hit::Control { conflict: ConflictId(0), area: 0, under })
                    )]
                ),
                (
                    "Disputes".to_string(),
                    vec![(
                        "Greyzone".to_string(),
                        Target::Hit(Hit::Dispute { id: DisputeId(0), under })
                    )]
                ),
                (
                    "Neighbours".to_string(),
                    vec![("Enclavia".to_string(), Target::Hit(Hit::Place(PlaceId(1))))]
                ),
            ]
        );
        assert_eq!(rows(&w, &Hit::Place(PlaceId(2)), 0).links, []);
    }

    #[test]
    fn a_conflict_without_areas_has_no_link() {
        let mut w = tiny_world();
        w.conflicts[0].areas.clear();
        assert_eq!(rows(&w, &Hit::Place(BIG), 0).links[0].0, "Disputes");
    }

    #[test]
    fn a_dispute_says_who_and_why() {
        let w = tiny_world();
        let m = rows(&w, &Hit::Dispute { id: DisputeId(0), under: Some(BIG) }, 0);
        assert_eq!((m.title.as_str(), m.subtitle.as_str()), ("Greyzone", "Disputed area"));
        assert_eq!(value(&m, "Claimed by"), "Bigland, Splitland");
        assert_eq!(value(&m, "Controlled by"), "Bigland");
        assert_eq!(m.note.as_deref(), Some("Claimed by both."));
        assert_eq!(
            m.links,
            [("Places".to_string(), vec![("Bigland".to_string(), Target::Hit(Hit::Place(BIG)))])]
        );
    }

    #[test]
    fn a_held_area_names_holder_parties_and_source() {
        let w = tiny_world();
        let hit = Hit::Control { conflict: ConflictId(0), area: 0, under: Some(BIG) };
        let edited = w.conflicts[0].source_edited;
        let m = rows(&w, &hit, edited);
        assert_eq!((m.title.as_str(), m.subtitle.as_str()), ("Redwar", "Held by Rebels"));
        assert_eq!(value(&m, "Parties"), "Government, Rebels");
        assert_eq!(value(&m, "Source last edited"), "1 December 2026");
        let (label, url) = m.source.as_ref().unwrap();
        assert_eq!((label.as_str(), url.as_str()), ("Wikipedia", "https://example.org/redwar"));
        assert_eq!(
            m.links,
            [("Places".to_string(), vec![("Bigland".to_string(), Target::Hit(Hit::Place(BIG)))])]
        );
        assert!(!m.note.unwrap().contains("Outdated"));
        let old = rows(&w, &hit, edited + 184 * 86_400);
        assert!(old.note.unwrap().starts_with("Outdated"));
    }

    fn old_world(year: i32) -> World {
        let mut era = tiny_era();
        era.year = year;
        era.into_world(tiny_world())
    }

    #[test]
    fn a_state_has_a_description_ruler_and_source() {
        let mut w = old_world(1914);
        w.places[1].past.as_mut().unwrap().article = "Kingdom of Hawaiʻi".into();
        let m = rows(&w, &Hit::Place(PlaceId(1)), 0);
        assert_eq!((m.title.as_str(), m.subtitle.as_str()), ("Oldland Colony", "1801 – 1922"));
        assert_eq!(m.note.as_deref(), Some("Oldland Colony was a state."));
        let oldland = ("Oldland".to_string(), Target::Hit(Hit::Place(PlaceId(0))));
        assert_eq!(m.links[0], ("Ruled by".to_string(), vec![oldland]));
        let address = "https://en.wikipedia.org/wiki/Kingdom_of_Hawai%CA%BBi".to_string();
        assert_eq!(m.source, Some(("Wikipedia".to_string(), address)));
        let ruler = rows(&w, &Hit::Place(PlaceId(0)), 0);
        let colony = ("Oldland Colony".to_string(), Target::Hit(Hit::Place(PlaceId(1))));
        assert_eq!(ruler.links[0], ("Rules over".to_string(), vec![colony]));
    }

    #[test]
    fn early_borders_are_called_estimates() {
        let early =
            |year| labels(&rows(&old_world(year), &Hit::Place(BIG), 0)) == ["Capital", "Borders"];
        assert!(early(800));
        assert!(!early(1815));
        assert_eq!(value(&rows(&old_world(800), &Hit::Place(BIG), 0), "Borders"), "Estimated");
    }

    #[test]
    fn an_article_address_is_encoded() {
        let page = |article| wikipedia(article).replace("https://en.wikipedia.org/wiki/", "");
        assert_eq!(page("Kingdom of Hawaiʻi"), "Kingdom_of_Hawai%CA%BBi");
        assert_eq!(page("Who? & 100%"), "Who%3F_%26_100%25");
    }

    #[test]
    fn no_facts_of_today_on_old_maps() {
        let m = rows(&old_world(1914), &Hit::Place(BIG), 0);
        assert_eq!(m.rows, [("Capital".to_string(), "Old City".to_string())]);
        assert_eq!(rows(&old_world(1914), &Hit::Place(PlaceId(1)), 0).rows, []);
    }

    #[test]
    fn an_undated_flag_says_so() {
        let mut w = old_world(1914);
        w.places[0].past.as_mut().unwrap().flag_undated = true;
        let m = rows(&w, &Hit::Place(BIG), 0);
        assert_eq!(labels(&m), ["Capital", "Flag"]);
        assert_eq!(value(&m, "Flag"), "Date uncertain");
    }

    fn country(state: State) -> Country {
        let (mut a, mut b, mut c) = (unit("Lviv", 0.0), unit("Volyn", 1.0), unit("Rivne", 2.0));
        a.neighbours = vec![1, 2];
        (b.neighbours, c.neighbours) = (vec![0], vec![0]);
        a.local_name = Some("Львівська область".into());
        a.capital = Some("Lviv".into());
        a.population = Some(2_478_133);
        a.area_km2 = Some(21_833.0);
        let units = Units { units: vec![a, b, c], quiz: vec![] };
        Country { units, state, date: "2026-12-01".into() }
    }

    #[test]
    fn a_unit_has_facts_and_leads_to_its_country_and_neighbours() {
        let w = tiny_world();
        let (place, country) = (&w.places[0], country(State::Checked));
        let m = unit_rows(place, &country, 0);
        assert_eq!((m.title.as_str(), m.subtitle.as_str()), ("Lviv", "Oblast · Bigland"));
        assert_eq!(labels(&m), ["Local name", "Capital", "Population", "Area", "Data from"]);
        assert_eq!(value(&m, "Population"), "2,478,133");
        assert_eq!(value(&m, "Area"), "21,833 km²");
        assert_eq!(value(&m, "Data from"), "1 December 2026");
        assert_eq!(m.note, None);
        let to = |unit| Target::Unit(UnitId { place: BIG, unit });
        let neighbours = vec![("Rivne".to_string(), to(2)), ("Volyn".to_string(), to(1))];
        let home = vec![("Bigland".to_string(), Target::Hit(Hit::Place(BIG)))];
        assert_eq!(
            m.links,
            [("Country".to_string(), home), ("Neighbours".to_string(), neighbours)]
        );
        assert_eq!(labels(&unit_rows(place, &country, 1)), ["Data from"], "nothing is known");
    }

    #[test]
    fn a_unit_says_how_far_it_can_be_trusted() {
        let mut w = tiny_world();
        let open = unit_rows(&w.places[0], &country(State::Unchecked), 0);
        assert_eq!(open.note.as_deref(), Some("Not fully checked."));
        w.places[0].key = "CAF".into();
        let old = unit_rows(&w.places[0], &country(State::Unchecked), 0);
        let note = "Outdated: these are the subdivisions from before a reform.";
        assert_eq!(old.note.as_deref(), Some(note));
    }

    #[test]
    fn sizes_and_sums() {
        assert_eq!([area(0.49), area(2.0), area(18_274.0)], ["0.49 km²", "2 km²", "18,274 km²"]);
        assert_eq!(money(30_769_700_000_000.0), "$30.8 trillion");
        assert_eq!(money(61_000_000.0), "$61 million");
    }
}
