//! What would make a game run faster, told from what was measured in it. Nothing is advised
//! about a game that runs fast enough, and only what would help this one.

use std::collections::BTreeSet;
use std::fs;
use std::path::PathBuf;

use lindworm_link::number;
use lindworm_world::{FarObjects, GameSettings, Scene, SceneObject, TICKS_PER_SECOND, WhenFar};

/// A tick is this long at most, in milliseconds, before the game falls behind.
const LONGEST_TICK: f32 = 1000.0 / TICKS_PER_SECOND as f32;
/// Below this share of it, there is nothing to gain.
const FLOOR: f32 = LONGEST_TICK / 4.0;
/// Fewer things than this cost too little to matter.
const MANY: u32 = 200;
/// From this on, a level is large enough to load in regions.
const HUGE_OBJECTS: u32 = 50_000;
const HUGE_MAPS: usize = 16 << 20;

#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Advice {
    /// For the list of what the maker does not want to hear about again.
    pub id: &'static str,
    pub title: &'static str,
    /// With the numbers that it comes from.
    pub why: String,
    /// The setting of the game to change, and to what. None if the maker has to do it.
    pub change: Option<(&'static str, &'static str)>,
    /// Whether the game may play differently with it, which an AI has to ask about.
    pub changes_play: bool,
}

/// What is known of a game.
#[derive(Clone, Copy, PartialEq, Default, Debug)]
pub struct Facts {
    /// The objects of the main scene and of the level that the game starts with.
    pub objects: u32,
    /// How many of them are far from every camera at the start.
    pub far_objects: u32,
    pub bodies: u32,
    /// How long the text of all their maps is.
    pub map_text: usize,
    /// Whether that level is loaded in regions, if there is one.
    pub in_regions: bool,
    /// What a tick of the rules and physics took on average, in milliseconds, if measured.
    pub tick_ms: Option<f32>,
    pub cores_of_computer: u32,
}

impl Facts {
    /// Without what only a run can say.
    pub fn of(all: &Scene) -> Facts {
        let level = all.level.as_deref().and_then(|level| all.other(level));
        let scenes = [Some(all), level];
        let objects = || scenes.iter().flatten().flat_map(|scene| &scene.objects);
        let cameras: Vec<_> = objects().filter_map(camera_of).collect();
        let count = |is_it: &dyn Fn(&SceneObject) -> bool| {
            objects().filter(|object| is_it(object)).count() as u32
        };
        let is_far = |object: &SceneObject| {
            object.parent.is_none()
                && place_of(object).is_some_and(|at| is_far(at, &cameras, &all.game))
        };
        let cells = |object: &SceneObject| {
            let tiles = object.part("tiles")?;
            Some(tiles.field("cells")?.len())
        };
        Facts {
            objects: count(&|_| true),
            far_objects: if cameras.is_empty() { 0 } else { count(&is_far) },
            bodies: count(&|object| object.part("body").is_some()),
            map_text: objects().filter_map(cells).sum(),
            in_regions: level.unwrap_or(all).regions > 0,
            tick_ms: None,
            cores_of_computer: lindworm_crew::cores_of_computer(),
        }
    }
}

fn place_of(object: &SceneObject) -> Option<[f64; 2]> {
    let text = object.part("place")?.field("position").unwrap_or("0 0");
    let mut numbers = text.split_whitespace().map(|number| number.parse().ok());
    Some([numbers.next()??, numbers.next()??])
}

/// Where a camera of the scene is, and how much of the world it shows from top to bottom.
fn camera_of(object: &SceneObject) -> Option<([f64; 2], f64)> {
    let camera = object.part("camera")?;
    let height = camera.field("height").and_then(|height| height.parse().ok());
    Some((place_of(object).unwrap_or_default(), height.unwrap_or(10.0)))
}

/// Whether a place is more than the screens of the settings beyond what each camera shows.
fn is_far(at: [f64; 2], cameras: &[([f64; 2], f64)], game: &GameSettings) -> bool {
    let screens = f64::from(number(game.far_screens)).max(0.0);
    cameras.iter().all(|&(camera, height)| {
        let screen = [height * 16.0 / 9.0, height];
        [0, 1].iter().any(|&axis| (at[axis] - camera[axis]).abs() > screen[axis] * (0.5 + screens))
    })
}

/// What would help, the most first.
pub fn advise(game: &GameSettings, facts: &Facts) -> Vec<Advice> {
    let mut found = Vec::new();
    let tick = facts.tick_ms.unwrap_or(0.0);
    let took = format!("A tick takes {tick:.1} ms, of {LONGEST_TICK:.1} at most");
    let is_slow = tick > FLOOR;
    let far = facts.far_objects;
    if is_slow && game.far == WhenFar::Runs && far >= MANY && far * 2 >= facts.objects {
        found.push(Advice {
            id: "far-rests",
            title: "Let what is far from the players rest",
            why: format!(
                "{took}, and {far} of {} objects are far from every camera at the start.",
                facts.objects
            ),
            change: Some(("far", "Rests")),
            changes_play: true,
        });
    }
    if is_slow && !game.sleeping && facts.bodies >= MANY {
        found.push(Advice {
            id: "sleeping-on",
            title: "Let bodies that lie still sleep",
            why: format!("{took}, and there are {} bodies, which all stay awake.", facts.bodies),
            change: Some(("sleeping", "true")),
            changes_play: true,
        });
    }
    let used = u32::try_from(game.cores).unwrap_or(0);
    if tick > FLOOR * 2.0 && used > 0 && used < facts.cores_of_computer {
        found.push(Advice {
            id: "all-cores",
            title: "Use all cores of the processor",
            why: format!(
                "{took}, and the game uses {used} of the {} cores.",
                facts.cores_of_computer
            ),
            change: Some(("cores", "0")),
            changes_play: false,
        });
    }
    let is_huge = facts.objects > HUGE_OBJECTS || facts.map_text > HUGE_MAPS;
    if is_huge && !facts.in_regions {
        let loads =
            if game.far_objects == FarObjects::Leave { "" } else { " and take less memory" };
        found.push(Advice {
            id: "regions",
            title: "Load the level in regions",
            why: format!(
                "The level has {} objects and {} MB of maps, which all load at the start. In \
                 regions it would start sooner{loads}.",
                facts.objects,
                facts.map_text >> 20
            ),
            change: None,
            changes_play: true,
        });
    }
    found
}

/// The advice that the maker does not want to see again, saved with the project.
#[derive(Default)]
pub struct Dismissed {
    file: PathBuf,
    ids: BTreeSet<String>,
}

impl Dismissed {
    pub fn open(file: PathBuf) -> Dismissed {
        let text = match fs::read_to_string(&file) {
            Ok(text) => text,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => String::new(),
            Err(error) => {
                eprintln!("Cannot read {}: {error}", file.display());
                String::new()
            }
        };
        Dismissed { file, ids: text.lines().map(str::to_owned).collect() }
    }

    pub fn has(&self, id: &str) -> bool {
        self.ids.contains(id)
    }

    pub fn add(&mut self, id: &str) {
        self.ids.insert(id.to_owned());
        let text: String = self.ids.iter().map(|id| format!("{id}\n")).collect();
        // Losing this is no reason to disturb the user.
        let _ = lindworm_document::write_file(&self.file, text.as_bytes());
    }
}

/// What the maker has to hear about: what helps the game, and was not put aside.
pub fn advice_for(all: &Scene, tick_ms: Option<f32>, dismissed: &Dismissed) -> Vec<Advice> {
    let facts = Facts { tick_ms, ..Facts::of(all) };
    let mut advice = advise(&all.game, &facts);
    advice.retain(|advice| !dismissed.has(advice.id));
    advice
}

/// The same for the AI tools, one line each. Empty without any.
pub fn tell(advice: &[Advice]) -> String {
    let line = |advice: &Advice| {
        let how = match advice.change {
            Some((setting, value)) if advice.changes_play => format!(
                "Ask the person before you set `{setting}` to `{value}` in game.settings, as the \
                 game may play differently."
            ),
            Some((setting, value)) => {
                format!("You can set `{setting}` to `{value}` in game.settings.")
            }
            None => "Tell the person.".to_owned(),
        };
        format!("\nAdvice: {}. {} {how}", advice.title, advice.why)
    };
    advice.iter().map(line).collect()
}

#[cfg(test)]
mod tests {
    use lindworm_world::Scene;

    use super::*;

    fn slow(facts: Facts) -> Facts {
        Facts { tick_ms: Some(9.0), cores_of_computer: 8, ..facts }
    }

    fn ids(game: &GameSettings, facts: &Facts) -> Vec<&'static str> {
        advise(game, facts).iter().map(|advice| advice.id).collect()
    }

    #[test]
    fn only_a_slow_game_hears_what_would_make_it_faster() {
        let game = GameSettings { sleeping: false, cores: 2, ..GameSettings::default() };
        let facts = Facts { objects: 1000, far_objects: 900, bodies: 500, ..Facts::default() };
        assert_eq!(ids(&game, &slow(facts)), ["far-rests", "sleeping-on", "all-cores"]);
        let fast = Facts { tick_ms: Some(1.0), ..slow(facts) };
        assert!(ids(&game, &fast).is_empty());
        assert!(ids(&game, &Facts { tick_ms: None, ..slow(facts) }).is_empty());
    }

    #[test]
    fn a_game_with_little_in_it_is_left_alone() {
        let game = GameSettings { sleeping: false, ..GameSettings::default() };
        let few = Facts { objects: 100, far_objects: 90, bodies: 50, ..Facts::default() };
        assert!(ids(&game, &slow(few)).is_empty());
        // Most of what there is has to be far.
        let near = Facts { objects: 1000, far_objects: 300, ..Facts::default() };
        assert!(ids(&GameSettings::default(), &slow(near)).is_empty());
    }

    #[test]
    fn a_huge_level_that_is_whole_is_advised_to_load_in_regions() {
        let facts = Facts { objects: 60_000, ..Facts::default() };
        assert_eq!(ids(&GameSettings::default(), &facts), ["regions"]);
        let in_regions = Facts { in_regions: true, ..facts };
        assert!(ids(&GameSettings::default(), &in_regions).is_empty());
    }

    #[test]
    fn the_facts_come_from_the_scene() {
        let text = "lindworm-scene 1

object 00000001 Camera
  place
  camera
    height 10

object 00000002 Near
  place
    position 20 0
  body

object 00000003 Far
  place
    position 60 0
  tiles
    cells
      0 0 1*4
";
        let facts = Facts::of(&Scene::parse(text).unwrap());
        assert_eq!((facts.objects, facts.far_objects, facts.bodies), (3, 1, 1));
        assert!(facts.map_text > 0 && !facts.in_regions);
    }
}
