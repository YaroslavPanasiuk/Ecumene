//! Games that start without choosing anything.

use crate::continents::Continent;
use crate::geography::Group;
use crate::lists::CountryList;
use crate::setup::{Pick, Setup, Topic};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ready {
    /// Every open mistake on today's map.
    Mistakes,
    World,
    Flags,
    Capitals,
}

impl Ready {
    pub const ALL: [Self; 4] = [Self::Mistakes, Self::World, Self::Flags, Self::Capitals];

    /// With the rules that games have unless others are chosen, so that they share their best scores.
    pub fn setup(self) -> Setup {
        let topic = match self {
            Self::Mistakes | Self::World => Topic::Location,
            Self::Flags => Topic::Flag,
            Self::Capitals => Topic::Capital,
        };
        let usual = Setup {
            topics: vec![topic],
            list: CountryList::Iso,
            continents: Continent::ALL.to_vec(),
            country: None,
            limit: None,
            gray_out: true,
            famous: true,
            year: None,
            seconds: None,
            lives: Some(1),
            repeat: false,
            pick: Pick::Random,
        };
        match self {
            Self::Mistakes => Setup {
                topics: Topic::COUNTRIES.into_iter().chain(Group::ALL.map(Topic::Nature)).collect(),
                list: CountryList::Everything,
                famous: false,
                pick: Pick::Mistakes,
                ..usual
            },
            _ => usual,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fixtures::playable_world;
    use crate::progress::Progress;
    use crate::setup::Catalog;
    use crate::thing::Thing;

    #[test]
    fn ready_games_use_the_usual_rules() {
        let games = [
            (Ready::World, Topic::Location),
            (Ready::Flags, Topic::Flag),
            (Ready::Capitals, Topic::Capital),
        ];
        for (ready, topic) in games {
            let expected = Setup {
                topics: vec![topic],
                list: CountryList::Iso,
                continents: Continent::ALL.to_vec(),
                country: None,
                limit: None,
                gray_out: true,
                famous: true,
                year: None,
                seconds: None,
                lives: Some(1),
                repeat: false,
                pick: Pick::Random,
            };
            assert_eq!(ready.setup(), expected);
        }
    }

    #[test]
    fn ready_games_have_no_units() {
        assert!(Ready::ALL.iter().all(|ready| !ready.setup().has_units()));
    }

    #[test]
    fn mistakes_are_all_there() {
        let mut world = playable_world();
        world.places[0].key = "KEN".into();
        world.places[1].key = "KOS".into();
        world.places[1].status = crate::model::Status::PartlyRecognised;
        assert!(!CountryList::Iso.has(&world.places[1]));
        world.features[4].rank = 9;
        let sea = format!("{}:{}", Group::Seas.id(), world.features[4].key);
        let mut progress = Progress::default();
        for id in ["find-places:KOS", &sea] {
            progress.note(id, false, 0);
        }
        progress.note("find-places:KEN", true, 0);
        let asked = |progress: &Progress| {
            let asked = Catalog::new(&world).asked(&Ready::Mistakes.setup(), progress);
            asked.into_iter().map(|(thing, _)| thing).collect::<Vec<_>>()
        };
        let sea_id = Thing::Feature(crate::geography::FeatureId(4));
        assert_eq!(asked(&progress), [Thing::Place(world.places[1].id), sea_id]);
        for _ in 0..3 {
            progress.note("find-places:KOS", true, 0);
        }
        assert_eq!(asked(&progress), [sea_id]);
    }
}
