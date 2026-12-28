use lindworm_world::{MAIN, Scene};

/// What has a file of its own: a scene, the sheet of a picture, a table of data, a language,
/// the actions, or the settings of the game.
/// Each one is compared and taken over by itself.
#[derive(Clone, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub(crate) enum Piece {
    Scene(String),
    Sheet(String),
    Table(String),
    Language(String),
    Actions,
    Game,
}

impl Piece {
    /// Whether this piece is the same in both.
    pub(crate) fn is_same(&self, one: &Scene, other: &Scene) -> bool {
        match self {
            // The main scene also holds all other pieces.
            Piece::Scene(name) if name == MAIN => one.objects == other.objects,
            Piece::Scene(name) => one.other(name) == other.other(name),
            Piece::Sheet(picture) => one.sheet(picture) == other.sheet(picture),
            Piece::Table(name) => one.table(name) == other.table(name),
            Piece::Language(code) => one.language(code) == other.language(code),
            Piece::Actions => one.actions == other.actions,
            Piece::Game => one.game == other.game,
        }
    }

    /// Makes this piece of `into` the same as in `from`, also if it is not there.
    pub(crate) fn copy(&self, from: &Scene, into: &mut Scene) {
        match self {
            Piece::Scene(name) if name == MAIN => into.objects.clone_from(&from.objects),
            Piece::Scene(name) => {
                into.others.retain(|(other, _)| other != name);
                if let Some(scene) = from.other(name) {
                    into.others.push((name.clone(), scene.clone()));
                    into.others.sort_by(|(one, _), (other, _)| one.cmp(other));
                }
            }
            Piece::Sheet(picture) => {
                into.sheets.retain(|sheet| sheet.picture != *picture);
                into.sheets.extend(from.sheet(picture).cloned());
                into.sheets.sort_by(|one, other| one.picture.cmp(&other.picture));
            }
            Piece::Table(name) => {
                into.tables.retain(|table| table.name != *name);
                into.tables.extend(from.table(name).cloned());
                into.tables.sort_by(|one, other| one.name.cmp(&other.name));
            }
            Piece::Language(code) => {
                into.languages.retain(|language| language.code != *code);
                into.languages.extend(from.language(code).cloned());
                into.languages.sort_by(|one, other| one.code.cmp(&other.code));
            }
            Piece::Actions => into.actions.clone_from(&from.actions),
            Piece::Game => into.set_game(from.game.clone()),
        }
    }
}
