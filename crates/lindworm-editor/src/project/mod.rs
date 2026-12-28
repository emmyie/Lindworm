//! The project on disk, and the program that cargo makes of it.

pub(crate) mod builder;
mod export;
pub mod files;
mod folder;
mod listing;
pub mod manifest;

pub use builder::{Builder, Problem, build_now, read_output};
pub use export::{Exporter, Platform, first_error, licenses_of_editor, use_tested_versions};
pub use files::{FileChange, FileEntry};
pub use folder::{
    ACTIONS, ANIMATIONS, Folder, GAME_SETTINGS, LANGUAGES, MAIN_FILE, OnDisk, OwnCode, RUNS,
    SCENE_FILE, SCENES, Stamp, TABLES, engine_crate, manual, package_of, with_engine_crate,
    written,
};
pub use listing::Listing;
