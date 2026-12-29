//! Connects sliders and pickers with what the player can choose.

use alloc::borrow::ToOwned;
use alloc::vec::Vec;

use lindworm_sim::{Fx, fx};

use super::{Interface, Picker, Sets};
use crate::{Language, Scene, Settings, Sounds};

fn read(settings: &Settings, sounds: &Sounds, sets: Sets, name: &str) -> Option<Fx> {
    let switch = |is_on: bool| Some(Fx::int(is_on.into()));
    match sets {
        // A picker shows its name.
        Sets::Nothing | Sets::Language => None,
        Sets::Volume => Some(sounds.volume(if name.is_empty() { "all" } else { name })),
        Sets::FullScreen => switch(settings.full_screen),
        Sets::Resolution => Some(Fx::int(settings.resolution.clamp(0, i16::MAX.into()))),
        Sets::Vsync => switch(settings.vsync),
        Sets::FpsCap => Some(Fx::int(settings.fps_cap.clamp(0, Settings::MOST_FPS))),
        Sets::SmoothEdges => switch(settings.smooth_edges),
        Sets::MouseSpeed => Some(settings.mouse_speed),
        Sets::InterfaceSize => Some(settings.interface_size),
        Sets::Rumble => Some(settings.rumble),
        Sets::Brightness => Some(settings.brightness),
        Sets::Bloom => Some(settings.bloom),
        Sets::Shake => Some(settings.shake),
        Sets::Particles => Some(settings.particles),
        Sets::WholePixels => switch(settings.whole_pixels),
        Sets::LowLatency => switch(settings.low_latency),
        Sets::BackgroundFpsCap => {
            Some(Fx::int(settings.background_fps_cap.clamp(0, Settings::MOST_FPS)))
        }
        Sets::Own => settings.get(name),
    }
}

fn write(settings: &mut Settings, sounds: &mut Sounds, (sets, name): (Sets, &str), value: Fx) {
    let is_on = value > fx!(0.5);
    match sets {
        Sets::Nothing | Sets::Language => {}
        Sets::Volume => sounds.set_volume(if name.is_empty() { "all" } else { name }, value),
        Sets::FullScreen => settings.full_screen = is_on,
        Sets::Resolution => settings.resolution = value.floor().clamp(0, i16::MAX.into()),
        Sets::Vsync => settings.vsync = is_on,
        Sets::FpsCap => settings.fps_cap = value.floor().clamp(0, Settings::MOST_FPS),
        Sets::SmoothEdges => settings.smooth_edges = is_on,
        Sets::MouseSpeed => settings.mouse_speed = value,
        Sets::InterfaceSize => settings.interface_size = value,
        Sets::Rumble => settings.rumble = value,
        Sets::Brightness => settings.brightness = value,
        Sets::Bloom => settings.bloom = value,
        Sets::Shake => settings.shake = value,
        Sets::Particles => settings.particles = value,
        Sets::WholePixels => settings.whole_pixels = is_on,
        Sets::LowLatency => settings.low_latency = is_on,
        Sets::BackgroundFpsCap => {
            settings.background_fps_cap = value.floor().clamp(0, Settings::MOST_FPS);
        }
        Sets::Own => settings.set(name, value),
    }
}

/// Everything shows what is set, also if something else changed it.
pub fn read_all(interface: &mut Interface) {
    let Interface { slider, picker, settings, sounds, beginning, .. } = interface;
    for (_, slider) in slider.iter_mut() {
        if let Some(value) = read(settings, sounds, slider.sets, &slider.name) {
            slider.value = value;
        }
    }
    for (_, picker) in picker.iter_mut() {
        if picker.sets == Sets::Language {
            offer_languages(picker, settings, beginning.all());
            continue;
        }
        if let Some(number) = read(settings, sounds, picker.sets, &picker.name) {
            picker.pick(number);
        }
    }
}

fn offer_languages(picker: &mut Picker, settings: &Settings, scenes: &Scene) {
    let names: Vec<&str> = scenes.languages().map(Language::name).collect();
    let choices = names.join(", ");
    if picker.choices != choices {
        picker.choices = choices;
    }
    let found = (0..).zip(scenes.languages()).find(|(_, code)| *code == settings.language);
    picker.picked = found.map_or(0, |(place, _)| place);
}

pub fn write_changed(interface: &mut Interface) {
    let Interface { slider, picker, settings, sounds, beginning, .. } = interface;
    for (_, slider) in slider.iter().filter(|(_, slider)| slider.is_changed) {
        write(settings, sounds, (slider.sets, &slider.name), slider.value);
    }
    for (_, picker) in picker.iter().filter(|(_, picker)| picker.is_changed) {
        if picker.sets == Sets::Language {
            let code = beginning.all().languages().nth(picker.picked.max(0) as _);
            settings.language = code.unwrap_or_default().to_owned();
            continue;
        }
        write(settings, sounds, (picker.sets, &picker.name), picker.number());
    }
}
