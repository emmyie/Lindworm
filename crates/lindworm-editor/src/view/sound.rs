//! How a sound looks, with a button to play it.

use std::sync::Arc;
use std::sync::mpsc::{self, Receiver};
use std::thread;

use lindworm_app::sound::Sound;
use lindworm_ui::{Button, Icon, Id, Rect, Style, Ui};

use crate::sounds::Loudness;
use crate::stage::decimal;
use crate::workspace::Workspace;

const HEIGHT: f32 = 84.0;
/// How many lines the sound is drawn with.
const LINES: usize = 96;

#[derive(Default)]
pub struct SoundState {
    /// The sound whose loudness is known, or being found out.
    sound: Option<Sound>,
    /// Comes from a thread, because it takes a moment to go through long music.
    coming: Option<Receiver<Vec<f32>>>,
    peaks: Vec<f32>,
}

impl SoundState {
    /// How loud each part of a sound is. Nothing until that is known.
    fn peaks(&mut self, sound: &Sound) -> &[f32] {
        if !self.sound.as_ref().is_some_and(|known| Arc::ptr_eq(known, sound)) {
            let (sender, coming) = mpsc::channel();
            let of_it = sound.clone();
            thread::spawn(move || sender.send(of_it.peaks(LINES)));
            *self =
                SoundState { sound: Some(sound.clone()), coming: Some(coming), peaks: Vec::new() };
        }
        if let Some(peaks) = self.coming.as_ref().and_then(|coming| coming.try_recv().ok()) {
            (self.peaks, self.coming) = (peaks, None);
        }
        &self.peaks
    }
}

pub fn show(workspace: &mut Workspace, ui: &mut Ui, rest: &mut Rect, name: &str) {
    let Some(sound) = workspace.sounds.player.get(name).cloned() else { return };
    let channels = if sound.channels() == 1 { "one channel" } else { "two channels" };
    let text = format!("{}, {channels}, {} Hz", length(sound.seconds()), sound.rate());
    let row = rest.cut_top(18.0).inset(12.0, 0.0);
    ui.text(row, &text, Style::Small, ui.theme.muted);
    rest.cut_top(8.0);

    let back = rest.cut_top(HEIGHT).inset(12.0, 0.0);
    ui.round(back, ui.theme.field);
    let inside = back.inset(8.0, 6.0);
    let is_playing = workspace.sounds.player.is_trying_out(name);
    let color = if is_playing { ui.accent } else { ui.theme.muted };
    let peaks = workspace.view.shown_file.sound.peaks(&sound);
    let step = inside.width / LINES as f32;
    for (place, peak) in peaks.iter().enumerate() {
        let left = inside.left + place as f32 * step;
        let line = Rect { left, width: step, ..inside };
        ui.fill(line.middle((step - 1.0).max(1.0), (inside.height * peak).max(1.0)), color);
    }
    rest.cut_top(8.0);

    let (icon, text) = if is_playing { (Icon::Stop, "Stop") } else { (Icon::Play, "Play") };
    let mut row = rest.cut_top(28.0).inset(12.0, 0.0);
    let button = row.cut_left(ui.button_width(Some(icon), text));
    if ui.button(button, Button::Raised, Some(icon), text) {
        workspace.sounds.try_out(name);
    }
    row.cut_left(10.0);
    show_volume(workspace, ui, row.cut_left(row.width.min(110.0)));
}

/// How loud the editor is. A game never knows.
pub fn show_volume(workspace: &mut Workspace, ui: &mut Ui, rect: Rect) {
    // The page of a sound and the game can both show one.
    let id = Id::new(("volume", rect.left as i32));
    let loudness = &mut workspace.sounds.loudness;
    ui.tip(rect, &format!("Volume in the editor: {:.0} %", loudness.volume * 100.0));
    if let Some(volume) = ui.slider(id, rect, loudness.volume) {
        *loudness = Loudness { volume, is_muted: false };
    }
}

/// Such as `0.25 seconds` or `2:05 minutes`.
pub fn length(seconds: f32) -> String {
    if seconds < 60.0 {
        return format!("{} seconds", decimal(seconds, 2));
    }
    let seconds = seconds.round() as u32;
    format!("{}:{:02} minutes", seconds / 60, seconds % 60)
}
