//! What every row of the settings shows and changes. The volumes, the window and the
//! speed of the mouse belong to the engine. `shake` and `stick_speed` are our own.

use lindworm::prelude::*;

use crate::World;
use crate::menu::Does;

/// Rows of pixels. With 0, the picture is as sharp as the window.
const RESOLUTIONS: [i32; 5] = [0, 720, 900, 1080, 1440];

/// Pictures in a second. With 0, there is no cap.
const FPS_CAPS: [i32; 8] = [0, 30, 60, 120, 144, 240, 500, 1000];

/// How much the camera shakes, from 0 to 1.
pub fn shake(world: &World) -> Fx {
    world.settings.get("shake").unwrap_or(Fx::ONE)
}

/// How quickly the player turns to where the stick points. With 1, at once.
pub fn stick_speed(world: &World) -> Fx {
    world.settings.get("stick_speed").unwrap_or(Fx::ONE)
}

/// The least and the most of a setting that is a number, in tenths.
pub fn range(does: Does) -> Option<(i32, i32)> {
    match does {
        Does::Volume | Does::Music | Does::Effects | Does::Shake => Some((0, 10)),
        Does::MouseSpeed => Some((2, 30)),
        Does::StickSpeed => Some((1, 10)),
        _ => None,
    }
}

/// A setting that is a number, in tenths.
pub fn tenths(world: &World, does: Does) -> i32 {
    let number = match does {
        Does::Volume => world.sounds.volume("all"),
        Does::Music => world.sounds.volume("music"),
        Does::Effects => world.sounds.volume("effects"),
        Does::Shake => shake(world),
        Does::MouseSpeed => world.settings.mouse_speed,
        Does::StickSpeed => stick_speed(world),
        _ => Fx::ZERO,
    };
    (number * fx!(10) + fx!(0.5)).floor()
}

pub fn set_tenths(world: &mut World, does: Does, wanted: i32) {
    let Some((least, most)) = range(does) else { return };
    let wanted = wanted.clamp(least, most);
    if wanted == tenths(world, does) {
        return;
    }
    let number = Fx::ratio(wanted, 10);
    match does {
        Does::Volume => world.sounds.set_volume("all", number),
        Does::Music => world.sounds.set_volume("music", number),
        Does::Effects => world.sounds.set_volume("effects", number),
        Does::Shake => world.settings.set("shake", number),
        Does::MouseSpeed => world.settings.mouse_speed = number,
        Does::StickSpeed => world.settings.set("stick_speed", number),
        _ => {}
    }
    if matches!(does, Does::Volume | Does::Effects) {
        // The player hears how loud it is now.
        world.sounds.play("hit.wav");
    }
}

/// Goes to the next choice or back to the last one, or one step up or down.
pub fn change(world: &mut World, does: Does, step: i32) {
    match does {
        Does::FullScreen => world.settings.full_screen = !world.settings.full_screen,
        Does::Vsync => world.settings.vsync = !world.settings.vsync,
        Does::SmoothEdges => world.settings.smooth_edges = !world.settings.smooth_edges,
        Does::Resolution => {
            world.settings.resolution = next(&RESOLUTIONS, world.settings.resolution, step);
        }
        Does::FpsCap => world.settings.fps_cap = next(&FPS_CAPS, world.settings.fps_cap, step),
        _ => {
            let now = tenths(world, does);
            set_tenths(world, does, now + step);
        }
    }
}

/// The choice that is so many steps after this one. The first one comes after the last.
fn next(choices: &[i32], now: i32, step: i32) -> i32 {
    let place = choices.iter().position(|choice| *choice == now).unwrap_or(0) as i32;
    choices[(place + step).rem_euclid(choices.len() as i32) as usize]
}

/// What a row shows at its end. The game puts the keys into the braces.
pub fn words(world: &World, does: Does) -> String {
    let settings = &world.settings;
    match does {
        Does::FullScreen if settings.full_screen => "< Full screen >".to_owned(),
        Does::FullScreen => "< Window >".to_owned(),
        Does::Resolution if settings.resolution == 0 => "< Automatic >".to_owned(),
        Does::Resolution => {
            let rows = settings.resolution;
            format!("< {} x {rows} >", rows * 16 / 9)
        }
        Does::Vsync if settings.vsync => "< On >".to_owned(),
        Does::Vsync => "< Off >".to_owned(),
        Does::FpsCap if settings.fps_cap == 0 => "< None >".to_owned(),
        Does::FpsCap => format!("< {} >", settings.fps_cap),
        Does::SmoothEdges if settings.smooth_edges => "< On >".to_owned(),
        Does::SmoothEdges => "< Off >".to_owned(),
        Does::KeysToWalk => "{move}".to_owned(),
        Does::KeyToShoot => "{shoot}".to_owned(),
        Does::KeyToPause => "{pause}".to_owned(),
        _ if range(does).is_some() => tenths(world, does).to_string(),
        _ => String::new(),
    }
}
