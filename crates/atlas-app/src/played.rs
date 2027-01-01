//! The set of games that were played, to play them again.

use atlas_core::progress::Progress;
use atlas_core::setup::Setup;

use crate::store::Catalogs;

/// Puts a game at the top. The same game is not kept twice.
pub fn add(mut played: Vec<Setup>, setup: &Setup, catalogs: &Catalogs) -> Vec<Setup> {
    played = without(played, setup, catalogs);
    played.insert(0, setup.clone());
    played
}

pub fn without(mut played: Vec<Setup>, setup: &Setup, catalogs: &Catalogs) -> Vec<Setup> {
    played.retain(|other| !catalogs.same_game(other, setup));
    played
}

/// The games that can be played now, except those that are always offered.
pub fn shown(played: &[Setup], catalogs: &Catalogs, progress: &Progress) -> Vec<Setup> {
    let is_offered = |setup: &&Setup| {
        !catalogs.of(setup).is_ready_made(setup) && is_playable(catalogs, setup, progress)
    };
    played.iter().filter(is_offered).cloned().collect()
}

/// Whether a game has any questions now.
fn is_playable(catalogs: &Catalogs, setup: &Setup, progress: &Progress) -> bool {
    let has_year = setup.year.is_none_or(|year| catalogs.years().contains(&year));
    let has_map = setup.has_units() || has_year;
    has_map && !catalogs.of(setup).asked(setup, progress).is_empty()
}

#[cfg(test)]
mod tests {
    use atlas_core::continents::Continent;
    use atlas_core::format::decode;
    use atlas_core::lists::CountryList;
    use atlas_core::ready::Ready;
    use atlas_core::setup::{Pick, Playable, Topic};

    use super::*;

    /// Without old maps.
    fn catalogs() -> Catalogs {
        let world = decode(&crate::store::bundled()).unwrap();
        Catalogs::new(&world, &[])
    }

    /// The usual game with another number of lives, so that it is another game.
    fn game(lives: u32) -> Setup {
        Setup { lives: Some(lives), ..Ready::World.setup() }
    }

    #[test]
    fn playing_again_moves_to_the_top() {
        let catalogs = catalogs();
        let mut played = vec![];
        let again = Setup { limit: Some(100_000), ..game(2) };
        for setup in [&game(2), &game(3), &again] {
            played = add(played, setup, &catalogs);
        }
        assert_eq!(played, [again, game(3)]);
    }

    #[test]
    fn ready_made_games_are_not_shown() {
        let played = [Ready::World.setup(), game(3), Ready::Mistakes.setup()];
        assert_eq!(shown(&played, &catalogs(), &Progress::default()), [game(3)]);
    }

    /// A game about units of one country, or of a continent if there is none.
    fn units_of(country: Option<&str>, continent: Continent) -> Setup {
        let topics = vec![Topic::Subdivision];
        let continents = vec![continent];
        Setup { topics, continents, country: country.map(Into::into), ..Ready::World.setup() }
    }

    fn counted() -> Catalogs {
        let playable = |key: &str| Playable {
            key: key.into(),
            is_checked: true,
            units: vec![format!("{key}-1"), format!("{key}-2")],
        };
        catalogs().with_units(&[playable("FRA"), playable("KEN")])
    }

    #[test]
    fn games_about_units_wait_until_they_are_counted() {
        let games =
            [units_of(Some("FRA"), Continent::Europe), units_of(Some("XXX"), Continent::Asia)];
        let progress = Progress::default();
        assert_eq!(shown(&games, &catalogs(), &progress), []);
        assert_eq!(shown(&games, &counted(), &progress), [games[0].clone()]);
        let stale = Setup { year: Some(1914), ..games[0].clone() };
        let found = shown(std::slice::from_ref(&stale), &counted(), &progress);
        assert_eq!(found, [stale], "it needs no old map");
        let kept = add(games.to_vec(), &game(3), &counted());
        assert!(kept.contains(&games[1]), "it stays in the set");
    }

    #[test]
    fn uncounted_games_about_units_are_only_the_same_if_equal() {
        let [europe, africa] = [Continent::Europe, Continent::Africa].map(|c| units_of(None, c));
        let uncounted = catalogs();
        let played = add(vec![europe.clone()], &africa, &uncounted);
        assert_eq!(played, [africa.clone(), europe.clone()]);
        assert_eq!(add(played.clone(), &africa, &uncounted), played, "not kept twice");
        assert_eq!(without(played, &africa, &uncounted), std::slice::from_ref(&europe));
        assert_eq!(uncounted.key(&europe), None, "no best score either");
        let counted = counted();
        assert_ne!(counted.key(&europe), counted.key(&africa));
        let limited = Setup { limit: Some(100), ..europe.clone() };
        assert_eq!(add(vec![europe], &limited, &counted), [limited]);
    }

    #[test]
    fn a_game_without_questions_is_hidden() {
        let mistakes = Setup { pick: Pick::Mistakes, ..Ready::World.setup() };
        let old = Setup { year: Some(1914), ..game(3) };
        let nowhere = Setup {
            topics: vec![Topic::Capital],
            continents: vec![Continent::Antarctica],
            list: CountryList::UnMembers,
            ..game(3)
        };
        let played = [mistakes.clone(), old, nowhere];
        let mut progress = Progress::default();
        assert_eq!(shown(&played, &catalogs(), &progress), []);
        progress.note("find-places:FRA", false, 0);
        assert_eq!(shown(&played, &catalogs(), &progress), [mistakes], "there again");
    }
}
