//! Work with the text of the `Cargo.toml` of a game.

/// Cargo writes the versions of all that a feature of the game itself needs into
/// `Cargo.lock`, but not of what only the command line turns on.
const FEATURE: &str = "\
# An export turns this on, for a window of its own. As it is named here, cargo also
# writes the versions of all that this needs into Cargo.lock.
exported = [\"lindworm/window\"]
";
const OVERFLOW_CHECKS: &str = "\
# Integer overflow in game rules is a bug, in tests of a release build too.
overflow-checks = true
";
const ABOUT_VERSION: &str = "# The version of the editor that this project was last opened with.\n";
const OWN_TABLE: &str = "package.metadata.lindworm";

/// The manifest with the feature that exports turn on, or nothing if it has it
/// already. Projects made with 0.1.2 and before do not have it. Here and below, a
/// table that is written in a way where nothing can be added safely stays as it is.
pub fn with_export_feature(cargo: &str) -> Option<String> {
    with_key(cargo, "features", "exported", FEATURE)
}

/// The manifest with checks for numbers that get too large, or nothing if it says
/// already whether it wants them.
pub fn with_overflow_checks(cargo: &str) -> Option<String> {
    with_key(cargo, "profile.release", "overflow-checks", OVERFLOW_CHECKS)
}

/// The version of the editor that the project was last opened with. Projects of
/// 0.1.3 and before do not say it.
pub fn version(cargo: &str) -> Option<String> {
    let (_, line) = lines_of(cargo, OWN_TABLE).find(|(_, line)| key(line) == "version")?;
    line.split(['"', '\'']).nth(1).map(str::to_owned)
}

pub fn with_version(cargo: &str, version: &str) -> String {
    let new = format!("version = \"{version}\"\n");
    let old = lines_of(cargo, OWN_TABLE).find(|(_, line)| key(line) == "version");
    match old {
        Some((start, line)) => {
            let end = start + line.trim_end().len();
            format!("{}{}{}", &cargo[..start], new.trim_end(), &cargo[end..])
        }
        None => with_key(cargo, OWN_TABLE, "version", &format!("{ABOUT_VERSION}{new}"))
            .unwrap_or_else(|| cargo.to_owned()),
    }
}

/// Adds lines to the start of a table, unless it has the key already.
fn with_key(cargo: &str, table: &str, wanted: &str, lines: &str) -> Option<String> {
    let has_key = lines_of(cargo, table).any(|(_, line)| key(line) == wanted);
    if has_key || is_made_elsewhere(cargo, table) {
        return None;
    }
    let mut at = 0;
    for line in cargo.split_inclusive('\n') {
        at += line.len();
        if header(line) == Some(names(table)) {
            let end = if line.ends_with('\n') { "" } else { "\n" };
            return Some(format!("{}{end}{lines}{}", &cargo[..at], &cargo[at..]));
        }
    }
    let end = if cargo.ends_with('\n') { "" } else { "\n" };
    Some(format!("{cargo}{end}\n[{table}]\n{lines}"))
}

/// Whether the table comes from a line in another one, such as `release.lto = true`
/// or `release = { lto = true }` in `[profile]`. It cannot have a header then.
fn is_made_elsewhere(cargo: &str, table: &str) -> bool {
    let table = names(table);
    let mut place = Vec::new();
    for line in cargo.lines() {
        if let Some(header) = header(line) {
            place = header;
        } else if place.len() < table.len() && line.contains('=') {
            let made = [place.as_slice(), &names(key(line))].concat();
            if made.iter().zip(&table).all(|(made, wanted)| made == wanted) {
                return true;
            }
        }
    }
    false
}

/// The lines of a table, and where each of them starts.
fn lines_of<'a>(cargo: &'a str, table: &str) -> impl Iterator<Item = (usize, &'a str)> {
    let table = names(table);
    let mut at = 0;
    let lines = cargo.split_inclusive('\n').map(move |line| {
        at += line.len();
        (at - line.len(), line)
    });
    let inside = lines.skip_while(move |(_, line)| header(line).as_ref() != Some(&table)).skip(1);
    inside.take_while(|(_, line)| header(line).is_none())
}

fn key(line: &str) -> &str {
    line.split_once('=').map_or("", |(key, _)| key.trim().trim_matches('"'))
}

/// The names in the header of a table, or nothing for any other line.
fn header(line: &str) -> Option<Vec<String>> {
    let code = line.split('#').next()?.trim();
    let inside = code.strip_prefix('[')?.strip_suffix(']')?;
    Some(names(inside.trim_matches(['[', ']'])))
}

/// The names in a path such as `profile.release`.
fn names(path: &str) -> Vec<String> {
    path.split('.').map(|name| name.trim().trim_matches(['"', '\'']).to_owned()).collect()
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
            include_str!("../../template/Cargo.toml"),
            include_str!("../../../../games/arena/Cargo.toml"),
        ] {
            assert_eq!(with_export_feature(cargo), None);
            assert_eq!(with_overflow_checks(cargo), None);
            assert!(cargo.replace("\r\n", "\n").contains(FEATURE), "{cargo}");
        }
    }

    #[test]
    fn the_version_is_read_and_changed_in_its_place() {
        let old = "[package]\nname = \"moth\"\nversion = \"9.9.9\"\n";
        assert_eq!(version(old), None, "that is the version of the game");
        let marked = with_version(old, "0.1.4");
        assert_eq!(
            marked,
            format!("{old}\n[package.metadata.lindworm]\n{ABOUT_VERSION}version = \"0.1.4\"\n")
        );
        assert_eq!(version(&marked).as_deref(), Some("0.1.4"));
        assert_eq!(with_version(&marked, "0.2.0"), marked.replace("0.1.4", "0.2.0"));
        assert_eq!(with_version(&marked, "0.1.4"), marked);
    }

    /// Otherwise the editor would ask whether to upgrade the arena of its release.
    #[test]
    fn the_arena_has_the_version_of_the_editor() {
        let arena = include_str!("../../../../games/arena/Cargo.toml");
        assert_eq!(version(arena).as_deref(), Some(env!("CARGO_PKG_VERSION")));
    }

    #[test]
    fn overflow_checks_are_added_to_a_profile_that_is_there() {
        let old = "[profile.release]\nlto = true\n";
        let new = with_overflow_checks(old).unwrap();
        assert!(new.starts_with("[profile.release]\n#"), "{new}");
        assert!(new.ends_with("overflow-checks = true\nlto = true\n"), "{new}");
        assert_eq!(with_overflow_checks("[profile.release]\noverflow-checks = false\n"), None);
    }

    /// Cargo refuses a second definition of the same table.
    #[test]
    fn a_table_that_is_made_in_another_way_stays_as_it_is() {
        for made in ["[profile]\nrelease.lto = true\n", "[profile]\nrelease = { lto = true }\n"] {
            assert_eq!(with_overflow_checks(made), None, "{made}");
        }
        assert_eq!(with_overflow_checks("profile.release.lto = true\n"), None);
        assert_eq!(with_export_feature("features = { own = [] }\n[package]\n"), None);
        for made in ["[package]\nmetadata = {}\n", "[package.metadata]\nlindworm.own = 1\n"] {
            assert_eq!(with_version(made, "0.1.4"), made);
        }
    }

    #[test]
    fn tables_that_only_look_similar_do_not_matter() {
        let others =
            "[profile.dev]\nlto = true\n\n[profile.release.package.\"*\"]\nopt-level = 2\n";
        assert!(with_overflow_checks(others).unwrap().contains("\n[profile.release]\n"));
        let beside = "[package]\nmetadata.own = 1\n";
        assert_eq!(version(&with_version(beside, "0.1.4")).as_deref(), Some("0.1.4"));
        let quoted = "[ profile . \"release\" ] # mine\nlto = true\n";
        let added = with_overflow_checks(quoted).unwrap();
        assert!(!added.contains("[profile.release]"), "{added}");
    }
}
