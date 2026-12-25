use std::process::ExitCode;

use theme_editor::ThemeEditor;

fn main() -> ExitCode {
    lindworm_editor::run(vec![Box::new(ThemeEditor::default())])
}
