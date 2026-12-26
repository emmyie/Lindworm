//! Tables of data in a world.

use lindworm_world::{Component, Fx, Game, Project, Row, RowOf, Scene, SceneFile, Sim, fx};

extern crate lindworm_world as lindworm;

#[derive(Row)]
pub struct Weapon {
    #[default(10)]
    pub damage: Fx,
    /// What it becomes at the highest level.
    pub evolves: RowOf<Weapon>,
    pub gains: Vec<Fx>,
    pub shot: SceneFile,
}

#[derive(Row)]
pub struct Wave {
    pub weapons: Vec<RowOf<Weapon>>,
}

#[derive(Component)]
pub struct Hero {
    #[default("bow")]
    pub weapon: RowOf<Weapon>,
    pub hits: Fx,
}

fn hit(world: &mut World) {
    for (_, hero) in world.hero.iter_mut() {
        hero.hits += world.weapons[&hero.weapon].damage;
        if world.tick == 3 {
            hero.weapon = world.weapons[&hero.weapon].evolves.clone();
        }
    }
    if world.tick == 5 {
        world.restart();
    }
}

lindworm::project! {
    components { hero: Hero }
    tables {
        weapons: Weapon,
        waves: Wave,
    }
    systems { hit }
}

fn scene(tables: &[(&str, &str)], objects: &str) -> Scene {
    let main = format!("lindworm-scene 1\n{objects}");
    let tables: Vec<(&str, String)> =
        tables.iter().map(|(name, text)| (*name, format!("lindworm-table 1\n{text}"))).collect();
    let files: Vec<(&str, &str)> = tables.iter().map(|(name, text)| (*name, &**text)).collect();
    let shot = ("shot", "lindworm-scene 1\nobject 00000001 Shot\n");
    Scene::gather(&main, &[shot], &[]).unwrap().with_tables(&files).unwrap()
}

const WEAPONS: &str = "row bow\n  evolves long bow\n  gains 1, 2.5\n  shot shot\n\
                       row long bow\n  damage 25\n";
const HERO: &str = "object 00000001 Hero\n  hero\n";

#[test]
fn rules_read_rows_by_name_and_by_number() {
    let (world, issues) = World::load(0, &scene(&[("weapons", WEAPONS)], HERO));
    assert_eq!(issues, []);
    assert_eq!(world.weapons["bow"].gains, [fx!(1), fx!(2.5)]);
    assert_eq!((world.weapons.len(), world.weapons.name_at(1)), (2, Some("long bow")));
    assert_eq!(world.weapons.at(1).map(|weapon| weapon.damage), Some(fx!(25)));
    assert!(world.weapons.at(2).is_none() && world.weapons.at(-1).is_none());
    assert!(world.waves.is_empty() && world.weapons.of(&RowOf::default()).is_none());
    let mut world = world;
    let mut found: Vec<&str> =
        (0..20).filter_map(|_| world.weapons.random(&mut world.random)).map(|row| row.0).collect();
    found.sort();
    found.dedup();
    assert_eq!(found, ["bow", "long bow"]);
    assert!(world.waves.random(&mut world.random).is_none());
}

#[test]
fn a_run_and_its_text_have_the_tables_and_a_restart_keeps_them() {
    let start = scene(&[("weapons", WEAPONS)], HERO);
    assert_eq!(Scene::parse(&start.write()).unwrap(), start);
    let mut sim = Sim::<World>::new(7, &start);
    for (tick, hits) in [(1, 10), (2, 20), (3, 30), (4, 55), (5, 0), (6, 10)] {
        sim.step(&[lindworm::Pad::default()]);
        let (_, hero) = sim.game().hero.iter().next().unwrap();
        assert_eq!(hero.hits, Fx::int(hits), "tick {tick}");
    }
    assert_eq!(sim.game().rebuilt().weapons["long bow"].damage, fx!(25));
}

#[test]
fn what_does_not_fit_is_reported_with_its_row() {
    let tables = [
        ("prices", "row bow\n"),
        ("waves", "row first\n  weapons bow, sword\n"),
        ("weapons", "row bow\n  damage much\n  weight 3\n  shot arrow\n  evolves axe\n"),
    ];
    let hero = format!("{HERO}    weapon spear\n");
    let (world, issues) = World::load(0, &scene(&tables, &hero));
    let mut found: Vec<String> = issues
        .iter()
        .map(|issue| {
            let place = issue.row.as_ref().map_or("scene".to_owned(), |row| row.join("/"));
            format!("{place} {}: {}", issue.field, issue.problem)
        })
        .collect();
    found.sort();
    assert_eq!(
        found,
        [
            "prices/ : the game has no such table",
            "scene weapon: the table `weapons` has no row called `spear`",
            "waves/first weapons: the table `weapons` has no row called `sword`",
            "weapons/bow damage: `much` is not a number from -2147483648 to 2147483647",
            "weapons/bow evolves: the table `weapons` has no row called `axe`",
            "weapons/bow shot: there is no scene called `arrow`",
            "weapons/bow weight: there is no field called `weight`",
        ]
    );
    // What fits is there all the same.
    assert_eq!(world.weapons["bow"].damage, fx!(10));
}

#[test]
fn a_row_can_build_on_another_one() {
    let text = "row great bow\n  as long bow\n  gains 9\nrow long bow\n  as bow\n  damage 25\n\
                row bow\n  damage 12\n  gains 1, 2\n  weight 3\nrow one\n  as two\n\
                row two\n  as one\n  damage 5\nrow lost\n  as sword\n  damage 6\n";
    let (world, issues) = World::load(0, &scene(&[("weapons", text)], ""));
    let of = |name: &str| (world.weapons[name].damage, world.weapons[name].gains.len());
    assert_eq!(
        [of("bow"), of("long bow"), of("great bow")],
        [(fx!(12), 2), (fx!(25), 2), (fx!(25), 1)]
    );
    // A circle and a missing row keep what they say themselves.
    assert_eq!([of("two").0, of("lost").0], [fx!(5), fx!(6)]);
    let found = issues.iter().map(|issue| (issue.row.as_ref().unwrap()[1].as_str(), &*issue.field));
    let found: Vec<_> = found.collect();
    assert_eq!(found, [("bow", "weight"), ("one", ""), ("two", ""), ("lost", "")]);
}

#[test]
#[should_panic(expected = "the table `weapons` has no row called `spear`")]
fn asking_for_a_row_that_is_not_there_names_it() {
    let (world, _) = World::load(0, &scene(&[("weapons", WEAPONS)], ""));
    let _ = &world.weapons["spear"];
}

#[test]
fn a_table_is_no_part_of_the_hash() {
    let hash = |text: &str| World::load(0, &scene(&[("weapons", text)], HERO)).0;
    let mut parts = Vec::new();
    hash(WEAPONS).hash_parts(&mut |name, _| parts.push(name));
    assert!(!parts.contains(&"weapons") && parts.contains(&"hero"));
    assert_eq!(hash(WEAPONS).rows().len(), 2);
}
