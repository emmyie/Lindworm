//! Whole maps taken into a project, and read again after both were changed.

use std::fs;

use lindworm_document::Change;
use lindworm_world::{Cell, Cells, Scene, SceneObject, Tile};

use crate::actions::part;
use crate::stage::set;
use crate::trial::Bench;

/// A map of 4 x 3 tiles of 16 pixels, with a tileset of two, and three objects.
const ISLAND: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<map version="1.10" orientation="orthogonal" width="4" height="3" tilewidth="16" tileheight="16">
 <tileset firstgid="1" name="ground" tilewidth="16" tileheight="16" tilecount="2" columns="2">
  <image source="tiles.png" width="32" height="16"/>
  <tile id="1">
   <objectgroup><object id="1" x="0" y="0" width="16" height="16"/></objectgroup>
  </tile>
 </tileset>
 <layer id="1" name="floor" width="4" height="3">
  <data encoding="csv">
0,0,0,0,
0,0,0,0,
1,2,2147483649,2
</data>
 </layer>
 <objectgroup id="2" name="things">
  <object id="1" name="first" type="coin" x="16" y="16" width="16" height="16">
   <properties>
    <property name="friction" type="float" value="0.25"/>
    <property name="worth" type="int" value="5"/>
   </properties>
  </object>
  <object id="2" type="spikes" x="32" y="16" width="32" height="16"/>
  <object id="3" name="start" x="8" y="8"><point/></object>
 </objectgroup>
</map>
"#;

/// A bench with a scene called coin, and the map next to the project.
fn island(name: &str) -> Bench {
    let mut bench = Bench::empty(name, "Island");
    let parts = vec![part("place", &[]), part("collider", &[("size", "0.5 0.5")])];
    let coin = SceneObject { id: 7, name: "Coin".to_owned(), from: None, parent: None, parts };
    let scene = Box::new(Scene { objects: vec![coin], ..Scene::default() });
    let change = Change::AddScene { name: "coin".to_owned(), scene };
    bench.workspace.change_scenes("Make coin", vec![change]);
    fs::create_dir_all(bench.root.join("maps")).unwrap();
    let file = fs::File::create(bench.root.join("maps/tiles.png")).unwrap();
    let mut encoder = png::Encoder::new(file, 32, 16);
    encoder.set_color(png::ColorType::Grayscale);
    encoder.write_header().unwrap().write_image_data(&[128; 32 * 16]).unwrap();
    fs::write(bench.root.join("maps/island.tmx"), ISLAND).unwrap();
    bench
}

fn import(bench: &mut Bench) {
    let file = bench.root.join("maps/island.tmx");
    bench.workspace.import_map(&file);
}

fn objects(bench: &Bench, scene: &str) -> Vec<SceneObject> {
    bench.workspace.document.get(scene).expect(scene).objects.clone()
}

fn named<'a>(objects: &'a [SceneObject], name: &str) -> &'a SceneObject {
    let found = objects.iter().find(|object| object.name == name);
    found.unwrap_or_else(|| panic!("no {name} in {objects:?}"))
}

fn field<'a>(object: &'a SceneObject, component: &str, name: &str) -> Option<&'a str> {
    object.part(component)?.field(name)
}

fn cells(objects: &[SceneObject], name: &str) -> Vec<(i32, i32, String)> {
    let text = field(named(objects, name), "tiles", "cells").unwrap_or_default();
    let cells = Cells::parse(text).unwrap();
    let mut found: Vec<(i32, i32, String)> =
        cells.iter().map(|(cell, tile)| (cell.x, cell.y, tile.write())).collect();
    found.sort();
    found
}

fn placed(at: &[(i32, i32, &str)]) -> Vec<(i32, i32, String)> {
    at.iter().map(|&(x, y, tile)| (x, y, tile.to_owned())).collect()
}

#[test]
fn a_map_of_tiled_becomes_a_scene_and_undo_takes_it_back() {
    let mut bench = island("import-island");
    assert!(bench.workspace.save());
    let before = bench.state();
    import(&mut bench);
    assert!(bench.exists("scenes/island.scene"));
    assert!(bench.exists("pictures/tiles.png"));
    assert!(bench.exists("imports/island.import"));
    let found = objects(&bench, "island");
    let floor = [(0, 0, "0"), (1, 0, "1"), (2, 0, "0f"), (3, 0, "1")];
    assert_eq!(cells(&found, "floor"), placed(&floor));
    let sheet = bench.workspace.document.all().sheet("tiles.png").unwrap();
    assert_eq!((sheet.columns, sheet.rows), (2, 1));
    assert_eq!(sheet.forms.keys().copied().collect::<Vec<_>>(), [1]);

    let things = named(&found, "things").id;
    let coin = named(&found, "first");
    assert_eq!((coin.from.as_deref(), coin.parent), (Some("coin"), Some(things)));
    assert_eq!(field(coin, "place", "position"), Some("1.5 1.5"));
    // Its own size and friction come from the map, `worth` fits nothing.
    assert_eq!(field(coin, "collider", "size"), Some("1 1"));
    assert_eq!(field(coin, "collider", "friction"), Some("0.25"));
    let spikes = named(&found, "spikes");
    assert_eq!(field(spikes, "place", "position"), Some("3 1.5"));
    assert_eq!(field(spikes, "collider", "size"), Some("2 1"));
    assert_eq!(field(spikes, "collider", "solid"), Some("false"));
    assert_eq!(field(named(&found, "start"), "place", "position"), Some("0.5 2.5"));
    let notes = bench.workspace.view.dialogs.notes().expect("what was not taken is listed");
    assert_eq!(
        notes,
        [
            "no scene is called spikes: their objects became what they look like",
            "no field takes coin: worth"
        ]
    );
    bench.check_undo(&before);
}

#[test]
fn reading_again_changes_only_what_nobody_changed_here() {
    let mut bench = island("import-again");
    import(&mut bench);
    let first = objects(&bench, "island");
    let id = |name: &str| named(&first, name).id;
    let floor = named(&first, "floor");
    // Here: the coin moves, the spikes go away, and a tile is painted.
    let mut painted = Cells::parse(field(floor, "tiles", "cells").unwrap()).unwrap();
    painted.set(Cell::new(0, 1), Some(Tile::new(1)));
    let changes = vec![
        set(id("first"), "place", "position", "5 5".to_owned()),
        Change::Remove(vec![id("spikes")]),
        set(floor.id, "tiles", "cells", painted.write()),
    ];
    bench.workspace.show_scene("island");
    bench.workspace.document.apply("Change the island", changes);
    assert!(bench.workspace.save());

    // There: the coin moves and grips less, the start moves, a sign is added, and the
    // floor loses one tile and gains another.
    let changed = ISLAND
        .replace(r#"type="coin" x="16""#, r#"type="coin" x="0""#)
        .replace(r#"value="0.25""#, r#"value="0.75""#)
        .replace(r#"name="start" x="8""#, r#"name="start" x="24""#)
        .replace(
            "</objectgroup>\n</map>",
            r#"  <object id="4" name="sign" x="0" y="0"><point/></object>
 </objectgroup>
</map>"#,
        )
        .replace("0,0,0,0,\n0,0,0,0,\n1,2,2147483649,2", "2,0,0,0,\n0,0,0,0,\n1,0,2147483649,2");
    fs::write(bench.root.join("maps/island.tmx"), changed).unwrap();
    let before = bench.state();
    bench.workspace.read_map_again();

    let found = objects(&bench, "island");
    let coin = named(&found, "first");
    assert_eq!(field(coin, "place", "position"), Some("5 5"), "moved here");
    assert_eq!(field(coin, "collider", "friction"), Some("0.75"), "not changed here");
    assert!(found.iter().all(|object| object.name != "spikes"), "deleted here");
    assert_eq!(field(named(&found, "start"), "place", "position"), Some("1.5 2.5"));
    assert_eq!(field(named(&found, "sign"), "place", "position"), Some("0 3"));
    let floor = [(0, 0, "0"), (0, 1, "1"), (0, 2, "1"), (2, 0, "0f"), (3, 0, "1")];
    assert_eq!(cells(&found, "floor"), placed(&floor));
    assert_eq!(found.len(), first.len(), "spikes out, the sign in");
    bench.check_undo(&before);
}

#[test]
fn a_scene_that_was_renamed_is_read_again_and_a_deleted_one_stays_away() {
    let mut bench = island("import-renamed");
    import(&mut bench);
    let change = Change::RenameScene { name: "island".to_owned(), new: "bay".to_owned() };
    bench.workspace.change_scenes("Rename", vec![change]);
    bench.workspace.show_scene("bay");
    assert!(bench.workspace.map_of_scene().is_some());
    import(&mut bench);
    assert!(bench.workspace.document.get("island").is_none(), "read into the renamed one");

    bench.workspace.show_scene("main");
    bench.workspace.change_scenes("Delete", vec![Change::RemoveScene { name: "bay".to_owned() }]);
    import(&mut bench);
    let scenes: Vec<&str> = bench.workspace.document.scenes().map(|(name, _)| name).collect();
    assert_eq!(scenes, ["main", "coin"]);
    let notes = bench.workspace.view.dialogs.notes().unwrap();
    assert!(notes[0].contains("was deleted here"), "{notes:?}");
}

/// Two levels: one with walls of values, stacked tiles and entities that refer to each
/// other, and an empty one.
const WORLD: &str = r##"{
"defaultGridSize": 16,
"defs": {
  "tilesets": [{"uid": 1, "identifier": "Tiles", "relPath": "tiles.png", "tileGridSize": 16,
    "padding": 0, "spacing": 0, "__cWid": 2, "__cHei": 1}],
  "layers": [{"uid": 10, "identifier": "Walls", "intGridValues": [{"value": 1, "color": "#ff0000"}]}],
  "entities": []
},
"levels": [
  {"identifier": "Cave", "pxWid": 64, "pxHei": 48, "fieldInstances": [], "layerInstances": [
    {"__type": "Entities", "__identifier": "Things", "__gridSize": 16, "__cWid": 4, "__cHei": 3,
      "layerDefUid": 12, "entityInstances": [
      {"__identifier": "Lamp", "iid": "a", "px": [16, 16], "__pivot": [0.5, 0.5], "width": 16,
        "height": 16, "fieldInstances": [
          {"__identifier": "to", "__type": "EntityRef", "__value": {"entityIid": "b"}},
          {"__identifier": "length", "__type": "Float", "__value": 3}]},
      {"__identifier": "Hook", "iid": "b", "px": [40, 8], "__pivot": [0, 0], "width": 16,
        "height": 16, "fieldInstances": []},
      {"__identifier": "Guard", "iid": "c", "px": [8, 40], "__pivot": [0.5, 1], "width": 16,
        "height": 32, "fieldInstances": [{"__identifier": "points", "__type": "Array<Point>",
          "__value": [{"cx": 0, "cy": 2}, {"cx": 3, "cy": 2}]}]}]},
    {"__type": "Tiles", "__identifier": "Front", "__gridSize": 16, "__cWid": 4, "__cHei": 3,
      "layerDefUid": 11, "__tilesetDefUid": 1, "__opacity": 0.5, "autoLayerTiles": [],
      "gridTiles": [{"px": [0, 0], "t": 1, "f": 0}, {"px": [0, 0], "t": 0, "f": 3},
        {"px": [48, 32], "t": 1, "f": 1}]},
    {"__type": "IntGrid", "__identifier": "Walls", "__gridSize": 16, "__cWid": 4, "__cHei": 3,
      "layerDefUid": 10, "intGridCsv": [0, 0, 0, 0, 0, 0, 0, 0, 1, 1, 0, 1],
      "gridTiles": [], "autoLayerTiles": []}]},
  {"identifier": "Hall", "pxWid": 64, "pxHei": 48, "fieldInstances": [], "layerInstances": []}
]}"##;

#[test]
fn a_project_of_ldtk_becomes_a_scene_for_each_level() {
    let mut bench = island("import-world");
    let scene_with = |name: &str, component: &str, id: u32| {
        let parts = vec![part("place", &[]), part(component, &[])];
        let object = SceneObject { id, name: name.to_owned(), from: None, parent: None, parts };
        let scene = Box::new(Scene { objects: vec![object], ..Scene::default() });
        Change::AddScene { name: name.to_owned(), scene }
    };
    let scenes = vec![scene_with("lamp", "rope", 8), scene_with("guard", "track", 9)];
    bench.workspace.change_scenes("Make them", scenes);
    fs::write(bench.root.join("maps/world.ldtk"), WORLD).unwrap();
    let before = bench.state();
    let file = bench.root.join("maps/world.ldtk");
    bench.workspace.import_map(&file);

    assert!(objects(&bench, "Hall").is_empty());
    let found = objects(&bench, "Cave");
    let names: Vec<&str> = found.iter().map(|object| object.name.as_str()).collect();
    assert_eq!(names, ["Walls values", "Front 1", "Front 2", "Things", "Lamp", "Hook", "Guard"]);
    let walls = [(0, 0, "1"), (1, 0, "1"), (3, 0, "1")];
    assert_eq!(cells(&found, "Walls values"), placed(&walls));
    assert_eq!(cells(&found, "Front 1"), placed(&[(0, 2, "1"), (3, 0, "1f")]));
    assert_eq!(cells(&found, "Front 2"), placed(&[(0, 2, "0t2")]));
    let front = named(&found, "Front 1");
    assert_eq!(field(front, "tiles", "color"), Some("ffffff80"));
    assert_eq!(field(front, "tiles", "order"), Some("-2"));
    let values = bench.workspace.document.all().sheet("Walls-values.png").unwrap();
    assert_eq!(values.forms.keys().copied().collect::<Vec<_>>(), [1]);

    let lamp = named(&found, "Lamp");
    let hook = named(&found, "Hook");
    assert_eq!(field(lamp, "place", "position"), Some("1 2"));
    assert_eq!(field(lamp, "rope", "to"), Some(format!("{:08x}", hook.id).as_str()));
    assert_eq!(field(lamp, "rope", "length"), Some("3"));
    assert_eq!(field(hook, "place", "position"), Some("3 2"));
    assert_eq!(field(hook, "collider", "solid"), Some("false"));
    let guard = named(&found, "Guard");
    assert_eq!(field(guard, "place", "position"), Some("0.5 1.5"));
    assert_eq!(field(guard, "track", "points"), Some("0 -1, 3 -1"));
    bench.check_undo(&before);

    // Read once more, nothing changes.
    bench.workspace.redo();
    let after = bench.state();
    bench.workspace.import_map(&file);
    assert_eq!(bench.state(), after);
}

fn gray_picture(file: &std::path::Path, [width, height]: [u32; 2], gray: u8) {
    fs::create_dir_all(file.parent().unwrap()).unwrap();
    let mut encoder = png::Encoder::new(fs::File::create(file).unwrap(), width, height);
    encoder.set_color(png::ColorType::Grayscale);
    let pixels = vec![gray; (width * height) as usize];
    encoder.write_header().unwrap().write_image_data(&pixels).unwrap();
}

#[test]
fn pictures_of_one_name_from_two_folders_stay_two_when_read_again() {
    const SKIES: &str = r#"<map version="1.10" orientation="orthogonal" width="4" height="3"
 tilewidth="16" tileheight="16">
 <imagelayer id="1" name="day"><image source="day/sky.png" width="8" height="8"/></imagelayer>
 <imagelayer id="2" name="night"><image source="night/sky.png" width="8" height="8"/></imagelayer>
</map>"#;
    let mut bench = island("import-skies");
    gray_picture(&bench.root.join("maps/day/sky.png"), [8, 8], 200);
    gray_picture(&bench.root.join("maps/night/sky.png"), [8, 8], 30);
    let file = bench.root.join("maps/skies.tmx");
    fs::write(&file, SKIES).unwrap();
    bench.workspace.import_map(&file);
    let pictures = bench.root.join("pictures");
    let read = || ["sky.png", "sky-2.png"].map(|name| fs::read(pictures.join(name)).unwrap());
    let before = read();
    assert_ne!(before[0], before[1]);
    bench.workspace.import_map(&file);
    assert_eq!(read(), before);
}

#[test]
fn one_picture_that_two_tilesets_cut_apart_becomes_two() {
    const CUTS: &str = r#"<map version="1.10" orientation="orthogonal" width="2" height="1"
 tilewidth="16" tileheight="16">
 <tileset firstgid="1" name="land" tilewidth="16" tileheight="16" tilecount="2" columns="2">
  <image source="tiles.png" width="32" height="16"/>
 </tileset>
 <tileset firstgid="3" name="land" tilewidth="32" tileheight="16" tilecount="1" columns="1">
  <image source="tiles.png" width="32" height="16"/>
 </tileset>
 <layer id="1" name="floor" width="2" height="1"><data encoding="csv">1,2</data></layer>
 <layer id="2" name="above" width="2" height="1"><data encoding="csv">3,0</data></layer>
</map>"#;
    let mut bench = island("import-cuts");
    let file = bench.root.join("maps/cuts.tmx");
    fs::write(&file, CUTS).unwrap();
    for _ in 0..2 {
        bench.workspace.import_map(&file);
        let columns = ["tiles.png", "tiles-2.png"]
            .map(|name| bench.workspace.document.all().sheet(name).map(|sheet| sheet.columns));
        assert_eq!(columns, [Some(2), Some(1)]);
    }
}

#[test]
fn a_layer_whose_size_does_not_fit_its_tiles_is_refused() {
    let mut bench = island("import-damaged");
    let file = bench.root.join("maps/island.tmx");
    let said = r#"name="floor" width="4" height="3""#;
    assert!(ISLAND.contains(said));
    for damaged in [r#"name="floor" height="3""#, r#"name="floor" width="3" height="3""#] {
        fs::write(&file, ISLAND.replace(said, damaged)).unwrap();
        bench.workspace.notice = None;
        bench.workspace.import_map(&file);
        assert!(!bench.exists("scenes/island.scene"), "{damaged}");
        assert!(bench.workspace.notice.as_ref().is_some_and(|notice| notice.is_error));
    }
}

#[test]
fn a_tile_that_is_no_number_is_refused() {
    let mut bench = island("import-damaged-tile");
    let file = bench.root.join("maps/island.tmx");
    let said = "1,2,2147483649,2";
    assert!(ISLAND.contains(said));
    fs::write(&file, ISLAND.replace(said, "1,nope,2147483649,2")).unwrap();
    bench.workspace.import_map(&file);
    assert!(!bench.exists("scenes/island.scene"));
    assert!(bench.workspace.notice.as_ref().is_some_and(|notice| notice.is_error));
}

#[test]
fn a_point_that_is_no_number_is_refused() {
    let map =
        "<map><objectgroup><object><polygon points=\"0,0 8,x\"/></object></objectgroup></map>";
    let refused = super::xml::to_json(map).expect_err("a damaged point");
    assert!(refused.contains("no point"), "{refused}");
}

#[test]
fn a_tileset_with_numbers_beyond_reason_does_not_end_the_editor() {
    let mut bench = island("import-margin");
    let file = bench.root.join("maps/island.tmx");
    let said = r#"tilecount="2" columns="2""#;
    assert!(ISLAND.contains(said));
    for damaged in [r#"margin="4000000000""#, r#"spacing="4294967295""#] {
        fs::write(&file, ISLAND.replace(said, damaged)).unwrap();
        bench.workspace.import_map(&file);
    }
}

#[test]
fn xml_that_is_nested_without_end_is_refused() {
    let [open, shut] = ["<group>", "</group>"].map(|tag| tag.repeat(100_000));
    let deep = format!("<map>{open}{shut}</map>");
    let refused = super::xml::to_json(&deep).expect_err("too deep");
    assert!(refused.contains("nested"), "{refused}");
}
