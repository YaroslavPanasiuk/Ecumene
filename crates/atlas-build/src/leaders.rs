//! Current leaders from Wikipedia's hand-maintained list, which is far fresher than Wikidata.

use std::collections::HashMap;
use std::path::Path;

use anyhow::{Result, ensure};

use crate::http;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Leaders {
    pub state: Option<String>,
    pub government: Option<String>,
}

const PAGE: &str = "https://en.wikipedia.org/w/index.php?title=List_of_current_heads_of_state_and_government&action=raw";

/// Leaders by the state's name on Wikipedia.
pub fn fetch(cache: &Path) -> Result<HashMap<String, Leaders>> {
    let page = http::daily(PAGE, cache, || http::get(PAGE))?;
    let all = parse(&String::from_utf8_lossy(&page));
    ensure!(
        all.len() > 190,
        "the list of leaders has only {} states; did its format change?",
        all.len()
    );
    Ok(all)
}

/// One cell of the table: who holds which of the two offices.
struct Cell {
    both: bool,
    rows: usize,
    small: bool,
    operational: bool,
    text: String,
}

pub fn parse(page: &str) -> HashMap<String, Leaders> {
    let page = without(&without(page, "<!--", "-->"), "{{efn", "}}");
    let mut out = HashMap::new();
    let mut state: Option<(String, Vec<Vec<Cell>>)> = None;
    let mut finish = |state: &mut Option<(String, Vec<Vec<Cell>>)>| {
        if let Some((name, rows)) = state.take() {
            // Rival governments have their own table further down.
            out.entry(name).or_insert_with(|| leaders(&rows));
        }
    };
    let mut depth = 0i32; // Of templates, so that lists inside a cell are not taken for cells.
    for line in page.lines() {
        let outside = depth <= 0;
        depth += line.matches("{{").count() as i32 - line.matches("}}").count() as i32;
        if !outside {
            continue;
        }
        if line.starts_with("|-") || line.starts_with("|}") {
            if let Some((_, rows)) = &mut state {
                rows.push(Vec::new());
            }
            if line.starts_with("|}") {
                finish(&mut state);
            }
        } else if line.starts_with('!') && line.contains("scope=\"row\"") {
            // The states that claim a disputed one follow in a second header cell of its first row.
            let follows =
                state.as_ref().is_some_and(|(_, rows)| rows.len() == 1 && rows[0].is_empty());
            if !follows {
                finish(&mut state);
                let flag = line.split_once("{{flag|").and_then(|(_, f)| f.split("}}").next());
                let flag = flag.unwrap_or_default();
                let shown = flag.split('|').find_map(|part| part.trim().strip_prefix("name="));
                // "Gambia, The" is only there to sort by.
                let shown = shown.filter(|name| !name.contains(", "));
                let name = shown.or(flag.split('|').next()).unwrap_or_default().trim();
                state = (!name.is_empty()).then(|| (name.to_string(), vec![Vec::new()]));
            }
        } else if let (Some(text), Some((_, rows))) = (line.strip_prefix('|'), &mut state)
            && let Some(row) = rows.last_mut()
        {
            row.push(cell(text));
        }
    }
    out
}

fn cell(source: &str) -> Cell {
    let span = |name: &str| {
        let (_, rest) = source.split_once(name)?;
        rest.trim_start_matches(['=', '"']).chars().next()?.to_digit(10).map(|n| n as usize)
    };
    Cell {
        both: span("colspan") == Some(2),
        rows: span("rowspan").unwrap_or(1),
        small: source.contains("{{small"),
        operational: source.contains("{{operational"),
        // A list of members has no holder of its own.
        text: if source.contains("{{smalldiv") { String::new() } else { source.to_string() },
    }
}

fn leaders(rows: &[Vec<Cell>]) -> Leaders {
    /// A name, and whether it is in small print.
    type Names = Vec<(String, bool)>;
    let mut columns: [Names; 2] = Default::default();
    let mut taken = [0usize; 2]; // Rows still covered by a cell from above.
    let mut shared = false;
    for row in rows {
        let mut column = 0;
        for cell in row {
            while column < 2 && taken[column] > 0 {
                column += 1;
            }
            if column == 2 {
                break;
            }
            let covers = if cell.both { 0..2 } else { column..column + 1 };
            column = covers.end;
            for c in covers.clone() {
                taken[c] = cell.rows;
            }
            let text = plain(&cell.text);
            let acting = text.starts_with("Acting President");
            // Party leaders and foreign overseers span both columns in blue.
            if cell.both && cell.operational && !acting {
                continue;
            }
            let Some(name) = holder(&text) else { continue };
            if cell.both && shared {
                // Below a leader who spans both: the head of government, unless the first is acting.
                if columns[1].iter().all(|(_, small)| !small) {
                    columns[1] = vec![(name, false)];
                }
                continue;
            }
            shared |= cell.both;
            for c in covers {
                columns[c].push((name.clone(), cell.small));
            }
        }
        taken = taken.map(|t| t.saturating_sub(1));
    }
    let [state, government] = columns.map(|names| {
        let main: Vec<&str> = names.iter().filter(|n| !n.1).map(|n| n.0.as_str()).collect();
        match names.first() {
            Some((first, true)) if main.is_empty() || shared => Some(first.clone()),
            _ => (!main.is_empty()).then(|| main.join(", ")),
        }
    });
    Leaders { state, government }
}

/// The name after the office, or the office itself for a council. `None` when vacant.
fn holder(text: &str) -> Option<String> {
    let name = text.split_once(" – ").map_or(text, |(_, name)| name).trim();
    let nobody = name.is_empty() || name.starts_with("''") || name.eq_ignore_ascii_case("vacant");
    (!nobody).then(|| name.to_string())
}

/// Removes cell attributes, templates, references and link targets, keeping what is displayed.
fn plain(source: &str) -> String {
    let mut text = without(source, "<ref", "</ref>");
    while let Some(start) = text.find("[[") {
        let Some(end) = text[start..].find("]]").map(|e| e + start) else { break };
        let shown = text[start + 2..end].rsplit('|').next().unwrap_or_default().to_string();
        text.replace_range(start..end + 2, &shown);
    }
    // What is left before the last bar is attributes and template names.
    let text = text.rsplit('|').next().unwrap_or_default().replace("}}", "");
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Removes every part from `open` to its matching `close`, minding nested templates.
fn without(text: &str, open: &str, close: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(start) = rest.find(open) {
        out.push_str(&rest[..start]);
        rest = &rest[start..];
        let end = if close == "}}" {
            template_end(rest)
        } else {
            let single = rest.find("/>").filter(|e| open == "<ref" && Some(*e) < rest.find('>'));
            single.map(|e| e + 2).or_else(|| rest.find(close).map(|e| e + close.len()))
        };
        rest = &rest[end.unwrap_or(rest.len())..];
    }
    out.push_str(rest);
    out
}

fn template_end(text: &str) -> Option<usize> {
    let mut depth = 0;
    let bytes = text.as_bytes();
    let mut i = 0;
    while i + 1 < bytes.len() {
        match &bytes[i..i + 2] {
            b"{{" => depth += 1,
            b"}}" => {
                depth -= 1;
                if depth == 0 {
                    return Some(i + 2);
                }
            }
            _ => {
                i += 1;
                continue;
            }
        }
        i += 2;
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn leaders(rows: &str) -> Leaders {
        let page = format!(
            "{{|class=\"wikitable\"\n|-\n!width=\"20%\" |State\n|- id=\"A\"\n{rows}\n|}}\n"
        );
        let mut all = parse(&page);
        assert_eq!(all.len(), 1, "{all:?}");
        all.remove("X").expect("the state X")
    }

    fn pair(rows: &str) -> (Option<String>, Option<String>) {
        let l = leaders(rows);
        (l.state, l.government)
    }

    fn some(a: &str, b: &str) -> (Option<String>, Option<String>) {
        (Some(a.into()), Some(b.into()))
    }

    #[test]
    fn two_people() {
        let rows = "!scope=\"row\" |{{flag|X}}\n|[[President of X|President]] – [[Ann Bee]]\n|{{success |align=left |[[Prime Minister of X|Prime Minister]] – [[Mohammad Mustafa (politician)|Mohammad Mustafa]]{{efn |name=Q}}}}";
        assert_eq!(pair(rows), some("Ann Bee", "Mohammad Mustafa"));
    }

    #[test]
    fn one_person_in_both_offices() {
        let rows = "!scope=\"row\" |{{flag|X|name=X, The}}\n|colspan=2 {{success |[[President of X|President]] – [[Irfaan Ali]]}}";
        assert_eq!(pair(rows), some("Irfaan Ali", "Irfaan Ali"));
    }

    #[test]
    fn representatives_of_the_monarch_are_left_out() {
        let rows = "!scope=\"row\" rowspan=2 |{{flag|X}}\n|[[Monarchy of X|King]] – [[Charles III]]{{efn |name=CIIIR}}\n|rowspan=2 {{success |align=left |[[PM|Prime Minister]] – [[Feleti Teo]]}}\n|-\n|{{small|[[Governor-General of X|Governor-General]] – [[Sam Mostyn]]}}";
        assert_eq!(pair(rows), some("Charles III", "Feleti Teo"));
    }

    #[test]
    fn joint_heads_of_state_are_all_named() {
        let rows = "!scope=\"row\" rowspan=4 |{{flag|X}}\n|[[C|Episcopal Co-Prince]] – [[Josep]]\n|rowspan=4 {{success |[[P|Prime Minister]] – [[Xavier]]}}\n|-\n|{{small|[[R|Representative]] – [[Eduard]]}}\n|-\n|[[C|French Co-Prince]] – [[Emmanuel Macron]]{{efn |name=FR |The [[President of France]] – same.}}\n|-\n|{{small|[[R|Representative]] – [[Patrick]]}}";
        assert_eq!(pair(rows), some("Josep, Emmanuel Macron", "Xavier"));
    }

    #[test]
    fn party_posts_and_overseers_are_left_out() {
        let rows = "!scope=\"row\" rowspan=2 |{{flag|X}}\n|colspan=2 {{operational |[[G|General Secretary]] – [[Xi]]}}\n|-\n|[[President of X|President]] – Xi Jinping{{efn |Note {{lang|zh|x}}.}}\n|{{success |align=left |[[P|Premier]] – [[Li Qiang]]}}";
        assert_eq!(pair(rows), some("Xi Jinping", "Li Qiang"));
    }

    #[test]
    fn councils_and_comments() {
        let rows = "!rowspan=3<!-- 4 --> scope=\"row\" |{{flag|X}}\n<!-- |-\n|colspan=2 |''TBD'' -->\n|{{success |[[Presidency of X|Presidency]]{{efn |Three members.}}}}\n|rowspan=2 |[[C|Chairwoman]] – [[Borjana Krišto]]\n|-\n|{{smalldiv|1={{Collapsible list\n|title=Members:\n|[[Someone]] – [[Else]]\n}}}}";
        assert_eq!(pair(rows), some("Presidency", "Borjana Krišto"));
    }

    #[test]
    fn vacancies_and_acting_holders() {
        let rows = "!scope=\"row\" |{{flag|X}}\n|{{success |align=left |[[P|President]] – ''Vacant''{{efn |Duties – [[Cabinet]].}}}}\n|{{operational |align=left |{{small|Acting [[M|Prime Minister]] – [[Alix]]}}}}";
        assert_eq!(pair(rows), (None, Some("Alix".into())));
        let rows = "!scope=\"row\" rowspan=2 |{{flag|X}}\n|colspan=2 {{operational |{{small|Acting President – [[Delcy]]}}}}\n|-\n|colspan=2 {{success |[[P|President]] – [[Nicolás]]}}";
        assert_eq!(pair(rows), some("Delcy", "Delcy"));
    }

    #[test]
    fn a_supreme_leader_above_a_president() {
        let rows = "!scope=\"row\" rowspan=2 |{{flag|X}}\n|colspan=2 {{success |[[L|Supreme Leader]]{{efn |Head.<ref name=\"auto\">C, 113</ref>}} – [[Khamenei]]}}\n|-\n|colspan=2 align=\"center\" |[[P|President]]{{efn |A<ref name=\"auto\"/>}} – [[Pezeshkian]]";
        assert_eq!(pair(rows), some("Khamenei", "Pezeshkian"));
    }

    #[test]
    fn rival_governments_further_down_are_ignored() {
        let table = |who: &str| {
            format!(
                "{{|\n|-\n!scope=\"row\" |{{{{flag|X}}}}\n|colspan=2 |[[P|President]] – [[{who}]]\n|}}\n"
            )
        };
        let all = parse(&(table("Holder") + "==Alternative governments==\n" + &table("Rival")));
        assert_eq!(all["X"].state.as_deref(), Some("Holder"));
    }

    #[test]
    fn second_header_column_is_not_the_state() {
        let rows = "!scope=\"row\" |{{flag|X (country)|name=X}}\n!scope=\"row\" |{{flag|Serbia}}\n|[[P|President]] – [[Ann]]\n|[[M|Prime Minister]] – [[Bo]]";
        assert_eq!(pair(rows), some("Ann", "Bo"));
    }
}
