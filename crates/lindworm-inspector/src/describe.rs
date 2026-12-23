use std::collections::HashMap;
use std::fmt::Debug;

/// One value inside a state.
#[derive(PartialEq, Eq, Debug)]
pub struct Line {
    pub depth: usize,
    pub name: String,
    /// Empty for a group, whose values are on the lines below it.
    pub value: String,
    /// The names of all groups around it and its own, which is unique.
    path: String,
}

/// Lists every value in `state`, using what `#[derive(Debug)]` prints.
pub fn describe(state: &dyn Debug) -> Vec<Line> {
    let text = format!("{state:#?}");
    let mut lines = Vec::new();
    let mut path: Vec<String> = Vec::new();
    for line in text.lines() {
        let content = line.trim_start();
        let indent = (line.len() - content.len()) / 4;
        let content = content.trim_end_matches(',');
        let opens = content.ends_with(['{', '[', '(']);
        if content.starts_with(['}', ']', ')']) || (indent == 0 && opens) {
            continue;
        }
        let (name, value) = match content.split_once(": ") {
            Some((name, _)) if opens => (name, ""),
            Some((name, value)) => (name, value),
            None if opens => (content.trim_end_matches([' ', '{', '[', '(']), ""),
            None => ("", content),
        };
        let value = if matches!(value, "{}" | "[]") { "none" } else { value };
        let depth = indent.saturating_sub(1);
        path.truncate(depth);
        path.push(if name.is_empty() { lines.len().to_string() } else { name.to_owned() });
        let (name, value) = (name.replace('_', " "), value.to_owned());
        lines.push(Line { depth, name, value, path: path.join("/") });
    }
    lines
}

/// Says for each line of `after` whether its value is different in `before`.
pub fn changed(before: &[Line], after: &[Line]) -> Vec<bool> {
    let before: HashMap<&str, &str> =
        before.iter().map(|line| (line.path.as_str(), line.value.as_str())).collect();
    after.iter().map(|line| before.get(line.path.as_str()) != Some(&line.value.as_str())).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use lindworm_sim::{Fx, Pool, Vec2};

    #[derive(Debug)]
    #[expect(dead_code, reason = "only read through Debug")]
    struct World {
        door_open: bool,
        rocks: Pool<Rock>,
        birds: Pool<Rock>,
    }

    #[derive(Debug)]
    #[expect(dead_code, reason = "only read through Debug")]
    struct Rock {
        position: Vec2,
        weight: Option<u8>,
    }

    fn world(weight: u8) -> World {
        let mut rocks = Pool::new();
        let position = Vec2 { x: Fx::int(2), y: Fx::int(-1) };
        rocks.spawn_later(Rock { position, weight: Some(weight) });
        rocks.apply_changes();
        World { door_open: true, rocks, birds: Pool::new() }
    }

    #[test]
    fn lists_nested_values_and_finds_the_changed_ones() {
        let lines = describe(&world(3));
        let shown: Vec<String> = lines
            .iter()
            .map(|line| format!("{}{}={}", "  ".repeat(line.depth), line.name, line.value))
            .collect();
        assert_eq!(
            shown,
            [
                "door open=true",
                "rocks=",
                "  #0.0=",
                "    position=(2.00000, -1.00000)",
                "    weight=",
                "      =3",
                "birds=none",
            ]
        );
        let changed = changed(&describe(&world(4)), &lines);
        assert_eq!(changed, [false, false, false, false, false, true, false]);
    }
}
