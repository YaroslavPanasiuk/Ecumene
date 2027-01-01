//! Which place is in which continent. Places are sorted by where they are, not by who owns them.
//! This is not part of the world file, because files that people already have do not know about it.

use serde::{Deserialize, Serialize};

use crate::model::{Place, PlaceId, World};

/// Stored by number, so the order must stay.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Continent {
    Africa,
    Antarctica,
    Asia,
    Europe,
    NorthAmerica,
    Oceania,
    SouthAmerica,
}

impl Continent {
    pub const ALL: [Self; 7] = [
        Self::Africa,
        Self::Antarctica,
        Self::Asia,
        Self::Europe,
        Self::NorthAmerica,
        Self::Oceania,
        Self::SouthAmerica,
    ];

    /// Those to choose from. Antarctica has no subdivisions.
    pub fn offered(has_units: bool) -> &'static [Self] {
        const DIVIDED: [Continent; 6] = [
            Continent::Africa,
            Continent::Asia,
            Continent::Europe,
            Continent::NorthAmerica,
            Continent::Oceania,
            Continent::SouthAmerica,
        ];
        if has_units { &DIVIDED } else { &Self::ALL }
    }

    /// The name used in settings.
    pub fn id(self) -> &'static str {
        match self {
            Self::Africa => "africa",
            Self::Antarctica => "antarctica",
            Self::Asia => "asia",
            Self::Europe => "europe",
            Self::NorthAmerica => "north-america",
            Self::Oceania => "oceania",
            Self::SouthAmerica => "south-america",
        }
    }

    pub fn from_id(id: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|c| c.id() == id)
    }

    /// The keys of its places. Some places are in two continents.
    pub fn keys(self) -> &'static [&'static str] {
        match self {
            Self::Africa => AFRICA,
            Self::Antarctica => ANTARCTICA,
            Self::Asia => ASIA,
            Self::Europe => EUROPE,
            Self::NorthAmerica => NORTH_AMERICA,
            Self::Oceania => OCEANIA,
            Self::SouthAmerica => SOUTH_AMERICA,
        }
    }

    pub fn has(self, key: &str) -> bool {
        self.keys().contains(&key)
    }
}

/// The places of all chosen continents, each once, in the world's order.
pub fn places_in(world: &World, chosen: &[Continent]) -> Vec<PlaceId> {
    let places = world.places.iter().filter(|p| chosen.iter().any(|c| c.has(&p.key)));
    places.map(|p| p.id).collect()
}

/// A box around the chosen continents. Places that are also in another continent are left out where
/// possible, so that Russia does not shrink Europe. States of an earlier year that are in no continent count
/// for all of them.
pub fn view_box(world: &World, chosen: &[Continent]) -> [f32; 4] {
    let has = |c: &Continent, p: &Place| match &p.past {
        Some(past) => past.continents.is_empty() || past.continents.contains(c),
        None => c.has(&p.key),
    };
    let is_in = |p: &&Place| chosen.iter().any(|c| has(c, p));
    let only_in = |p: &&Place| Continent::ALL.iter().all(|c| chosen.contains(c) || !has(c, p));
    let around = |places: Vec<&Place>| {
        places
            .iter()
            .map(|p| p.shape.main_part())
            .reduce(|a, b| [a[0].min(b[0]), a[1].min(b[1]), a[2].max(b[2]), a[3].max(b[3])])
    };
    around(world.places.iter().filter(is_in).filter(only_in).collect())
        .or_else(|| around(world.places.iter().filter(is_in).collect()))
        .unwrap_or_default()
}

#[rustfmt::skip]
const AFRICA: &[&str] = &[
    "AGO", "BDI", "BEN", "BFA", "BRT", "BWA", "CAF", "CIV", "CMR", "COD", "COG", "COM", "CPV",
    "DJI", "DZA", "EGY", "ERI", "ESH", "ETH", "GAB", "GHA", "GIN", "GMB", "GNB", "GNQ", "KEN",
    "LBR", "LBY", "LSO", "MAR", "MDG", "MLI", "MOZ", "MRT", "MUS", "MWI", "MYT", "NAM", "NER",
    "NGA", "REU", "RWA", "SDN", "SEN", "SHN", "SLE", "SOM", "SSD", "STP", "SWZ", "SYC", "TCD",
    "TGO", "TUN", "TZA", "UGA", "ZAF", "ZMB", "ZWE",
];

#[rustfmt::skip]
const ANTARCTICA: &[&str] = &[
    "ATA", "ATF", "BVT", "HMD",
];

#[rustfmt::skip]
const ASIA: &[&str] = &[
    "AFG", "ARE", "ARM", "AZE", "BGD", "BHR", "BRN", "BTN", "CHN", "CYP", "EGY", "ESB", "GEO",
    "HKG", "IDN", "IND", "IOT", "IRN", "IRQ", "ISR", "JOR", "JPN", "KAZ", "KGZ", "KHM", "KOR",
    "KWT", "LAO", "LBN", "LKA", "MAC", "MDV", "MMR", "MNG", "MYS", "NPL", "OMN", "PAK", "PGA",
    "PHL", "PRK", "PSE", "QAT", "RUS", "SAU", "SCR", "SGP", "SYR", "THA", "TJK", "TKM", "TLS",
    "TUR", "TWN", "UZB", "VNM", "WSB", "YEM",
];

#[rustfmt::skip]
const EUROPE: &[&str] = &[
    "ALA", "ALB", "AND", "ARM", "AUT", "AZE", "BEL", "BGR", "BIH", "BLR", "CHE", "CYP", "CZE",
    "DEU", "DNK", "ESB", "ESP", "EST", "FIN", "FRA", "FRO", "GBR", "GEO", "GGY", "GIB", "GRC",
    "HRV", "HUN", "IMN", "IRL", "ISL", "ITA", "JEY", "KAZ", "KOS", "LIE", "LTU", "LUX", "LVA",
    "MCO", "MDA", "MKD", "MLT", "MNE", "NLD", "NOR", "POL", "PRT", "ROU", "RUS", "SJM", "SMR",
    "SRB", "SVK", "SVN", "SWE", "TUR", "UKR", "VAT", "WSB",
];

#[rustfmt::skip]
const NORTH_AMERICA: &[&str] = &[
    "ABW", "AIA", "ATG", "BES", "BHS", "BJN", "BLM", "BLZ", "BMU", "BRB", "CAN", "CLP", "CRI",
    "CUB", "CUW", "CYM", "DMA", "DOM", "GLP", "GRD", "GRL", "GTM", "HND", "HTI", "JAM", "KNA",
    "LCA", "MAF", "MEX", "MSR", "MTQ", "NIC", "PAN", "PRI", "SER", "SLV", "SPM", "SXM", "TCA",
    "TTO", "USA", "USG", "VCT", "VGB", "VIR",
];

#[rustfmt::skip]
const OCEANIA: &[&str] = &[
    "ASM", "ATC", "AUS", "CCK", "COK", "CSI", "CXR", "FJI", "FSM", "GUM", "IDN", "KIR", "MHL",
    "MNP", "NCL", "NFK", "NIU", "NRU", "NZL", "PCN", "PLW", "PNG", "PYF", "SLB", "TKL", "TON",
    "TUV", "UMI", "VUT", "WLF", "WSM",
];

#[rustfmt::skip]
const SOUTH_AMERICA: &[&str] = &[
    "ARG", "BOL", "BRA", "CHL", "COL", "ECU", "FLK", "GUF", "GUY", "PER", "PRY", "SGS", "SUR",
    "URY", "VEN",
];
