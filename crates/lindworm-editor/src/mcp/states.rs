//! Tells from which tick on a repeated run has another state, and in which parts of it.

use std::collections::BTreeMap;
use std::fmt::Write;

use super::tools::count;
use crate::runs::SavedRun;

/// How many ticks to name where a part of the state begins to differ.
const MOST_TICKS: usize = 5;

/// `repeated` is how many ticks have the same inputs in both.
pub fn compare_states(earlier: &SavedRun, name: &str, now: &SavedRun, repeated: u32) -> String {
    if earlier.hashes.is_empty() {
        return format!(" {name} was saved without hashes, so the states cannot be compared.");
    }
    let both = earlier.hashes.iter().zip(&now.hashes).take(repeated as usize + 1);
    let ticks = both.len().saturating_sub(1);
    let first = both.into_iter().position(|(old, new)| old != new);
    let mut text = match first {
        None if now.hashes.is_empty() => return String::new(),
        None => {
            return format!(
                " The state is the same on all {} that both have.",
                count(ticks, "tick")
            );
        }
        Some(0) => {
            let why = match (earlier.scene == now.scene, earlier.other_engine()) {
                (false, _) => "the scenes were changed",
                (true, None) => "a component is new, or has other fields or defaults now",
                (true, Some(_)) => {
                    "Lindworm is another version, or a component has other fields or defaults now"
                }
            };
            format!(" The state is another one from the start on, because {why}.")
        }
        Some(tick) => format!(" The first tick with another state is {tick}."),
    };
    if earlier.tables.is_empty() {
        text.push_str(" The run is older, so there is nothing about single components.");
    } else {
        text.push_str(&compare_components(earlier, now, repeated));
    }
    text
}

fn compare_components(earlier: &SavedRun, now: &SavedRun, repeated: u32) -> String {
    let mut differs: BTreeMap<usize, Vec<String>> = BTreeMap::new();
    let mut left_out = Vec::new();
    // First what has no component, because that is often where it starts. Runs of older
    // versions have nothing about it.
    for part in &now.parts {
        let old = earlier.parts.iter().find(|old| old.component == part.component);
        let tick = old.and_then(|old| old.first_difference(part));
        if let Some(tick) = tick.filter(|tick| *tick <= repeated as usize) {
            differs.entry(tick).or_default().push(part.component.clone());
        }
    }
    for table in &now.tables {
        let name = format!("`{}`", table.component);
        match earlier.tables.iter().find(|old| old.component == table.component) {
            None => left_out.push(format!("{name}, which is new")),
            Some(old) if !old.has_same_fields(table) => {
                left_out.push(format!("{name}, which has other fields now"));
            }
            Some(old) => {
                let tick = old.first_difference(table).filter(|tick| *tick <= repeated as usize);
                if let Some(tick) = tick {
                    differs.entry(tick).or_default().push(name);
                }
            }
        }
    }
    let mut text = String::new();
    let first = differs.iter().take(MOST_TICKS);
    let first = first.map(|(tick, names)| format!("{} from tick {tick} on", names.join(", ")));
    let first: Vec<String> = first.collect();
    if first.is_empty() {
        text.push_str(
            " No component has other values, so it is something else, such as a random number or \
             the log.",
        );
    } else {
        let _ = write!(text, " Other values: {}", first.join("; "));
        let rest: usize = differs.values().skip(MOST_TICKS).map(Vec::len).sum();
        if rest > 0 {
            let _ = write!(text, "; {rest} more later");
        }
        text.push('.');
    }
    if !left_out.is_empty() {
        let _ = write!(text, " Not compared: {}.", left_out.join("; "));
    }
    text
}

#[cfg(test)]
mod tests {
    use lindworm_link::TableHashes;
    use lindworm_world::{Body, Component, Field, Place};

    use super::*;
    use crate::runs::Player;

    fn run(scene: &str, hashes: &[u32], tables: &[(&str, &[Field], &[u16])]) -> SavedRun {
        let mut run = SavedRun::new(Player::Ai, 0, scene, &vec![Default::default(); 3]);
        run.hashes = hashes.to_vec();
        let tables =
            tables.iter().map(|(name, fields, hashes)| TableHashes::new(name, fields, hashes));
        run.tables = tables.collect();
        run
    }

    #[test]
    fn states_are_compared_where_the_log_says_nothing() {
        let old = run("", &[1, 2, 3, 4], &[]);
        let compared = |now: &SavedRun, repeated: u32| compare_states(&old, "ai-1", now, repeated);
        let told = compared(&run("", &[1, 2, 7, 8], &[]), 3);
        assert!(told.contains("The first tick with another state is 2."), "{told}");
        assert!(told.contains("nothing about single components"), "{told}");
        let told = compared(&run("", &[1, 2, 7, 8], &[]), 1);
        assert!(told.contains("the same on all 1 tick that"), "only what was repeated: {told}");
        let told = compared(&run("", &[1, 2, 3, 4], &[]), 3);
        assert!(told.contains("the same on all 3 ticks that"), "{told}");
        let told = compared(&run("", &[9, 9, 9, 9], &[]), 3);
        assert!(told.contains("from the start on, because a component is new"), "{told}");
        let told = compared(&run("level cave", &[9, 9, 9, 9], &[]), 3);
        assert!(told.contains("from the start on, because the scenes were changed"), "{told}");
        let mut other = old.clone();
        other.engine = "0.0.1".to_owned();
        let told = compare_states(&other, "you-1", &run("", &[9, 9, 9, 9], &[]), 3);
        assert!(told.contains("because Lindworm is another version, or"), "{told}");
        let told = compare_states(&run("", &[], &[]), "you-1", &old, 3);
        assert!(told.contains("you-1 was saved without hashes"), "{told}");
    }

    #[test]
    fn it_names_the_components_that_differ_first() {
        let (place, body) = (Place::FIELDS, Body::FIELDS);
        let old = [("place", place, [1, 1, 1, 1].as_slice()), ("body", body, &[5, 6, 7, 8])];
        let old = run("", &[1, 2, 3, 4], &old);
        let compared = |hashes: &[u32], tables: &[(&str, &[Field], &[u16])], repeated: u32| {
            compare_states(&old, "ai-1", &run("", hashes, tables), repeated)
        };
        let now = [("place", place, [1, 1, 1, 2].as_slice()), ("body", body, &[5, 6, 8, 8])];
        let told = compared(&[1, 2, 5, 6], &now, 3);
        assert!(told.ends_with(" `body` from tick 2 on; `place` from tick 3 on."), "{told}");
        let told = compared(&[1, 2, 5, 6], &now, 2);
        assert!(told.ends_with(" Other values: `body` from tick 2 on."), "{told}");

        // A new component changes the whole state, and says nothing about the others.
        let now = [
            ("glow", place, [0, 0, 0, 0].as_slice()),
            ("place", place, &[1, 1, 9, 1]),
            ("body", place, &[0, 0, 0, 0]),
        ];
        let told = compared(&[9, 9, 9, 9], &now, 3);
        assert!(told.contains("another one from the start on"), "{told}");
        assert!(told.contains("Other values: `place` from tick 2 on."), "{told}");
        assert!(
            told.ends_with(
                "Not compared: `glow`, which is new; `body`, which has other fields now."
            ),
            "{told}"
        );

        let same = [("place", place, [1, 1, 1, 1].as_slice()), ("body", body, &[5, 6, 7, 8])];
        let told = compared(&[1, 9, 9, 9], &same, 3);
        assert!(told.ends_with("something else, such as a random number or the log."), "{told}");
    }

    #[test]
    fn it_names_the_other_parts_of_the_state() {
        let with = |hashes: &[u32], log: &[u16], place: &[u16]| {
            let mut run = run("", hashes, &[("place", Place::FIELDS, place)]);
            run.parts = vec![TableHashes::new("log", &[], log)];
            run
        };
        let old = with(&[1, 2, 3, 4], &[0, 0, 0, 0], &[0, 0, 0, 0]);
        let now = with(&[1, 2, 7, 8], &[0, 0, 1, 1], &[0, 0, 0, 1]);
        let told = compare_states(&old, "ai-1", &now, 3);
        assert!(told.ends_with(" log from tick 2 on; `place` from tick 3 on."), "{told}");
    }

    #[test]
    fn a_long_list_is_cut() {
        let names: Vec<String> = (0..8).map(|number| format!("part{number}")).collect();
        let hashes: Vec<Vec<u16>> =
            (0..8).map(|number| (0..9).map(|tick| u16::from(tick > number)).collect()).collect();
        let with = |hashes: &dyn Fn(usize) -> Vec<u16>| {
            let mut run = run("", &[1; 9], &[]);
            let table =
                |(place, name): (usize, &String)| TableHashes::new(name, &[], &hashes(place));
            run.tables = names.iter().enumerate().map(table).collect();
            run
        };
        let (old, now) = (with(&|_| vec![0; 9]), with(&|place| hashes[place].clone()));
        let told = compare_components(&old, &now, 8);
        assert!(told.ends_with("`part4` from tick 5 on; 3 more later."), "{told}");
    }
}
