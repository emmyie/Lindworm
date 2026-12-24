use std::path::PathBuf;

use lindworm_world::Button;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};

use super::{Home, edits, look, overview, play};
use crate::project::{Folder, manual};

/// What an AI should know before it uses the tools.
pub fn instructions() -> String {
    format!(
        "Lindworm is an engine for 2D games. A game is a folder with a scene (scenes/main.scene) \
and components written in Rust (src). Edit the code as files. Everything else is done with these \
tools.\n\
- Start with `project`. It lists what exists, and tells whether the code builds.\n\
- Read {manual}/code.md before you write components, and {manual}/objects.md for scenes and \
physics.\n\
- A game runs at 60 ticks per second. The same code, scene, seed and inputs always give the same \
run, so every run can be repeated and looked at tick by tick.\n\
- To find a bug, look at a run where it happened, and follow the values with `history` and `look`. \
The user's own runs are called you-1, you-2 and so on.\n\
- After a fix, repeat that run with `play`. It uses the code and the scene as they are now.\n\
- To get further than keys planned in advance can, let `play` use a bot: a function in the code of \
the game that sees the world and chooses the keys in every tick. {manual}/code.md shows how to \
write one.\n\
- Pictures are PNG files in the folder pictures. Put them there as files, and use `edit_scene` to \
cut them into frames and to name their animations. Every picture has its own size and frames, so \
look at the file first.\n\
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

pub fn list() -> Value {
    let texts = |about: &str| json!({ "type": "array", "items": { "type": "string" }, "description": about });
    let run = json!({
        "type": "string",
        "description": "The name of a saved run, such as you-3 or ai-1. Without it, the newest one."
    });
    let buttons: Vec<String> = Button::ALL.iter().map(|button| format!("{button:?}")).collect();
    let values = json!({
        "type": "object",
        "description": "Component names, each with its fields and values, such as \
    {\"place\": {\"position\": [3, 0.5]}, \"body\": {}}. Fields that are left out keep their value, \
    and null brings back the default.",
        "additionalProperties": { "type": "object" }
    });
    json!([
        tool(
            "project",
            "Look at the project",
            "Builds the game and lists what it is made of: components with their fields, objects \
in the scene, code files, pictures with their animations, saved runs, and what is wrong. Name components or \
objects to get only those, with every field, its meaning and its value.",
            json!({
                "components": texts("Components to describe in full, such as body."),
                "objects": texts("Objects of the scene to show with all values, by name or id.")
            }),
            &[],
        ),
        tool(
            "edit_scene",
            "Change the scene",
            "Adds, changes or removes objects of the scene, their components and values, and \
the animations of pictures. The changes are made in order and saved together, or not at all if one of them does not fit.",
            json!({
                "changes": {
                    "type": "array",
                    "items": {
                        "type": "object",
                        "properties": {
                            "op": {
                                "enum": ["add", "set", "remove", "picture"],
                                "description": "add: a new object with `name`. set: changes \
            `object`, and adds components that it does not have yet. remove: removes `object` with everything \
            inside of it, or only its `components`. picture: says how `picture` is cut into frames, and which \
            of them are its `animations`. All objects with the picture share this."
                            },
                            "object": { "type": "string", "description": "Name or id. For set and remove." },
                            "name": { "type": "string", "description": "The name of a new object, or a new name." },
                            "parent": {
                                "type": ["string", "null"],
                                "description": "Name or id of the object it is inside of, or null for none."
                            },
                            "components": {
                                "anyOf": [values, texts("Only for remove: the names of components.")]
                            },
                            "picture": { "type": "string", "description": "Only for picture: the name of the file, such as player.png." },
                            "columns": { "type": "integer", "minimum": 1, "maximum": 64, "description": "Only for picture: how many frames are next to each other." },
                            "rows": { "type": "integer", "minimum": 1, "maximum": 64, "description": "Only for picture: how many rows of frames there are." },
                            "smooth": { "type": "boolean", "description": "Only for picture: blends the pixels. Not for pixel art." },
                            "animations": {
                                "type": "object",
                                "description": "Only for picture: animations by name. null removes one.",
                                "additionalProperties": {
                                    "type": ["object", "null"],
                                    "properties": {
                                        "frames": { "type": "array", "items": { "type": "integer", "minimum": 0 }, "minItems": 2, "maxItems": 2, "description": "The first and the last frame. They are counted from 0, from left to right and then from top to bottom." },
                                        "speed": { "type": "number", "minimum": 0, "description": "Frames per second. 8 if it is left out." },
                                        "repeat": { "type": "boolean", "description": "Whether it starts over at the end. true if it is left out." }
                                    },
                                    "additionalProperties": false
                                }
                            }
                        },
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
or first repeats a saved run. Give only `run` to see whether something changed since then. With \
`games`, it plays many games with other random numbers, and tells how each one ended.",
            json!({
                "inputs": {
                    "type": "array",
                    "description": "What the player does, one step after the other.",
                    "items": {
                        "type": "object",
                        "properties": {
                            "ticks": { "type": "integer", "minimum": 1, "description": "How long. 60 are one second." },
                            "held": {
                                "type": "array",
                                "items": { "enum": buttons },
                                "description": "Keys and mouse buttons that are down all the time."
                            },
                            "mouse": {
                                "description": "Where the mouse points: a place in the world as \
            [x, y], or the name or id of an object to follow. It stays where it was if this is left out.",
                                "anyOf": [
                                    { "type": "array", "items": { "type": "number" }, "minItems": 2, "maxItems": 2 },
                                    { "type": "string" }
                                ]
                            },
                            "bot": {
                                "type": "string",
                                "description": "A bot from the code of the game, which `project` lists. \
            It chooses the keys and the mouse, so leave out `held` and `mouse`. It may stop before `ticks` are over."
                            }
                        },
                        "required": ["ticks"],
                        "additionalProperties": false
                    }
                },
                "run": { "type": "string", "description": "A saved run to repeat before `inputs`." },
                "until": { "type": "integer", "minimum": 0, "description": "Repeat `run` only up to this tick." },
                "seed": { "type": "integer", "minimum": 0, "description": "For other random numbers. Not together with `run`." },
                "games": {
                    "type": "integer",
                    "minimum": 1,
                    "maximum": play::MOST_GAMES,
                    "description": "Play this many games, each with the next seed. They are not saved. \
            Play a `seed` on its own to save it. Not together with `run`."
                },
                "note": { "type": "string", "description": "What this run is for, in a few words. The user sees it." }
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
                "tick": { "type": "integer", "minimum": 0, "description": "Without it, the last one." },
                "objects": texts("Objects to show with all values, by name or id."),
                "components": texts("Only show these components.")
            }),
            &[],
        ),
        tool(
            "history",
            "Follow values",
            "Shows how values changed during a saved run, as a table with one row per tick. Long \
tables skip ticks, so ask for a smaller range to see each one.",
            json!({
                "run": run,
                "values": {
                    "type": "array",
                    "minItems": 1,
                    "items": {
                        "type": "object",
                        "properties": {
                            "object": { "type": "string", "description": "Name or id." },
                            "component": { "type": "string" },
                            "field": { "type": "string", "description": "Without it, all fields." }
                        },
                        "required": ["object", "component"],
                        "additionalProperties": false
                    }
                },
                "first": { "type": "integer", "minimum": 0, "description": "The first tick. Without it, 0." },
                "last": { "type": "integer", "minimum": 0, "description": "The last tick. Without it, the end." }
            }),
            &["values"],
        ),
    ])
}

/// Returns nothing if there is no such tool.
pub fn call(name: &str, arguments: &Value, home: &Home) -> Option<Result<String, String>> {
    let tool = match name {
        "project" => overview::project,
        "edit_scene" => edits::edit_scene,
        "play" => play::play,
        "look" => look::look,
        "history" => look::history,
        _ => return None,
    };
    Some(open(arguments, home).and_then(|opened| {
        let answer = tool(&opened.folder, opened.rest);
        if !opened.is_guessed {
            return answer;
        }
        let root = opened.folder.root().display();
        let add = |text| format!("Project: {root}, the last one opened in the editor.\n\n{text}");
        answer.map(add).map_err(add)
    }))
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
    let given = given.as_ref().and_then(Value::as_str).map(PathBuf::from);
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

    #[test]
    fn every_tool_in_the_list_can_be_called() {
        let folder = std::env::temp_dir().join("lindworm-no-project");
        let nowhere = Home { folder, recent: Vec::new };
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
        let elsewhere = Home { folder: std::env::temp_dir(), recent: opened };
        let found = open(&json!({ "tick": 3 }), &elsewhere).unwrap();
        assert_eq!((found.folder.root(), found.is_guessed), (root.as_path(), true));
        assert_eq!(found.rest, json!({ "tick": 3 }));
        let wrong = json!({ "project": opened()[0] });
        assert!(open(&wrong, &elsewhere).is_err(), "a named project is never replaced");
        let inside = Home { folder: root.clone(), recent: opened };
        assert!(!open(&Value::Null, &inside).unwrap().is_guessed);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn the_manual_is_where_the_instructions_say() {
        for page in ["code.md", "objects.md"] {
            assert!(Path::new(&manual()).join(page).exists(), "{page}");
        }
    }
}
