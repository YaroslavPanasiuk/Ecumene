//! Prepares what the monthly job publishes.

use std::fmt::Write;

use atlas_core::format::{FORMAT_VERSION, Manifest};
use atlas_core::model::World;

use crate::checks::Problem;
use crate::http::sha256_hex;

pub const PUBLISH: u8 = 0;
/// Some conflicts kept their earlier state.
pub const PUBLISH_WITH_PROBLEMS: u8 = 3;
pub const DO_NOT_PUBLISH: u8 = 1;

pub fn exit_code(problems: &[Problem]) -> u8 {
    if problems.iter().any(|p| matches!(p, Problem::Fatal { .. })) {
        DO_NOT_PUBLISH
    } else if problems.is_empty() {
        PUBLISH
    } else {
        PUBLISH_WITH_PROBLEMS
    }
}

pub fn manifest(file: &[u8], version: &str) -> Manifest {
    let releases = "https://github.com/YaroslavPanasiuk/Ecumene/releases/download";
    Manifest {
        format: FORMAT_VERSION,
        data_version: version.to_string(),
        url: format!("{releases}/data-{version}/world.ecu"),
        sha256: sha256_hex(file),
        size: file.len() as u64,
    }
}

/// What the owner reads, in Markdown.
pub fn report(world: &World, problems: &[Problem]) -> String {
    let mut text = format!(
        "Map data {}: {} places, {} disputes, {} conflicts.\n",
        world.data_version,
        world.places.len(),
        world.disputes.len(),
        world.conflicts.len()
    );
    if !problems.is_empty() {
        text += if exit_code(problems) == DO_NOT_PUBLISH {
            "\nThe checks failed, so nothing was published:\n\n"
        } else {
            "\nPublished, but these conflicts keep their earlier state:\n\n"
        };
        for p in problems {
            let _ = writeln!(text, "- `{}`: {}", p.id(), p.message());
        }
        let ids: Vec<_> = problems.iter().map(Problem::id).collect();
        text += "\nIf a change is real, run the workflow again with the ids to approve:\n\n";
        let _ = writeln!(text, "```\n{}\n```", ids.join(" "));
        text += "\nOtherwise fix the files in `data/`.\n";
    }
    let lost = world.places.iter().filter(|p| p.facts.capital.is_some() && p.capital_at.is_none());
    let lost: Vec<&str> = lost.map(|p| p.name.as_str()).collect();
    if !lost.is_empty() {
        let _ = writeln!(text, "\nCapitals without a position: {}.", lost.join(", "));
    }
    text += "\nConflict areas are adapted from Wikipedia (CC BY-SA 4.0), borders from Natural Earth \
             (public domain) and facts from Wikidata (CC0).\n";
    text
}

/// Today's date, or something that sorts after the previous version if there was one today already.
pub fn next_version(previous: Option<&str>, today: &str) -> String {
    match previous {
        Some(previous) if previous >= today => {
            let Some((date, count)) = previous.split_once('.') else {
                return format!("{previous}.2");
            };
            // Versions are compared as text, so 9 is followed by 91.
            match count.parse::<u32>() {
                Ok(n) if n % 10 != 9 => format!("{date}.{}", n + 1),
                _ => format!("{previous}1"),
            }
        }
        _ => today.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use atlas_core::fixtures::tiny_world;

    fn fatal() -> Problem {
        Problem::Fatal { id: "population:NER".into(), message: "Niger shrank.".into() }
    }

    fn conflict() -> Problem {
        let message = "Sudan: the area changed.".into();
        Problem::Conflict { key: "sudan".into(), id: "area:sudan".into(), message }
    }

    #[test]
    fn exit_codes() {
        assert_eq!(exit_code(&[]), PUBLISH);
        assert_eq!(exit_code(&[conflict()]), PUBLISH_WITH_PROBLEMS);
        assert_eq!(exit_code(&[conflict(), fatal()]), DO_NOT_PUBLISH);
        assert_eq!((PUBLISH, PUBLISH_WITH_PROBLEMS, DO_NOT_PUBLISH), (0, 3, 1));
    }

    #[test]
    fn the_manifest_describes_the_file() {
        let m = manifest(b"abc", "2027-01-01");
        assert_eq!(m.sha256, "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
        assert_eq!((m.format, m.size, m.data_version.as_str()), (1, 3, "2027-01-01"));
        let url = "https://github.com/YaroslavPanasiuk/Ecumene/releases/download/data-2027-01-01/world.ecu";
        assert_eq!(m.url, url);
    }

    #[test]
    fn the_report_lists_capitals_without_a_position() {
        let mut w = tiny_world();
        assert!(!report(&w, &[]).contains("without a position"));
        w.places[1].capital_at = None;
        w.places[2].capital_at = None;
        w.places[2].facts.capital = None;
        let text = report(&w, &[]);
        assert!(text.contains("Capitals without a position: Enclavia.\n"), "{text}");
    }

    #[test]
    fn the_report_says_how_to_approve_each_problem() {
        let text = report(&tiny_world(), &[fatal(), conflict()]);
        assert!(text.contains("`population:NER`: Niger shrank."), "{text}");
        assert!(text.contains("`area:sudan`: Sudan: the area changed."), "{text}");
        assert!(text.contains("```\npopulation:NER area:sudan\n```"), "{text}");
        assert!(text.contains("nothing was published"), "{text}");
        let text = report(&tiny_world(), &[conflict()]);
        assert!(text.contains("keep their earlier state"), "{text}");
        assert!(!text.contains("nothing was published"), "{text}");
        assert!(!report(&tiny_world(), &[]).contains("approve"));
    }

    #[test]
    fn every_version_is_newer_than_the_last() {
        assert_eq!(next_version(Some("2026-12-01"), "2027-01-01"), "2027-01-01");
        assert_eq!(next_version(None, "2027-01-01"), "2027-01-01");
        assert_eq!(next_version(Some("2027-01-01"), "2027-01-01"), "2027-01-01.2");
        assert_eq!(next_version(Some("2027-01-01.2"), "2027-01-01"), "2027-01-01.3");
        assert_eq!(next_version(Some("2027-01-01.9"), "2027-01-01"), "2027-01-01.91");
        assert!("2027-01-01.91" > "2027-01-01.9" && "2027-01-02" > "2027-01-01.91");
    }
}
