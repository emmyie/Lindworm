//! Shares the faults out among several computers, so that all of them are done at about the
//! same time. Building a test program takes longer than most faults, so those that need the
//! same program stay together.

use std::cmp::Reverse;
use std::collections::BTreeMap;

use crate::fault::{Fault, Notice};

/// About how many seconds something takes on GitHub's computers. The tool prints how long it
/// really was. If these are far off, all faults are still planted, but some parts take longer.
#[derive(Clone, Copy)]
struct Cost {
    /// To build the program for the first time, and to run it without a fault.
    first: u32,
    /// To build it with a fault, and to run it again.
    each: u32,
}

/// The program that has to notice a fault, in words, and what it costs.
fn program(fault: &Fault) -> (String, Cost) {
    let words = match &fault.notice {
        Notice::Script(script) => return (script.clone(), Cost { first: 0, each: 0 }),
        Notice::Test { place, .. } | Notice::Lint { place, .. } | Notice::Program(place) => {
            place.join(" ")
        }
    };
    let (first, each) = match words.as_str() {
        "-p lindworm-editor --lib" => (150, 42),
        "--manifest-path games/arena/Cargo.toml" => (60, 15),
        "-p lindworm --test link" => (60, 10),
        "-p lindworm-world --lib" => (30, 6),
        _ => (15, 3),
    };
    (words, Cost { first, each })
}

/// All faults that need the same program.
struct Group {
    cost: Cost,
    faults: Vec<Fault>,
}

impl Group {
    fn seconds(&self) -> u32 {
        self.cost.first + self.cost.each * self.faults.len() as u32
    }

    /// Splits it into pieces that take no longer than `limit`, if one fault does not either.
    /// Each piece builds the program again.
    fn split(self, limit: u32) -> Vec<Group> {
        let Group { cost, faults } = self;
        let space = limit.saturating_sub(cost.first).checked_div(cost.each);
        let most = space.map_or(faults.len(), |space| space.max(1) as usize);
        let pieces = faults.len().div_ceil(most);
        let size = faults.len().div_ceil(pieces);
        faults.chunks(size).map(|piece| Group { cost, faults: piece.to_vec() }).collect()
    }
}

/// Which faults each part plants. All computers have to come to the same answer.
pub fn share(faults: Vec<Fault>, parts: usize) -> Vec<Vec<Fault>> {
    let mut groups: BTreeMap<String, Group> = BTreeMap::new();
    for fault in faults {
        let (name, cost) = program(&fault);
        let group = groups.entry(name).or_insert(Group { cost, faults: Vec::new() });
        group.faults.push(fault);
    }
    // Pieces may be a little longer than their share, or too much would be built twice.
    let share = groups.values().map(Group::seconds).sum::<u32>() / parts as u32;
    let limit = share + share / 4;
    let mut pieces: Vec<Group> =
        groups.into_values().flat_map(|group| group.split(limit)).collect();
    // The long ones come first, and the short ones then fill the gaps.
    pieces.sort_by_key(|piece| Reverse(piece.seconds()));
    let mut shared = vec![(0, Vec::new()); parts];
    for piece in pieces {
        if let Some((seconds, faults)) = shared.iter_mut().min_by_key(|(seconds, _)| *seconds) {
            *seconds += piece.seconds();
            faults.extend(piece.faults);
        }
    }
    shared.into_iter().map(|(_, faults)| faults).collect()
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;
    use std::path::Path;

    use super::*;
    use crate::fault::read_all;

    fn all() -> Vec<Fault> {
        read_all(&Path::new(env!("CARGO_MANIFEST_DIR")).join("planted")).unwrap()
    }

    #[test]
    fn every_fault_is_in_one_part() {
        let names = |faults: &[Fault]| -> Vec<String> {
            let mut names: Vec<String> = faults.iter().map(|fault| fault.name.clone()).collect();
            names.sort();
            names
        };
        for parts in [1, 3, 8, 500] {
            let shared = share(all(), parts);
            assert_eq!(shared.len(), parts);
            assert_eq!(names(&shared.concat()), names(&all()));
        }
    }

    #[test]
    fn no_part_takes_much_longer_and_few_build_the_same() {
        let shared = share(all(), 8);
        let programs = |faults: &Vec<Fault>| -> BTreeSet<String> {
            faults.iter().map(|fault| program(fault).0).collect()
        };
        let seconds = shared.iter().map(|faults| {
            let first = |name: &String| {
                let fault = faults.iter().find(|fault| program(fault).0 == *name).unwrap();
                program(fault).1.first
            };
            let each = faults.iter().map(|fault| program(fault).1.each).sum::<u32>();
            each + programs(faults).iter().map(first).sum::<u32>()
        });
        let seconds: Vec<u32> = seconds.collect();
        let average = seconds.iter().sum::<u32>() / 8;
        assert!(seconds.iter().all(|part| *part < average * 5 / 4), "{seconds:?}");
        let with = |name: &str| shared.iter().filter(|it| programs(it).contains(name)).count();
        assert!(with("--manifest-path games/arena/Cargo.toml") <= 2);
        assert!(with("-p lindworm-editor --lib") <= 2);
    }
}
