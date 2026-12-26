//! Splits up pushes, so that several threads can work on them.
//!
//! Two pushes on the same mover have to be worked out one after the other. So each gets a color
//! that no other push on its movers has. All of one color can then be done at the same time, in
//! any order, and nothing depends on how many threads there are. This is how Box2D does it, see
//! <https://box2d.org/posts/2024/08/simd-matters/>.

use alloc::vec::Vec;
use core::ops::Range;

use super::list::List;

/// Things in a heap need less than ten. What finds no color any more is something with very
/// many others around it, whose pushes can only be done one after the other anyway.
const COLORS: u32 = 24;

/// Groups of pushes in blocks, and the blocks in colors.
#[derive(Default)]
pub struct Colored {
    /// Each block has its groups in their order.
    pub blocks: Vec<Vec<Range<u32>>>,
    /// How many blocks each color has. The last color is for all that found none, which is one
    /// block and so stays with one thread.
    pub counts: Vec<u32>,
}

/// Colors groups of things that are next to each other in a list. Each comes with the movers
/// that it pushes. A block is full once it has `size` things.
pub fn colored(
    groups: impl Iterator<Item = (Range<u32>, [Option<u32>; 2])>,
    movers: u32,
    size: u32,
) -> Colored {
    // A bit for each color that a mover has already.
    let mut used: List<u32> = (0..movers).map(|_| 0).collect();
    let mut colors: List<Vec<Vec<Range<u32>>>> = (0..=COLORS).map(|_| Vec::new()).collect();
    let mut filled: List<u32> = (0..=COLORS).map(|_| size).collect();
    for (group, pushed) in groups {
        let taken = pushed.iter().flatten().fold(0, |taken, mover| taken | used[*mover]);
        let color = taken.trailing_ones().min(COLORS);
        for mover in pushed.into_iter().flatten().filter(|_| color < COLORS) {
            used[mover] |= 1 << color;
        }
        if filled[color] >= size && (color < COLORS || colors[color].is_empty()) {
            colors[color].push(Vec::new());
            filled[color] = 0;
        }
        filled[color] += group.end - group.start;
        if let Some(block) = colors[color].last_mut() {
            block.push(group);
        }
    }
    let mut all = Colored::default();
    for blocks in colors.take().filter(|blocks| !blocks.is_empty()) {
        all.counts.push(blocks.len() as u32);
        all.blocks.extend(blocks);
    }
    all
}

#[cfg(test)]
mod tests {
    use lindworm_sim::Rng;

    use super::*;

    /// Everything is there once, and nothing meets within a color.
    #[test]
    fn no_color_has_a_mover_twice() {
        let mut rng = Rng::new(1, 1);
        let mut rest = 0;
        for round in 0..200 {
            // Few movers have many neighbors each, and need more colors than there are.
            let movers = 1 + rng.below(if round % 2 == 0 { 5 } else { 300 });
            let mut start = 0;
            let groups: Vec<(Range<u32>, [Option<u32>; 2])> = (0..rng.below(400))
                .map(|_| {
                    let group = start..start + 1 + rng.below(4);
                    start = group.end;
                    let mut mover = || (rng.below(5) > 0).then(|| rng.below(movers));
                    (group, [mover(), mover()])
                })
                .collect();
            let Colored { blocks, counts } = colored(groups.iter().cloned(), movers, 8);
            assert_eq!(counts.iter().sum::<u32>(), blocks.len() as u32);
            let mut all: Vec<Range<u32>> = blocks.iter().flatten().cloned().collect();
            all.sort_by_key(|group| group.start);
            assert!(all.iter().eq(groups.iter().map(|(group, _)| group)));

            let mut blocks = blocks.iter();
            for count in counts {
                let mut pushed = Vec::new();
                for block in blocks.by_ref().take(count as _) {
                    for group in block {
                        let known = groups.iter().find(|(other, _)| other == group);
                        let [a, b] = known.unwrap().1;
                        pushed.extend(a);
                        pushed.extend(b.filter(|b| Some(*b) != a));
                    }
                }
                let all = pushed.len();
                pushed.sort();
                pushed.dedup();
                let is_rest = all > pushed.len();
                assert!(!is_rest || count == 1);
                rest += u32::from(is_rest);
            }
        }
        assert!(rest > 10, "{rest}");
    }
}
