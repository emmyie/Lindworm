use std::fs;
use std::io::BufWriter;

use arena::{Arena, bot_input};
use lindworm_app::{View, render_picture};
use lindworm_run::{Replay, play};
use lindworm_sim::Sim;

use crate::view::{ArenaView, VIEW_HALF};

const PICTURE_WIDTH: u32 = 1280;

/// Ends a run in which the bot neither wins nor loses.
const BOT_TICK_LIMIT: u32 = 60 * 60 * 5;
/// How long the bot keeps going after the game is decided.
const TICKS_AFTER_THE_END: u32 = 60;

/// Lets the bot play one game and returns the recording.
pub fn record_bot(seed: u64) -> Replay {
    let mut sim = Sim::<Arena>::new(seed);
    let mut replay = Replay::new::<Arena>(seed);
    let mut after_the_end = 0;
    while sim.tick() < BOT_TICK_LIMIT && after_the_end < TICKS_AFTER_THE_END {
        let input = bot_input(sim.game());
        sim.step(&[input]);
        replay.push(&[input]);
        after_the_end += u32::from(sim.game().outcome != arena::Outcome::Playing);
    }
    let game = sim.game();
    eprintln!(
        "seed {seed}: {:?} after {} ticks, wave {}, {} kills, {} health",
        game.outcome,
        sim.tick(),
        game.waves.number,
        game.kills,
        game.player.health
    );
    replay
}

/// The state hash before the first tick and after every tick, one per line.
pub fn hashes(path: &str) -> Result<String, String> {
    let hashes = play::<Arena>(&load(path)?).map_err(|error| error.to_string())?;
    Ok(hashes.iter().map(|hash| format!("{hash:016x}\n")).collect())
}

/// Saves what the player saw after `tick` ticks as a PNG image.
pub fn picture(path: &str, tick: u32, output: &str) -> Result<String, String> {
    let replay = load(path)?;
    let mut view = ArenaView::default();
    let mut after = Sim::<Arena>::new(replay.seed);
    let mut before = after.clone();
    for inputs in replay.ticks().take(tick as usize) {
        before.clone_from(&after);
        after.step(&inputs);
        view.after_tick(before.game(), after.game());
    }
    if after.tick() != tick {
        return Err(format!("{path} ends at tick {}, before tick {tick}", after.tick()));
    }
    let picture = render_picture(VIEW_HALF, PICTURE_WIDTH, |canvas| {
        view.draw(before.game(), after.game(), 1.0, canvas);
    })?;

    let failed = |error: &dyn std::fmt::Display| format!("cannot write {output}: {error}");
    let file = fs::File::create(output).map_err(|error| failed(&error))?;
    let mut encoder = png::Encoder::new(BufWriter::new(file), picture.width, picture.height);
    encoder.set_color(png::ColorType::Rgba);
    let mut writer = encoder.write_header().map_err(|error| failed(&error))?;
    writer.write_image_data(&picture.rgba).map_err(|error| failed(&error))?;
    writer.finish().map_err(|error| failed(&error))?;
    Ok(format!("saved {output}\n"))
}

fn load(path: &str) -> Result<Replay, String> {
    let text = fs::read_to_string(path).map_err(|error| format!("cannot read {path}: {error}"))?;
    Replay::parse(&text).map_err(|error| error.to_string())
}
