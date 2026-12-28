//! Makes a copy of a world with the same state, in which everything that is only kept to
//! save time is worked out from nothing. `check_rebuild` goes on with such a copy. A
//! snapshot, which `check_rollback` uses, copies a shortcut as it is, right or wrong.
//!
//! What is worked out from something else and kept:
//!
//! | What | Kept in | In the copy |
//! |---|---|---|
//! | The index of `near`, and who asks it | the world | empty |
//! | How many letters each text has | the world | read again from the texts |
//! | What changed since somebody asked | tables and the list of objects | nobody watches |
//! | Corners, parts and reach of a free form | `Points` | read again from the points |
//! | Chunks of a map, which copies share | `Cells` | read again into new chunks |
//! | A copy of the actions of the game | `Keys` | taken from the scenes |
//! | IDs while a scene is added | `Objects` | empty, as between two ticks |
//! | What was added during a tick | `Objects` | empty, as between two ticks |
//!
//! The scenes and their sheets are read once, and nothing in them is worked out from the
//! rest. The blocks of tiles and everything that the physics solves are made anew in each
//! tick. All other values are state: they are in the hash, such as `Touches`, what a
//! camera follows, the age of a sound, or how much of a text is shown.
//!
//! Whoever adds a shortcut:
//!
//! - In a type that is a part of the world, its `Rebuild` does not compile until the new
//!   field is named. Work it out there, or leave it empty.
//! - A new field of the world needs a type with [`Rebuild`].
//! - In a value of a component, its [`Kind`] decides. A new one does not compile until
//!   [`is_read_again`] says what to do with it.
//!
//! What a game keeps in its own components is in the hash, and so counts as state.

use lindworm_sim::Table;

use crate::{Component, Kind, Objects};

/// A part of the world that can be copied without its shortcuts. There is no usual way to
/// do it, so that each type has to say how.
pub trait Rebuild {
    fn rebuilt(&self) -> Self;
}

/// Whether a value of this kind keeps something worked out from the rest of it. Writing
/// it as text and reading that works all of it out from nothing.
fn is_read_again(kind: Kind) -> bool {
    match kind {
        Kind::Points | Kind::Tiles => true,
        Kind::List(inner) => is_read_again(*inner),
        Kind::Number
        | Kind::Whole
        | Kind::Switch
        | Kind::Vector
        | Kind::Angle
        | Kind::Color
        | Kind::Text
        | Kind::Name
        | Kind::Picture
        | Kind::Sound
        | Kind::Font
        | Kind::Frames
        | Kind::Scene
        | Kind::Path
        | Kind::Layers
        | Kind::Object
        | Kind::Choice(_)
        | Kind::Row(_)
        | Kind::Hidden => false,
    }
}

impl<T: Component> Rebuild for Table<T> {
    fn rebuilt(&self) -> Table<T> {
        let mut table = self.without_shortcuts();
        let fields = T::FIELDS.iter().filter(|field| is_read_again(field.kind));
        // Points and tiles do not refer to objects.
        let objects = Objects::new();
        for field in fields {
            for (_, value) in table.iter_mut() {
                let text = value.read(field.name, &objects).expect("the component has the field");
                let written = value.write(field.name, &text, &objects);
                assert_eq!(written, Ok(()), "the text of `{}` cannot be read again", field.name);
            }
        }
        table
    }
}
