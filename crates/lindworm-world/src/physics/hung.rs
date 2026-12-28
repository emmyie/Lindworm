//! Looks hinges up without going through all of them. All of it is made anew in each
//! tick, because anything kept for the next one would be state.

use lindworm_sim::{EntityId, Table, Vec2};

use super::list::List;
use super::touches::{Hold, HoldKind};

/// The hold of this hinge or rail from the tick before. Holds are in the order of their
/// objects and then of their kinds, and an object has at most one of each.
pub fn kept(
    before: &[Hold],
    object: EntityId,
    kind: HoldKind,
    to: Option<EntityId>,
    at: Vec2,
) -> Option<&Hold> {
    let wanted = (object, kind);
    let place = before.binary_search_by_key(&wanted, |hold| (hold.object, hold.kind)).ok()?;
    before.get(place).filter(|hold| (hold.to, hold.at) == (to, at))
}

/// An object, and its mover if it has a body of its own.
type End = (EntityId, Option<u32>);

/// What each mover hangs on and does not hit. A mover has one body, and a body at most one
/// hinge and one rail.
pub struct Hung(List<[Option<End>; 2]>);

impl Hung {
    /// `bodies` has the mover of each object with a body, out of `movers` many. The holds
    /// whose two can hit each other are left out.
    pub fn new<'a, T>(
        holds: impl Iterator<Item = &'a Hold>,
        bodies: &Table<u32>,
        movers: &List<T>,
    ) -> Hung {
        let mut hung: List<[Option<End>; 2]> = List::new();
        for _ in movers.iter() {
            hung.push([None; 2]);
        }
        for hold in holds {
            if let (Some(mover), Some(to)) = (bodies.get(hold.object), hold.to) {
                let [first, second] = &mut hung[*mover];
                let free = if first.is_none() { first } else { second };
                *free = Some((to, bodies.get(to).copied()));
            }
        }
        Hung(hung)
    }

    /// Whether what moves with `mover` hangs on this object, which moves with `other`,
    /// or on the body that it is a part of.
    pub fn on(&self, mover: u32, object: EntityId, other: u32) -> bool {
        self.0[mover].iter().flatten().any(|&(to, its)| to == object || its == Some(other))
    }
}

#[cfg(test)]
mod tests {
    use alloc::vec::Vec;

    use lindworm_sim::{Angle, Fx, Pool, Rng};

    use super::super::fine::{Fine, Fine2};
    use super::*;

    /// The plain way of [`kept`]: all from the start.
    fn found(
        before: &[Hold],
        object: EntityId,
        kind: HoldKind,
        to: Option<EntityId>,
        at: Vec2,
    ) -> Option<&Hold> {
        let same =
            |hold: &&Hold| (hold.object, hold.kind, hold.to, hold.at) == (object, kind, to, at);
        before.iter().find(same)
    }

    /// The plain way of [`Hung::on`].
    fn any(holds: &[Hold], bodies: &Table<u32>, mover: u32, object: EntityId, other: u32) -> bool {
        holds.iter().any(|hold| {
            bodies.get(hold.object) == Some(&mover)
                && hold
                    .to
                    .is_some_and(|to| to == object || other != 0 && bodies.get(to) == Some(&other))
        })
    }

    #[expect(clippy::disallowed_types, reason = "turns a u32 index into usize")]
    fn pick(rng: &mut Rng, ids: &[EntityId]) -> EntityId {
        ids[rng.below(ids.len() as u32) as usize]
    }

    /// Few places, so that asking often hits one.
    fn place(rng: &mut Rng) -> Vec2 {
        Vec2::new(Fx::int(rng.below(2) as i32), Fx::ZERO)
    }

    #[test]
    #[expect(clippy::disallowed_types, reason = "turns a u32 index into usize")]
    fn finds_what_going_through_all_hinges_finds() {
        let mut rng = Rng::new(1, 1);
        let (mut kept_some, mut hung_some) = (0, 0);
        for _ in 0..500 {
            // Some are gone, and others are new in their slots.
            let mut pool = Pool::new();
            let mut ids: Vec<EntityId> = (0..2 + rng.below(12)).map(|_| pool.add(())).collect();
            for _ in 0..rng.below(4) {
                let gone = pick(&mut rng, &ids);
                pool.remove(gone);
                ids.push(pool.add(()));
            }
            let mut movers = List::new();
            movers.push(());
            let mut bodies = Table::new();
            for (id, _) in pool.iter() {
                if rng.below(3) > 0 {
                    bodies.set(id, movers.push(()));
                }
            }
            // Holds come out of tables, like the hinges and rails. They reach everything:
            // the object itself, what is gone, and what has no body.
            let mut joints = [Table::new(), Table::new()];
            for _ in 0..rng.below(24) {
                let to = (rng.below(4) > 0).then(|| pick(&mut rng, &ids));
                let kind = rng.below(2);
                joints[usize::try_from(kind).unwrap()]
                    .set(pick(&mut rng, &ids), (to, place(&mut rng)));
            }
            let of = |kind: HoldKind, table: &Table<(Option<EntityId>, Vec2)>| {
                let hold = |(object, &(to, at)): (EntityId, &(Option<EntityId>, Vec2))| {
                    let (point, angle) = (Vec2::ZERO, Angle::default());
                    let (push, others) = (Fine2::ZERO, [Fine::ZERO; 3]);
                    Hold { object, kind, to, at, point, angle, push, others }
                };
                table.iter().map(hold).collect::<Vec<_>>()
            };
            let mut holds = of(HoldKind::Hinge, &joints[0]);
            holds.extend(of(HoldKind::Rail, &joints[1]));
            holds.sort_by_key(|hold| (hold.object, hold.kind));

            for &object in &ids {
                for to in ids.iter().map(|id| Some(*id)).chain([None]) {
                    for kind in [HoldKind::Hinge, HoldKind::Rail] {
                        let at = place(&mut rng);
                        let plain = found(&holds, object, kind, to, at).map(|hold| hold.object);
                        let quick = kept(&holds, object, kind, to, at).map(|hold| hold.object);
                        assert_eq!(quick, plain);
                        kept_some += u32::from(plain.is_some());
                    }
                }
            }
            let hung = Hung::new(holds.iter(), &bodies, &movers);
            for mover in (0..).zip(movers.iter()).map(|(mover, _)| mover) {
                for &object in &ids {
                    for (other, _) in (0..).zip(movers.iter()) {
                        let plain = any(&holds, &bodies, mover, object, other);
                        assert_eq!(hung.on(mover, object, other), plain, "{mover} on {other}");
                        hung_some += u32::from(plain);
                    }
                }
            }
        }
        assert!(kept_some > 100 && hung_some > 100, "{kept_some} and {hung_some}");
    }
}
