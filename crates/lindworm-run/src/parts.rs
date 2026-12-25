use lindworm_sim::{Game, StateHasher};

/// The hash of each [part](Game::hash_parts) of a state, with its name.
pub fn part_hashes<G: Game>(game: &G) -> Vec<(&'static str, u64)> {
    let mut parts = Vec::new();
    game.hash_parts(&mut |name, part| {
        let mut hasher = StateHasher::new();
        part.hash_into(&mut hasher);
        parts.push((name, hasher.finish()));
    });
    parts
}

/// The hashes of all parts of many states, one after the other. Some parts, such as
/// particles, are only there while a game uses them, so they are found by their names and not
/// by their places. Where one is missing, its hash is 0.
#[derive(Default)]
pub struct PartLists {
    states: usize,
    lists: Vec<(&'static str, Vec<u64>)>,
}

impl PartLists {
    pub fn add<G: Game>(&mut self, game: &G) {
        for (name, hash) in part_hashes(game) {
            let known = self.lists.iter().position(|(known, _)| *known == name);
            let place = known.unwrap_or_else(|| {
                self.lists.push((name, Vec::new()));
                self.lists.len() - 1
            });
            let list = &mut self.lists[place].1;
            list.resize(self.states, 0);
            list.push(hash);
        }
        self.states += 1;
    }

    /// In the order in which they were seen first.
    pub fn names(&self) -> impl Iterator<Item = &'static str> {
        self.lists.iter().map(|(name, _)| *name)
    }

    /// The hash of this part in each state.
    pub fn list(&self, name: &str) -> impl Iterator<Item = u64> {
        let list = self.lists.iter().find(|(known, _)| *known == name);
        let list = list.map_or([].as_slice(), |(_, list)| list.as_slice());
        list.iter().copied().chain(std::iter::repeat(0)).take(self.states)
    }
}
