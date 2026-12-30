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
    let catalog = catalogs.of(setup.year);
    played.retain(|other| !catalog.same_game(other, setup));
    played
}

/// The games that can be played now, except those that are always offered.
pub fn shown(played: &[Setup], catalogs: &Catalogs, progress: &Progress) -> Vec<Setup> {
    let is_offered = |setup: &&Setup| {
        !catalogs.of(setup.year).is_ready_made(setup) && is_playable(catalogs, setup, progress)
    };
    played.iter().filter(is_offered).cloned().collect()
}

/// Whether a game has any questions now.
fn is_playable(catalogs: &Catalogs, setup: &Setup, progress: &Progress) -> bool {
    let has_map = setup.year.is_none_or(|year| catalogs.years().contains(&year));
    has_map && !catalogs.of(setup.year).asked(setup, progress).is_empty()
}

#[cfg(test)]
mod tests {
    use atlas_core::continents::Continent;
    use atlas_core::format::decode;
    use atlas_core::lists::CountryList;
    use atlas_core::ready::Ready;
    use atlas_core::setup::{Pick, Topic};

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
