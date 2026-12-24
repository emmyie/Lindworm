//! Work with the text of the `Cargo.toml` of a game.

/// Cargo writes the versions of all that a feature of the game itself needs into
/// `Cargo.lock`, but not of what only the command line turns on.
const FEATURE: &str = "\
# An export turns this on, for a window of its own. As it is named here, cargo also
# writes the versions of all that this needs into Cargo.lock.
exported = [\"lindworm/window\"]
";

/// The manifest with the feature that exports turn on, or nothing if it has it
/// already. Projects made with 0.1.2 and before do not have it.
pub fn with_export_feature(cargo: &str) -> Option<String> {
    let lines: Vec<&str> = cargo.split_inclusive('\n').collect();
    let Some(start) = lines.iter().position(|line| header(line) == "[features]") else {
        let end = if cargo.ends_with('\n') { "" } else { "\n" };
        return Some(format!("{cargo}{end}\n[features]\n{FEATURE}"));
    };
    let mut table = lines[start + 1..].iter().take_while(|line| !header(line).starts_with('['));
    let is_there = table.any(|line| {
        line.split_once('=').is_some_and(|(key, _)| key.trim().trim_matches('"') == "exported")
    });
    if is_there {
        return None;
    }
    let before = lines[..=start].concat();
    let end = if before.ends_with('\n') { "" } else { "\n" };
    Some(format!("{before}{end}{FEATURE}{}", lines[start + 1..].concat()))
}

/// A line without its comment and spaces, to compare it with `[table]`.
fn header(line: &str) -> String {
    let code = line.split('#').next().unwrap_or_default();
    code.split_whitespace().collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_feature_is_added_once_and_nothing_else_changes() {
        let plain = "[package]\nname = \"moth\"\n\n[workspace]\n";
        let added = with_export_feature(plain).unwrap();
        assert_eq!(added, format!("{plain}\n[features]\n{FEATURE}"));
        assert_eq!(with_export_feature(&added), None);

        let own = "[features] # mine\r\nfast = []\r\n\r\n[dependencies]\r\nexported = \"1\"\r\n";
        let added = with_export_feature(own).unwrap();
        assert_eq!(added, own.replace("# mine\r\n", &format!("# mine\r\n{FEATURE}")));
        assert_eq!(with_export_feature(&added), None);
        let open = with_export_feature("[features]").unwrap();
        assert_eq!(open, format!("[features]\n{FEATURE}"));
    }

    #[test]
    fn new_projects_have_the_feature_from_the_start() {
        for cargo in [
            include_str!("../../../template/Cargo.toml"),
            include_str!("../../../../../games/arena/Cargo.toml"),
        ] {
            assert_eq!(with_export_feature(cargo), None);
            assert!(cargo.replace("\r\n", "\n").contains(FEATURE), "{cargo}");
        }
    }
}
