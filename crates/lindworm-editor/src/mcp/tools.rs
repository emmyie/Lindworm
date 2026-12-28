use std::panic::{self, AssertUnwindSafe};
use std::path::PathBuf;

use lindworm_world::{Button, Grid, Key, Points, Sheet, TileForm};
use serde::de::DeserializeOwned;
use serde_json::{Value, json};

use super::calls::Calls;
use super::kept::Kept;
use super::{Home, edits, look, overview, play};
use crate::layout::Layout;
use crate::outline::MOST_TRACED;
use crate::project::{Folder, manual};

/// What an AI should know before it uses the tools.
pub fn instructions() -> String {
    format!(
        "Lindworm is an engine for 2D games. A game is a folder with scenes (scenes/NAME.scene, of \
which main is what every game starts with) and components written in Rust (src). Edit the code as \
files. Everything else is done with these tools.\n\
- Start with `project`. It lists what exists, and tells whether the code builds.\n\
- Read {manual}/code.md before you write components, and {manual}/objects.md for scenes and \
physics.\n\
- A game runs at 60 ticks per second. The same code, scene, seed and inputs always give the same \
run, so every run can be repeated and looked at tick by tick.\n\
- To find a bug, look at a run where it happened, and follow the values with `history` and `look`. \
The user's own runs are called you-1, you-2 and so on.\n\
- After a fix, repeat that run with `play`. It uses the code and the scene as they are now.\n\
- To react to what happens in the game, let `play` use a bot: a function in the code of the game \
that sees the world and chooses the keys in every tick. {manual}/code.md shows how to \
write one.\n\
- Pictures are PNG files in the folder pictures. Put them there as files, and use `edit_scene` to \
cut them into frames and to name their animations. Every picture has its own size and frames, so \
look at the file first.\n\
- Make floors, walls and levels as maps, and not of many objects: one object with the component \
tiles, whose cells the change `paint` of `edit_scene` fills. Which tiles are solid, and which make up a \
kind such as wall, belongs to the picture.\n\
- A shape and a collider have one of the forms Box, Round, Capsule, Triangle, Ramp, Diamond and \
Hexagon, or are Free and go around their own `points`, with dents if you like. Use one free form for \
a hill, a rock or a bowl, and not many boxes. For the collider of a sprite, let the change `trace` of \
`edit_scene` find the points.\n\
- For everything that falls, stands or is in the way, read {manual}/physics.md. A lift is a collider \
with a tween and without a body, and carries what stands on it. `one_way` makes a platform to jump \
through, `layers` and `meets` say who touches whom, and rules ask with world.ground_under(id), \
world.near(place, radius) and world.on_line(from, to).\n\
- For enemies that chase around walls, units that march and whatever goes a set way, read \
{manual}/ways.md. The components `pathfinder`, `follower` and `track` do it, and rules ask with \
world.route, world.cell_route and world.cells_in_reach.\n\
- Sounds are WAV or OGG files in the folder sounds. Rules play them with \
world.sounds.play(\"jump.wav\"), and the component `sound` plays one for an object.\n\
- A text can have the font pixel or smooth, or a TTF or OTF file in the folder fonts. Its `width` \
breaks long lines, and marks in braces change it: {{#ff5555}} and {{#}} for a color, {{coin.png}} for a \
picture, {{jump}} for the key of an action. With a `speed` it appears letter by letter.\n\
- For menus, health bars and all else that stays on the screen, read {manual}/interface.md. Make a \
scene whose outermost object has the component overlay, with a stack inside of it, and add buttons and \
sliders to that with `from`. They work with keys, mouse and controller without any code.\n\
- For sparks, smoke, fire, rain and light, for things that move, grow or fade by themselves, and for a \
dark screen between two levels, read {manual}/effects.md before you write rules for them. Place copies of \
the ready-made scenes such as parts/fire with `from`, or add them with \
world.add_scene(\"parts/sparks\", position).\n\
- x goes right and y goes up. Angles are in degrees, counterclockwise.",
        manual = manual()
    )
}

/// What every tool can be given.
fn project_field() -> Value {
    json!({
        "type": "string",
        "description": "The folder of the game. Without it, the one the server was started in, or else \
    the project opened last in the editor."
    })
}

fn tool(name: &str, title: &str, about: &str, fields: Value, needed: &[&str]) -> Value {
    let mut fields = fields;
    fields["project"] = project_field();
    let only_reads = !matches!(name, "edit_scene" | "play");
    json!({
        "name": name,
        "title": title,
        "description": about,
        "inputSchema": {
            "type": "object",
            "properties": fields,
            "required": needed,
            "additionalProperties": false
        },
        "annotations": {
            "readOnlyHint": only_reads,
            "destructiveHint": name == "edit_scene",
            "openWorldHint": false
        }
    })
}

fn texts(about: &str) -> Value {
    json!({ "type": "array", "items": { "type": "string" }, "description": about })
}

/// What a change to the scenes can have.
fn changes(values: &Value) -> Value {
    let mut changes = json!({
        "op": {
            "enum": ["add", "set", "remove", "paint", "trace", "picture", "new_scene", "rename_scene", "remove_scene", "regions", "action", "remove_action", "row", "rename_row", "remove_row", "translate", "remove_language", "settings", "import"],
            "description": "add: a new object with `name`, or with `from` a copy of that \
        scene. A copy changes with its scene. Only its position and the `components` set on it are its own. \
        new_scene: makes the empty `scene`; only one with a single object at the top can be placed. The names \
        parts/fade, parts/circle and parts/wipe make a finished transition for world.open_level_with. \
        rename_scene: gives `scene` the new `name`. remove_scene: deletes `scene`. regions: makes the \
        level `scene` one that is loaded in squares of `side` units, so that only what is near the players is \
        in memory, or with side 0 a whole one again. Only worth it for large worlds. set: changes \
        `object`, and adds components that it does not have yet. remove: removes `object` with everything \
        inside of it, or only its `components`. picture: says how `picture` is cut into frames, and which \
        of them are its `animations`. If the frames are tiles, it also says which ones are `solid` and which \
        ones make up `kinds`. All objects with the picture share this. paint: fills cells of the map of \
        `object`, which needs the component tiles with a picture. Give `at` and `size` with a `tile`, or \
        `cells` with a `legend`. Look at the object with `project` to see the map in the same signs. trace: makes the collider of `object` a free form that goes around \
        what its picture shows, with at most so many `corners`, and tells its points. action: adds `action`, or \
        changes its `keys`. Rules ask for it by name, as in world.keys.held(\"jump\") or \
        world.keys.direction_of(\"move\"). remove_action: removes `action`. row: adds `row` to a `table` of data, or changes its `values`. \
        rename_row: gives `row` the new `name`, also where objects and other rows name it. remove_row: removes `row`. \
        translate: says texts in another `language`, by the `words` of the game's own language, and adds the language if there is none yet. remove_language: removes `language`. settings: changes the `settings` of the whole game. \
        import: takes the map `file` of Tiled (.tmx, .tmj) or LDtk (.ldtk) into the project: each map \
        becomes a scene, and objects whose class or name is that of a scene become copies of it, with \
        fields filled from their properties. Run again after the map changed: what was changed or \
        deleted here stays as it is."
        },
        "object": { "type": "string", "description": "Name or id. For set, remove, paint and trace." },
        "from": { "type": "string", "description": "Only for add: the scene to place a copy of. parts/button, parts/choice, \
        parts/slider, parts/entry and parts/bar are there in every project, for menus, and parts/sparks, parts/explosion, \
        parts/smoke, parts/fire, parts/rain and parts/snow as effects. The first one makes the scene." },
        "scene": { "type": "string", "description": "The scene that new_scene, rename_scene and remove_scene are about. For add, set, remove, paint and trace, the scene of the object, if it is another one than the `scene` of the whole call." },
        "name": { "type": "string", "description": "The name of a new object, or a new name." },
        "parent": {
            "type": ["string", "null"],
            "description": "Name or id of the object it is inside of, or null for none."
        },
        "components": {
            "anyOf": [values, texts("Only for remove: the names of components.")]
        },
        "picture": { "type": "string", "description": "Only for picture: the name of the file, such as player.png." },
        "side": { "type": "integer", "minimum": 0, "description": "Only for regions: the side of a region in units, 128 without it, or 0 for a whole level." },
        "action": { "type": "string", "description": "Only for action and remove_action: its name, such as jump." },
        "kind": { "enum": ["button", "direction"], "description": "Only for action. A new one that leaves it out is a button." },
        "keys": {
            "type": "array",
            "items": { "type": "string" },
            "description": format!("Only for action: every way to do it. For a button, each is one of: {}. For a direction, each is LeftStick, RightStick, or four keys for up, left, down and right, such as W A S D. With `second ` before it, such as `second Up Left Down Right`, it is for a second person at the same keyboard.", Key::ALL.iter().map(|key| key.name()).collect::<Vec<_>>().join(", "))
        },
        "table": { "type": "string", "description": "For row, rename_row and remove_row: the table of data, such as weapons." },
        "row": { "type": "string", "description": "For row, rename_row and remove_row: the name of the row. `row` adds it if there is none yet." },
        "base": { "type": ["string", "null"], "description": "Only for row: another row that it has all values from that it does not say itself, or null for none." },
        "values": { "type": "object", "description": "Only for row: the values by the name of their column. Those that are left out stay, and null brings back the default." },
        "place": { "type": "integer", "minimum": 0, "description": "Only for row: where it goes, counted from 0. Without it, a new row goes to the end." },
        "language": { "type": "string", "description": "For translate and remove_language: the code of the language, such as nl or pt-BR." },
        "words": { "type": "object", "description": "Only for translate: what each text of the game is in the language, such as {\"Play\": \"Speel\", \"Wave {wave}\": \"Golf {wave}\"}. What is in braces stays, and {stars|one=star|other=stars} has a form for each kind of number. `project` lists all texts with its `languages`. null takes a translation away.", "additionalProperties": { "type": ["string", "null"] } },
        "settings": { "type": "object", "description": "Only for settings: the new values by name, such as {\"title\": \"Night garden\", \"window\": [1280, 720], \"gravity\": 0}. `project` lists all of them. null brings back the usual value. The background and the gravity are those of cameras and bodies that have none of their own, and smooth_pictures is for pictures that do not say anything else.", "minProperties": 1 },
        "columns": { "type": "integer", "minimum": 1, "maximum": Sheet::MOST, "description": "Only for picture: how many frames are next to each other." },
        "rows": { "type": "integer", "minimum": 1, "maximum": Sheet::MOST, "description": "Only for picture: how many rows of frames there are." },
        "smooth": { "type": "boolean", "description": "Only for picture: blends the pixels. Not for pixel art." },
        "sharp_when_small": { "type": "boolean", "description": "Only for picture: drawn smaller than it is, it shows single pixels and not their mean. It flickers as things move, so leave it out unless a picture needs it." },
        "edge": { "type": "integer", "minimum": 0, "maximum": 1024, "description": "Only for picture: how many pixels at each side of a frame keep their form when a sprite gets larger, such as the corners of a panel. Only what is between them is stretched. 0 stretches all of it." },
        "edge_size": { "type": "number", "minimum": 0, "description": "Only for picture: how wide such a side is in the world, 0.5 if nothing else is said." },
        "grid": { "enum": Grid::ALL.map(Grid::name), "description": "Only for picture: how the cells lie in a map with these tiles. In hexagon-rows the points are at the top and rows with an odd y are half a cell further right. In hexagon-columns the points are at the sides and columns with an odd x are half a cell further up. In isometric x goes to the lower right and y to the upper right. isometric-rows has diamonds in rows like hexagon-rows. Give the maps a `size` in the proportions of the cell, such as 1 0.5." },
        "ground": { "type": ["array", "null"], "items": { "type": "integer" }, "minItems": 4, "maxItems": 4, "description": "Only for picture: the part of a tile that lies in its cell, as left, bottom, width and height in pixels from its lower left corner. The rest sticks out and covers the cells behind it, such as a tree of 64 x 96 pixels on a diamond of 64 x 32: [0, 0, 64, 32]. null if tiles are as large as their cells." },
        "animations": {
            "type": "object",
            "description": "Only for picture: animations by name. null removes one.",
            "additionalProperties": {
                "type": ["object", "null"],
                "properties": {
                    "frames": { "type": "array", "items": { "type": "integer", "minimum": 0 }, "minItems": 2, "maxItems": 2, "description": "The first and the last frame. They are counted from 0, from left to right and then from top to bottom. A new animation that leaves it out has all frames." },
                    "speed": { "type": "number", "minimum": 0, "description": "Frames per second. If it is left out, a new animation has 8, and another keeps its speed." },
                    "repeat": { "type": "boolean", "description": "Whether it starts over at the end. If it is left out, a new animation does, and another stays as it is." }
                },
                "additionalProperties": false
            }
        }
    });
    let more = json!({
        "solid": {
            "type": "object",
            "description": format!("Only for picture: which tiles things cannot go through, by the solid part of the tile, such as {{\"full\": \"0-3 7\"}}. `none` takes it away. The names say where the solid part is. Two directions are a slope, and low and high are the halves of a gentle slope that is two tiles long. The platforms only stop what comes from above, and right and left say where a sloped one is high: {}.", TileForm::all().map(TileForm::name).collect::<Vec<_>>().join(", ")),
            "additionalProperties": { "type": "string" }
        },
        "important": { "type": "string", "description": "Only for picture: all tiles that stay visible on a map that is drawn far out, where a pixel of the screen stands for many cells, such as roads and rivers: \"2 5-7\". An empty text takes all of them away." },
        "map_colors": { "type": "object", "description": "Only for picture: the color that tiles have on a map that is drawn far out, instead of the mean of their pixels, such as {\"8a5a2b\": \"2 5-7\"}. `none` takes it away.", "additionalProperties": { "type": "string" } },
        "moving": {
            "type": "object",
            "description": "Only for picture: tiles that show several frames in turn, such as water, by their numbers, as in {\"64-67\": {\"frames\": 4, \"step\": 4, \"speed\": 6}}. In a map, use the first frame. All that are the same move at the same time. null lets them stand still.",
            "additionalProperties": {
                "type": ["object", "null"],
                "properties": {
                    "frames": { "type": "integer", "minimum": 1, "description": "How many each tile has, together with itself." },
                    "step": { "type": "integer", "minimum": 1, "description": "How many tiles further the next frame is, 1 if nothing else is said." },
                    "speed": { "type": "number", "minimum": 0, "description": "Frames per second, 8 if nothing else is said." }
                },
                "required": ["frames"],
                "additionalProperties": false
            }
        },
        "kinds": {
            "type": "object",
            "description": "Only for picture: tiles that belong together by the name of their kind, such as wall. Whoever paints with the kind gets the right edges and corners. null removes one.",
            "additionalProperties": {
                "type": ["object", "null"],
                "properties": {
                    "layouts": { "type": "object", "description": format!("Blocks of tiles in the picture, with the number of their upper left tile, such as {{\"3x3\": 0}}. {}.", Layout::ALL.map(|layout| format!("{}: {}", layout.name(), layout.about())).join(". ")), "additionalProperties": { "type": "integer", "minimum": 0 } },
                    "tiles": { "type": "object", "description": "Single tiles by number, with the three rows of cells around them. # is where the kind goes on, and the middle is the tile itself, so \"... ### ###\" is the upper side of a wall. null takes one out of the kind.", "additionalProperties": { "type": ["string", "null"] } }
                },
                "additionalProperties": false
            }
        },
        "at": { "type": "array", "items": { "type": "integer" }, "minItems": 2, "maxItems": 2, "description": "Only for paint: the lower left cell, as [x, y]. The lower left corner of the cell [0, 0] is at the place of the object." },
        "size": { "type": "array", "items": { "type": "integer", "minimum": 1 }, "minItems": 2, "maxItems": 2, "description": "Only for paint: how many cells to the right and up. Smaller `cells` repeat in it, beginning at the upper left. Without it, as many as there are `cells`, or a single one." },
        "tile": { "type": ["integer", "string", "null"], "description": "Only for paint: the name of a kind, the number of a tile, text such as 7ft1 for the tile 7 mirrored and then turned by one quarter, or null for empty cells." },
        "cells": texts("Only for paint: rows from top to bottom, with one sign for each cell, such as [\"####\", \"#..#\"]."),
        "component": { "enum": ["collider", "shape"], "description": "Only for trace: what goes around the picture. Without it, the collider, which is added if there is none." },
        "corners": { "type": "integer", "minimum": 3, "maximum": Points::MOST, "description": format!("Only for trace: the most corners that it can have, {MOST_TRACED} without it. 6 to 12 are enough for most things, and are quick.") },
        "legend": { "type": "object", "description": "Only for paint: what each sign in `cells` stands for, as in `tile`. A space leaves the cell as it is.", "additionalProperties": { "type": ["integer", "string", "null"] } },
        "file": { "type": "string", "description": "Only for import: the map, from the folder of the project or from anywhere." }
    });
    for (name, field) in more.as_object().into_iter().flatten() {
        changes[name] = field.clone();
    }
    changes
}

pub fn list() -> Value {
    let run = json!({
        "type": "string",
        "description": "The name of a saved run, such as you-3 or ai-1. Without it, the newest one."
    });
    let buttons: Vec<String> = Button::ALL.iter().map(|button| format!("{button:?}")).collect();
    let held = format!(
        "Actions, keys and mouse buttons that are down all the time. `project` lists the \
actions, which a game usually asks for. The others are: {}.",
        buttons.join(", ")
    );
    let values = json!({
        "type": "object",
        "description": "Component names, each with its fields and values, such as \
    {\"place\": {\"position\": [3, 0.5]}, \"body\": {}}. Fields that are left out keep their value, \
    and null brings back the default. A new collider without `form`, `size` and `points` takes those of \
    the shape. `points` alone make the form Free.",
        "additionalProperties": { "type": "object" }
    });
    let named = json!({
        "type": "array",
        "items": {
            "type": "object",
            "properties": {
                "object": { "type": "string", "description": "Name, id or path. A name is followed from one object to the next, such as the player of each level. Without it, how many objects have the component." },
                "component": { "type": "string" },
                "field": { "type": "string", "description": "Without it, all fields." }
            },
            "required": ["component"],
            "additionalProperties": false
        }
    });
    let mut at_the_end = named.clone();
    at_the_end["description"] =
        "Values to tell at the end of each game, such as the health of the \
hero. With `games`, also the smallest, middle and largest one, or how often each text was there."
            .into();
    let mut followed = named;
    followed["items"]["properties"]["when"] = json!({
        "type": "string",
        "description": "Lists the ticks where this is true instead of every value: < 20, >= 3, = true, \
    != nothing. For a vector, one of its numbers: y < -5."
    });
    json!([
        tool(
            "project",
            "Look at the project",
            "Builds the game and lists what it is made of: components with their fields, the \
objects of all scenes, tables of data, code files, pictures with their animations, sounds, saved runs, and what is wrong. \
Name components, objects, scenes, tables or languages to get only those, with every field, its meaning and its value.",
            json!({
                "components": texts("Components to describe in full, such as body."),
                "tables": texts("Tables of data to show with every column and row, such as weapons."),
                "languages": texts("Codes of languages to show with every text of the game and its translation, such as nl."),
                "objects": texts("Objects of any scene to show with all values, by name or id. The name of a scene lists what is in it.")
            }),
            &[],
        ),
        tool(
            "edit_scene",
            "Change the scenes",
            "Adds, changes or removes objects of a scene, their components and values, whole \
scenes, the rows of tables of data, translations, the animations of pictures, and the actions of the player. The changes are made in order and saved together, or not at all if one of them does not fit. \
One call can make and fill many scenes: give each change its own `scene`.",
            json!({
                "scene": { "type": "string", "description": "The scene that add, set, remove, paint and trace are about if they do not name their own, such as levels/cave. Without it, main." },
                "changes": {
                    "type": "array",
                    "items": {
                        "type": "object",
                        "properties": changes(&values),
                        "required": ["op"]
                    }
                }
            }),
            &["changes"],
        ),
        tool(
            "play",
            "Play the game",
            "Builds the game and plays it without a window, much faster than in real time. Saves \
the run, so that you and the user can look at every tick of it later. Starts from the beginning, \
or first repeats a saved run. Give only `run` to see whether something changed since then, and from which tick on. With \
`games`, it plays many games with other random numbers, and tells how each one ended. Those that crash or break a \
check of the game are saved. With the bot `random`, that finds mistakes in the rules, and a run that fails is \
made as short as it can be before it is saved.",
            json!({
                "inputs": {
                    "type": "array",
                    "description": "What the player does, one step after the other.",
                    "items": {
                        "type": "object",
                        "properties": {
                            "ticks": { "type": "integer", "minimum": 1, "description": "How long. 60 are one second. Only needed without `click` and `write`." },
                            "held": {
                                "type": "array",
                                "items": { "type": "string" },
                                "description": held
                            },
                            "ways": {
                                "type": "object",
                                "description": "Actions that are directions, with where they point, such as {\"move\": [1, 0]} to the right. Each part is from -1 to 1.",
                                "additionalProperties": { "type": "array", "items": { "type": "number" }, "minItems": 2, "maxItems": 2 }
                            },
                            "mouse": {
                                "description": "Where the mouse points: a place in the world as \
            [x, y], or the name or id of an object to follow. It stays where it was if this is left out.",
                                "anyOf": [
                                    { "type": "array", "items": { "type": "number" }, "minItems": 2, "maxItems": 2 },
                                    { "type": "string" }
                                ]
                            },
                            "click": {
                                "description": "Click here with the left mouse button: a place, \
            or the name or id of an object, such as a button of a menu. It takes two ticks.",
                                "anyOf": [
                                    { "type": "array", "items": { "type": "number" }, "minItems": 2, "maxItems": 2 },
                                    { "type": "string" }
                                ]
                            },
                            "write": { "type": "string", "description": "Type this, one letter in every tick. Click on an entry first, and press Enter in a step after it." },
                            "others": {
                                "type": "array",
                                "description": "What player 2 does meanwhile, player 3, and so on, if the \
            rules let them join with `world.keys.join_up_to`. Everybody in this list is there, also with {}. The step itself is for player 1.",
                                "items": {
                                    "type": "object",
                                    "properties": {
                                        "held": { "type": "array", "items": { "type": "string" } },
                                        "ways": {
                                            "type": "object",
                                            "additionalProperties": { "type": "array", "items": { "type": "number" }, "minItems": 2, "maxItems": 2 }
                                        }
                                    },
                                    "additionalProperties": false
                                }
                            },
                            "bot": {
                                "type": "string",
                                "description": "A bot from the code of the game, which `project` lists. \
            It chooses the keys and the mouse, so give only `ticks`. It may stop before they are over."
                            }
                        },
                        "additionalProperties": false
                    }
                },
                "run": { "type": "string", "description": "A saved run to repeat before `inputs`, or one for a test, such as bridge.run." },
                "level": { "type": "string", "description": "A scene to start in, as the level inside of main. Without it, that of `run`, or none." },
                "until": { "type": "integer", "minimum": 0, "description": "Repeat `run` only up to this tick." },
                "seed": { "type": "integer", "minimum": 0, "description": "For other random numbers. Not together with `run`." },
                "games": {
                    "type": "integer",
                    "minimum": 1,
                    "description": "Play this many games, each with the next seed. They are not saved. \
            Play a `seed` on its own to save it. Not together with `run`."
                },
                "changes": {
                    "type": "array",
                    "items": { "type": "object" },
                    "description": "Changes to the scenes to try out, in the form of `changes` of \
            `edit_scene`, such as [{\"op\": \"set\", \"scene\": \"parts/player\", \"object\": \"Player\", \
            \"components\": {\"player\": {\"speed\": 9}}}]. No file is changed, and only this call has them."
                },
                "values": at_the_end,
                "note": { "type": "string", "description": "What this run is for, in a few words. The user sees it." },
                "keep": { "type": "string", "description": "Also write the run to the folder `runs` of the project under this name, such as falls-through-bridge. \
            A test can repeat it from there, so that a mistake that was corrected does not come back. Not together with `games`." },
                "times": { "type": "boolean", "description": "Also tell how long the rules took, and which are the slowest. It differs a little each time. Not together with `games`." }
            }),
            &[],
        ),
        tool(
            "look",
            "Look at a tick",
            "Shows one tick of a saved run: all objects with their components, and what the rules \
logged. Name objects to see all their values, and what changed in this tick.",
            json!({
                "run": run,
                "scene": { "type": "string", "description": "Instead of a run: shows the start of a game with this scene as the level. main for no level." },
                "tick": { "type": "integer", "minimum": 0, "description": "Without it, the last one." },
                "objects": texts("Objects to show with all values, by name, id or path such as cave/Way out/Sign."),
                "components": texts("Only show these components.")
            }),
            &[],
        ),
        tool(
            "history",
            "Follow values",
            "Shows how values changed during a saved run, as a table with one row per tick. Long \
tables skip ticks, so ask for a smaller range to see each one. It also counts the objects with a component, and \
finds the ticks where something is true.",
            json!({
                "run": run,
                "values": followed,
                "first": { "type": "integer", "minimum": 0, "description": "The first tick. Without it, 0." },
                "last": { "type": "integer", "minimum": 0, "description": "The last tick. Without it, the end." }
            }),
            &["values"],
        ),
    ])
}

type Tool = fn(&Folder, Value, &mut Kept, &Calls) -> Result<String, String>;

/// Returns nothing if there is no such tool.
pub fn call(name: &str, arguments: &Value, home: &Home) -> Option<Result<String, String>> {
    let tool: Tool = match name {
        "project" => |folder, arguments, _, _| overview::project(folder, arguments),
        "edit_scene" => |folder, arguments, _, calls| edits::edit_scene(folder, arguments, calls),
        "play" => |folder, arguments, _, calls| play::play(folder, arguments, calls),
        "look" => |folder, arguments, kept, _| look::look(folder, arguments, kept),
        "history" => |folder, arguments, kept, _| look::history(folder, arguments, kept),
        _ => return None,
    };
    Some(open(arguments, home).and_then(|opened| {
        let kept = &mut home.kept.borrow_mut();
        let answer = guarded(|| tool(&opened.folder, opened.rest, kept, &home.calls));
        if !opened.is_guessed {
            return answer;
        }
        let root = opened.folder.root().display();
        let add = |text| format!("Project: {root}, the last one opened in the editor.\n\n{text}");
        answer.map(add).map_err(add)
    }))
}

/// A mistake in one tool must not take all of them away from the AI. The only thing that
/// they keep in memory from one call to the next is checked before it is used again.
fn guarded(tool: impl FnOnce() -> Result<String, String>) -> Result<String, String> {
    panic::catch_unwind(AssertUnwindSafe(tool)).unwrap_or_else(|panic| {
        let text = panic.downcast_ref::<String>().map(String::as_str);
        let text = text.or_else(|| panic.downcast_ref::<&str>().copied()).unwrap_or("no reason");
        Err(format!("This tool has a mistake and could not go on: {text}. Others still work."))
    })
}

struct Opened {
    folder: Folder,
    /// Whether the AI has to be told which project this is.
    is_guessed: bool,
    /// The arguments that are only for the tool.
    rest: Value,
}

fn open(arguments: &Value, home: &Home) -> Result<Opened, String> {
    let mut rest = if arguments.is_null() { json!({}) } else { arguments.clone() };
    let given = rest.as_object_mut().and_then(|fields| fields.remove("project"));
    let given = match given {
        None | Some(Value::Null) => None,
        Some(Value::String(path)) => Some(PathBuf::from(path)),
        // Working on another project instead could change the wrong one.
        Some(other) => return Err(format!("`project` is a folder as text, not {other}.")),
    };
    let problem = match Folder::open(given.as_ref().unwrap_or(&home.folder)) {
        Ok(folder) => return Ok(Opened { folder, is_guessed: false, rest }),
        Err(problem) => problem,
    };
    let recent = if given.is_none() { (home.recent)() } else { Vec::new() };
    match recent.iter().find_map(|path| Folder::open(path).ok()) {
        Some(folder) => Ok(Opened { folder, is_guessed: true, rest }),
        None => Err(format!(
            "{problem} Give the folder of the game as `project`. It has a Cargo.toml and scenes/main.scene."
        )),
    }
}

/// Understands the arguments of a tool. The error tells which ones it knows.
pub fn read<T: DeserializeOwned>(arguments: Value) -> Result<T, String> {
    serde_json::from_value(arguments)
        .map_err(|error| format!("These arguments do not fit: {error}."))
}

/// `1 tick`, or `3 ticks`.
pub fn count(number: usize, what: &str) -> String {
    if number == 1 { format!("1 {what}") } else { format!("{number} {what}s") }
}

#[cfg(test)]
mod tests {
    use std::path::Path;
    use std::{fs, process};

    use super::*;
    use crate::pictures::tests::write;
    use crate::runs::Runs;

    #[test]
    fn every_tool_in_the_list_can_be_called() {
        let folder = std::env::temp_dir().join("lindworm-no-project");
        let (kept, calls) = Default::default();
        let nowhere = Home { folder, recent: Vec::new, kept, calls };
        for tool in list().as_array().unwrap() {
            let name = tool["name"].as_str().unwrap();
            let answer = call(name, &json!({}), &nowhere).expect(name);
            assert!(answer.unwrap_err().contains("not a Lindworm project"), "{name}");
        }
        assert!(call("add_ball", &json!({}), &nowhere).is_none());
    }

    #[test]
    fn the_last_opened_project_stands_in_for_a_missing_one() {
        fn opened() -> Vec<PathBuf> {
            let folder = std::env::temp_dir();
            let name = |what: &str| folder.join(format!("lindworm-{what}-{}", process::id()));
            vec![name("deleted"), name("opened")]
        }
        let root = opened().remove(1);
        Folder::create(&root, "Opened").unwrap();
        let temp = std::env::temp_dir();
        let elsewhere = Home {
            folder: temp,
            recent: opened,
            kept: Default::default(),
            calls: Default::default(),
        };
        let found = open(&json!({ "tick": 3 }), &elsewhere).unwrap();
        assert_eq!((found.folder.root(), found.is_guessed), (root.as_path(), true));
        assert_eq!(found.rest, json!({ "tick": 3 }));
        let wrong = json!({ "project": opened()[0] });
        assert!(open(&wrong, &elsewhere).is_err(), "a named project is never replaced");
        let list = json!({ "project": [opened()[0]] });
        assert!(open(&list, &elsewhere).is_err(), "nor one that is named in a wrong way");
        let inside = Home {
            folder: root.clone(),
            recent: opened,
            kept: Default::default(),
            calls: Default::default(),
        };
        assert!(!open(&Value::Null, &inside).unwrap().is_guessed);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn a_menu_is_made_and_used() {
        let root = std::env::temp_dir().join(format!("lindworm-menu-ai-{}", process::id()));
        let _ = fs::remove_dir_all(&root);
        Folder::create(&root, "Menu").unwrap();
        let home = Home {
            folder: root.clone(),
            recent: Vec::new,
            kept: Default::default(),
            calls: Default::default(),
        };
        let ask = |tool: &str, arguments: Value| call(tool, &arguments, &home).expect(tool);
        let changes = json!([
            { "op": "new_scene", "scene": "menu" },
            { "op": "add", "name": "Menu", "components": { "place": {}, "overlay": {} } },
            { "op": "add", "name": "List", "parent": "Menu", "components": { "place": {}, "stack": {} } },
            { "op": "add", "from": "parts/entry", "name": "Name", "parent": "List" },
            { "op": "add", "from": "parts/button", "name": "Done", "parent": "List", "components": {
                "place": { "position": [0, -1] }, "button": { "label": "Done", "does": "Close" }
            } }
        ]);
        let done = ask("edit_scene", json!({ "scene": "menu", "changes": changes })).unwrap();
        assert!(
            done.contains("Made the scenes parts/button, parts/keyboard, parts/entry"),
            "{done}"
        );
        let listed = ask("project", json!({})).unwrap();
        assert!(listed.contains("menu_press"), "{listed}");

        let play = |inputs: Value, component: &str, field: &str| {
            let values = json!([{ "object": "Name", "component": component, "field": field }]);
            ask("play", json!({ "level": "menu", "inputs": inputs, "values": values }))
        };
        let write = json!([{ "ticks": 2 }, { "click": "Name" }, { "write": "Ada" }]);
        let played = play(write.clone(), "entry", "text").unwrap();
        assert!(played.contains("Name.entry.text: Ada"), "{played}");
        let mut close = write.as_array().unwrap().clone();
        close.extend([
            json!({ "ticks": 2, "held": ["Enter"] }),
            json!({ "click": "Done", "ticks": 5 }),
        ]);
        let played = play(json!(close), "entry", "text").unwrap();
        assert!(played.contains("Name.entry.text: not there"), "the menu is closed: {played}");
        let problem =
            play(json!([{ "ticks": 1 }, { "held": ["Enter"] }]), "entry", "text").unwrap_err();
        assert!(problem.contains("needs `ticks`"), "{problem}");
        fs::remove_dir_all(&root).unwrap();
    }

    fn tables_are_filled_and_read(
        root: &Path,
        ask: &dyn Fn(&str, Value) -> Result<String, String>,
    ) {
        let code = "use lindworm::prelude::*;\n\n/// What the shop has.\n#[derive(Row)]\npub struct \
                    Item {\n    pub price: i32,\n    pub goes_with: Vec<RowOf<Item>>,\n}\n";
        fs::write(root.join("src/items.rs"), code).unwrap();
        let main = fs::read_to_string(root.join("src/main.rs")).unwrap();
        let tables = "    }\n    tables {\n        items: items::Item,\n    }\n    // They";
        let main = main.replacen("    }\n    // They", tables, 1);
        fs::write(root.join("src/main.rs"), format!("{main}\nmod items;\n")).unwrap();
        let edit = |changes: Value| ask("edit_scene", json!({ "changes": changes }));
        let rows = json!([
            { "op": "row", "table": "items", "row": "bow", "values": { "price": 30 } },
            { "op": "row", "table": "items", "row": "long bow", "base": "bow", "place": 0,
              "values": { "goes_with": ["bow", "long bow"] } },
            { "op": "rename_row", "table": "items", "row": "bow", "name": "harp" }
        ]);
        edit(rows).unwrap();
        let shown = ask("project", json!({ "tables": ["items"] })).unwrap();
        assert!(shown.contains("items: What the shop has."), "{shown}");
        assert!(shown.contains("long bow builds on harp: goes_with harp, long bow\n"), "{shown}");
        assert!(shown.contains("  harp: price 30"), "{shown}");
        for (wrong, problem) in [
            (json!({ "op": "row", "table": "shop", "row": "x" }), "no table called `shop`"),
            (
                json!({ "op": "row", "table": "items", "row": "x", "values": { "cost": 1 } }),
                "price, goes_with",
            ),
            (
                json!({ "op": "row", "table": "items", "row": "x", "values": { "price": "much" } }),
                "items, x, price",
            ),
            (json!({ "op": "row", "table": "items", "row": "x", "base": "y" }), "no row `y`"),
            (json!({ "op": "remove_row", "table": "items", "row": "harp" }), "no row `harp`"),
        ] {
            let found = edit(json!([wrong])).unwrap_err();
            assert!(found.contains(problem), "{found}");
        }
        let listed = ask("project", json!({})).unwrap();
        assert!(listed.contains("  items: long bow, harp\n"), "{listed}");
        assert!(!listed.contains("Problem"), "{listed}");
    }

    fn texts_are_translated(ask: &dyn Fn(&str, Value) -> Result<String, String>) {
        let edit = |changes: Value| ask("edit_scene", json!({ "changes": changes }));
        let sign = json!({ "place": {}, "text": { "text": "Way {way}" } });
        let hello = json!({ "place": {}, "text": { "text": "Hello" } });
        edit(json!([
            { "op": "add", "name": "Post", "components": sign },
            { "op": "add", "name": "Greeting", "components": hello },
            { "op": "translate", "language": "nl",
              "words": { "Way {way}": "Weg {wayy}", "Gone": "Weg" } }
        ]))
        .unwrap();
        let listed = ask("project", json!({})).unwrap();
        assert!(listed.contains("translated into: nl (1 missing, 0 to check)"), "{listed}");
        assert!(listed.contains("translation of “Way {way}” does not fit"), "{listed}");
        edit(json!([
            { "op": "translate", "language": "nl",
              "words": { "Way {way}": "Weg {way}", "Gone": null } },
            { "op": "set", "object": "Post", "components": { "text": { "text": "Path {way}" } } }
        ]))
        .unwrap();
        let shown = ask("project", json!({ "languages": ["nl"] })).unwrap();
        let expected = "nl, Nederlands. Forms after a number: one, other.
  missing: \"Hello\": \"\"
  to check, the text was changed since: \"Path {way}\": \"Weg {way}\"";
        assert_eq!(shown, expected);
        for (wrong, problem) in [
            (json!({ "op": "translate", "language": "en" }), "written in `en`"),
            (json!({ "op": "translate", "language": "low dutch" }), "not the code"),
            (json!({ "op": "remove_language", "language": "de" }), "It has: nl"),
        ] {
            let found = edit(json!([wrong])).unwrap_err();
            assert!(found.contains(problem), "{found}");
        }
        edit(json!([{ "op": "remove_language", "language": "nl" }])).unwrap();
        assert!(!ask("project", json!({})).unwrap().contains("translated into"));
    }

    #[test]
    fn scenes_are_placed_played_and_looked_at() {
        let root = std::env::temp_dir().join(format!("lindworm-scenes-ai-{}", process::id()));
        let _ = fs::remove_dir_all(&root);
        Folder::create(&root, "Caves").unwrap();
        let home = Home {
            folder: root.clone(),
            recent: Vec::new,
            kept: Default::default(),
            calls: Default::default(),
        };
        let ask = |tool: &str, arguments: Value| call(tool, &arguments, &home).expect(tool);
        let edit = |scene: &str, changes: Value| {
            ask("edit_scene", json!({ "scene": scene, "changes": changes }))
        };
        let code = "use lindworm::prelude::*;\n\n#[derive(Component)]\npub struct Door {\n    \
                    pub leads_to: SceneFile,\n}\n";
        fs::write(root.join("src/door.rs"), code).unwrap();
        let main = fs::read_to_string(root.join("src/main.rs")).unwrap();
        let main = main.replacen("components {", "components {\n        door: door::Door,", 1);
        fs::write(root.join("src/main.rs"), format!("{main}\nmod door;\n")).unwrap();

        let size = |value: Value| json!({ "place": {}, "shape": { "size": value } });
        let portal = json!([
            { "op": "new_scene", "scene": "portal" },
            { "op": "add", "name": "Portal", "components": size(json!([2, 3])) },
            { "op": "add", "name": "Glow", "parent": "Portal", "components": size(json!([1, 2])) }
        ]);
        edit("portal", portal).unwrap();
        let cave = json!([
            { "op": "new_scene", "scene": "levels/cave" },
            { "op": "add", "from": "portal" },
            { "op": "add", "from": "portal", "name": "Way on" },
            // The default of a size, which the copy must keep as its own.
            { "op": "set", "object": "Way on", "components": { "shape": { "size": [1, 1] } } }
        ]);
        let done = edit("levels/cave", cave).unwrap();
        assert!(done.contains("as a copy of portal with place, shape"), "{done}");

        let listed = ask("project", json!({})).unwrap();
        assert!(listed.contains("\nlevels/cave:\n  Portal ("), "{listed}");
        assert!(listed.contains("): portal scene, place, shape\n"), "{listed}");
        assert!(!listed.contains("Problem"), "{listed}");
        let shown = ask("project", json!({ "objects": ["Way on"] })).unwrap();
        assert!(shown.contains("in the scene levels/cave, a copy of portal"), "{shown}");
        assert!(shown.contains("size: 1 1"), "{shown}");

        let remove = json!([{ "op": "remove", "object": "Way on", "components": ["body"] }]);
        let problem = edit("levels/cave", remove).unwrap_err();
        assert!(problem.contains("Way on has no `body` of its own"), "{problem}");
        let problem = edit("caves", json!([{ "op": "add", "name": "Lamp" }])).unwrap_err();
        assert!(problem.contains("There are: main, levels/cave, portal."), "{problem}");
        let problem = edit("portal", json!([{ "op": "add", "from": "levels/cave" }])).unwrap_err();
        assert!(problem.contains("levels/cave already has portal inside of it"), "{problem}");
        let second = json!([{ "op": "add", "name": "Post" }]);
        let problem = edit("portal", second).unwrap_err();
        assert!(problem.contains("levels/cave: Way on: `portal` cannot be placed"), "{problem}");
        let gone = json!([{ "op": "remove_scene", "scene": "portal" }]);
        let problem = edit("main", gone).unwrap_err();
        assert!(problem.contains("there is no scene called `portal`"), "{problem}");
        let renamed = json!([{ "op": "rename_scene", "scene": "portal", "name": "doors/gate" }]);
        let exit = json!([
            { "op": "add", "name": "Exit", "components": { "door": { "leads_to": "portal" } } }
        ]);
        edit("main", exit).unwrap();
        edit("main", renamed).unwrap();
        let shown = ask("project", json!({ "objects": ["Exit"] })).unwrap();
        assert!(shown.contains("leads_to: doors/gate"), "{shown}");
        assert!(root.join("scenes/doors/gate.scene").exists());
        pictures_keep_their_animations(&root, &ask);
        tables_are_filled_and_read(&root, &ask);
        texts_are_translated(&ask);
        assert!(!root.join("scenes/portal.scene").exists());

        let start = ask("look", json!({ "scene": "levels/cave" })).unwrap();
        assert!(start.contains("levels/cave/Way on/Glow (#"), "{start}");
        let inside = json!({ "scene": "levels/cave", "objects": ["cave/way on/glow"] });
        let inside = ask("look", inside).unwrap();
        assert!(inside.contains("size: 1 2"), "{inside}");

        let problem = ask("play", json!({ "level": "cave", "inputs": [{ "ticks": 2 }] }));
        assert!(problem.unwrap_err().contains("There are: main, doors/gate, levels/cave."));
        ask("play", json!({ "level": "levels/cave", "inputs": [{ "ticks": 2 }] })).unwrap();
        // A run that does not go as it was saved is told, also with the same code.
        let runs = Runs::of(&Folder::open(&root).unwrap());
        let mut saved = runs.load("ai-1").unwrap();
        let seen = ask("look", json!({ "run": "ai-1" })).unwrap();
        assert!(!seen.contains("another log"), "{seen}");
        saved.log.push((1, "never written".to_owned()));
        runs.write("ai-1", &saved).unwrap();
        let seen = ask("look", json!({ "run": "ai-1" })).unwrap();
        assert!(
            seen.contains("another log from tick 1 on") && seen.contains("newer engine"),
            "{seen}"
        );
        assert!(!seen.contains("The code changed"), "{seen}");
        let again = ask("play", json!({ "run": "ai-1" })).unwrap();
        assert!(again.contains("The state is the same on all "), "{again}");
        let problem = ask("play", json!({ "run": "ai-1", "until": 3 })).unwrap_err();
        assert!(problem.contains("ai-1 has no tick 3. It ends after 2."), "{problem}");
        let values = |object: &str| json!({ "run": "ai-2", "values": [{ "object": object, "component": "shape" }] });
        let problem = ask("history", values("Glow")).unwrap_err();
        assert!(problem.contains("levels/cave/Way on/Glow (#"), "{problem}");
        let table = ask("history", values("Way on/Glow")).unwrap();
        assert!(table.contains("levels/cave/Way on/Glow (#"), "the level was kept: {table}");

        a_name_is_followed_through_levels(&root, &ask);

        // What the player had chosen before a run is a part of its start.
        // After the settings of the game, because what a player chose differs from those.
        saved.scene = saved.scene.replacen("\n\nobject", "\n\nown_setting 3 gold\n\nobject", 1);
        runs.write("you-1", &saved).unwrap();
        let kept = json!({ "run": "you-1", "note": "with gold", "keep": "rich" });
        let played = ask("play", kept.clone()).unwrap();
        assert!(played.contains("include_str!(\"../runs/rich.run\")"), "{played}");
        let newest = runs.summaries(&[]).into_iter().find(|run| run.note == "with gold");
        let repeated = runs.load(&newest.expect("the run").listed.name).unwrap();
        assert!(repeated.scene.contains("\nown_setting 3 gold\n"), "{}", repeated.scene);
        // It is also in the file for a test, which can be used like any other run.
        assert_eq!(runs.load("rich.run").unwrap().scene, repeated.scene);
        let listed = ask("project", json!({})).unwrap();
        assert!(listed.contains("Runs that tests can repeat, in runs: rich.run\n"), "{listed}");
        let again = ask("play", json!({ "run": "rich.run" })).unwrap();
        assert!(again.contains("Compared with rich.run: The log is the same"), "{again}");
        let seen = ask("look", json!({ "run": "rich.run" })).unwrap();
        assert!(seen.contains("Kept when the game is closed: own_setting 3 gold\n"), "{seen}");
        assert!(ask("play", kept).unwrap_err().contains("There is a file runs/rich.run already."));
        let many = json!({ "games": 2, "keep": "many", "inputs": [{ "ticks": 1 }] });
        assert!(ask("play", many).unwrap_err().contains("Only a single game"));

        // A file is in the way of the folder of the runs.
        fs::remove_dir_all(root.join(".lindworm/runs")).unwrap();
        fs::write(root.join(".lindworm/runs"), "").unwrap();
        let played = ask("play", json!({ "inputs": [{ "ticks": 2 }] })).unwrap();
        assert!(played.contains("Cannot save the run: ") && played.contains("2 ticks"), "{played}");
        many_scenes_are_filled_at_once(&root, &ask);
        // Windows does not remove the folder that the kept game runs in.
        drop(home);
        fs::remove_dir_all(root).unwrap();
    }

    fn a_name_is_followed_through_levels(
        root: &Path,
        ask: &dyn Fn(&str, Value) -> Result<String, String>,
    ) {
        let changes = ["one", "two"].iter().zip([1, 2]).flat_map(|(level, x)| {
            let components = json!({ "place": { "position": [x, 0] } });
            [
                json!({ "op": "new_scene", "scene": level }),
                json!({ "op": "add", "scene": level, "name": "Runner", "components": components }),
            ]
        });
        ask("edit_scene", json!({ "changes": changes.collect::<Vec<_>>() })).unwrap();
        let rule = "\nfn go_on(world: &mut World) {\n    if world.tick == 4 {\n        \
                    world.open_level(\"two\");\n    }\n}\n";
        let main = fs::read_to_string(root.join("src/main.rs")).unwrap();
        let main = main.replacen("systems {", "systems {\n        go_on,", 1).replacen(
            "lindworm::project!",
            "use lindworm::prelude::*;\n\nlindworm::project!",
            1,
        );
        fs::write(root.join("src/main.rs"), main + rule).unwrap();

        ask("play", json!({ "level": "one", "inputs": [{ "ticks": 9 }] })).unwrap();
        let place = json!([{ "object": "Runner", "component": "place", "field": "position" }]);
        let table = ask("history", json!({ "values": place })).unwrap();
        assert!(table.contains("`Runner` was #") && table.contains(" from tick 4."), "{table}");
        assert!(table.contains("\n0 | 1 0\n4 | 2 0\n9 | 2 0\n"), "{table}");
    }

    fn many_scenes_are_filled_at_once(
        root: &Path,
        ask: &dyn Fn(&str, Value) -> Result<String, String>,
    ) {
        let room = |number: u32| {
            let scene = format!("rooms/{number}");
            // The next room is only made after this one.
            let door = json!({ "door": { "leads_to": format!("rooms/{}", (number + 1) % 30) } });
            [
                json!({ "op": "new_scene", "scene": scene }),
                json!({ "op": "add", "scene": scene, "name": "Room" }),
                json!({ "op": "add", "scene": scene, "name": "Door", "parent": "Room", "components": door }),
            ]
        };
        let mut rooms: Vec<Value> = (0..30).flat_map(room).collect();
        rooms.push(json!({ "op": "add", "name": "Key" }));
        let mut wrong = rooms.clone();
        wrong.push(json!({ "op": "remove", "scene": "rooms/7", "object": "Key" }));
        let problem = ask("edit_scene", json!({ "changes": wrong })).unwrap_err();
        assert!(problem.contains("Change 92 in rooms/7 does not fit: "), "{problem}");
        assert!(!root.join("scenes/rooms").exists(), "all of it or nothing");

        let done = ask("edit_scene", json!({ "scene": "levels/cave", "changes": rooms })).unwrap();
        assert!(done.contains("\nAdded Key (") && done.contains("\nrooms/7: 2 changes"), "{done}");
        let shown = ask("project", json!({ "objects": ["Key"] })).unwrap();
        assert!(shown.contains("in the scene levels/cave"), "{shown}");
        let set = json!({ "op": "set", "scene": "rooms/7", "object": "Door", "name": "Way out" });
        let done = ask("edit_scene", json!({ "changes": [set] })).unwrap();
        assert!(done.contains("\nrooms/7: Changed Way out ("), "{done}");
        big_scenes_can_be_listed(ask);
    }

    fn big_scenes_can_be_listed(ask: &dyn Fn(&str, Value) -> Result<String, String>) {
        let coin =
            |number: u32| json!({ "op": "add", "scene": "mine", "name": format!("Coin {number}") });
        let mut changes = vec![json!({ "op": "new_scene", "scene": "mine" })];
        changes.extend((0..160).map(coin));
        changes.push(json!({ "op": "new_scene", "scene": "zoo" }));
        changes.push(json!({ "op": "add", "scene": "zoo", "name": "Bear" }));
        ask("edit_scene", json!({ "changes": changes })).unwrap();
        let all = ask("project", json!({})).unwrap();
        assert!(all.contains("\nmine (160 objects, not all listed):\n"), "{all}");
        assert!(all.contains("\nTo see all of a scene, name it in `objects`.\n"), "{all}");
        assert!(all.contains("\nzoo: Bear (") && !all.contains("Coin 159"), "{all}");
        let mine = ask("project", json!({ "objects": ["mine"] })).unwrap();
        assert!(mine.starts_with("mine:\n  Coin 0 (") && mine.contains("\n  Coin 159 ("), "{mine}");
        let problem = ask("project", json!({ "objects": ["zoos"] })).unwrap_err();
        assert!(problem.contains("There is no scene called `zoos`."), "{problem}");
    }

    /// Neither fewer frames nor a damaged file may cost an animation.
    fn pictures_keep_their_animations(
        root: &Path,
        ask: &dyn Fn(&str, Value) -> Result<String, String>,
    ) {
        write(&Folder::open(root).unwrap(), "lamp.png", 32, 16);
        let picture = |columns: u32, animations: Value| {
            let mut change = json!({ "op": "picture", "picture": "lamp.png", "columns": columns });
            change["animations"] = animations;
            ask("edit_scene", json!({ "changes": [change] }))
        };
        let both = json!({ "glow": { "frames": [2, 3] }, "idle": { "frames": [0, 0] } });
        picture(4, both).unwrap();
        let problem = picture(2, json!({})).unwrap_err();
        assert!(problem.contains("frames that do not exist: glow."), "{problem}");
        picture(2, json!({ "glow": { "frames": [0, 1] } })).unwrap();

        let file = root.join("animations/lamp.png.frames");
        fs::write(&file, "half a file").unwrap();
        let problem = picture(4, json!({})).unwrap_err();
        assert!(problem.contains("animations/lamp.png.frames is damaged"), "{problem}");
        assert_eq!(fs::read_to_string(&file).unwrap(), "half a file");
        let played = ask("play", json!({ "games": 1, "inputs": [{ "ticks": 1 }] })).unwrap();
        assert!(played.contains("lamp.png counts as a single frame"), "{played}");
        let last = json!({ "games": 2, "seed": u64::MAX, "inputs": [{ "ticks": 1 }] });
        let played = ask("play", last).unwrap();
        assert!(played.contains("\n  seed 0: 1 tick"), "it goes on from the start: {played}");
        fs::remove_file(file).unwrap();
    }

    #[test]
    fn a_panic_in_a_tool_is_an_answer() {
        let nothing: Vec<u32> = Vec::new();
        let problem = guarded(|| Ok(nothing[2].to_string())).unwrap_err();
        assert!(problem.contains("could not go on: index out of bounds"), "{problem}");
        assert_eq!(guarded(|| Ok("fine".to_owned())), Ok("fine".to_owned()));
    }

    #[test]
    fn the_manual_is_where_the_instructions_say() {
        for page in ["code.md", "objects.md"] {
            assert!(Path::new(&manual()).join(page).exists(), "{page}");
        }
    }
}
