use std::f32::consts::TAU;

use arena::{
    ARENA_HALF, Arena, ArenaInput, BULLET_RADIUS, ENEMY_RADIUS, Outcome, PLAYER_HEALTH,
    PLAYER_RADIUS, TICKS_PER_SECOND, WALLS, WAVE_COUNT,
};
use lindworm_app::{Canvas, Color, Controls, KeyCode, MouseButton, View, mix, to_f32, to_point};
use lindworm_sim::Angle;

/// The arena plus a margin for the walls and the health display.
pub const VIEW_HALF: [f32; 2] = [17.8, 10.0];

const FLOOR: u32 = 0x1b2030;
const FLOOR_LINE: u32 = 0x232a3d;
const WALL: u32 = 0x55617f;
const WALL_TOP: u32 = 0x6f7da0;
const PLAYER: u32 = 0x5ad1ff;
const ENEMY: u32 = 0xff5d5d;
const BULLET: u32 = 0xffe08a;
const TEXT: u32 = 0xe8ecf5;

/// Turning by this angle again and again spreads directions evenly.
const GOLDEN_ANGLE: f32 = 2.399_963;

/// Draws the arena, plus effects that are not part of the rules.
#[derive(Default)]
pub struct ArenaView {
    sparks: Vec<Spark>,
    /// Counts sparks, to spread them out without random numbers.
    spark_count: u32,
    /// Strength of the screen shake, from 1 down to 0.
    shake: f32,
}

struct Spark {
    position: [f32; 2],
    velocity: [f32; 2],
    color: u32,
    /// Goes from 1 down to 0.
    life: f32,
}

impl ArenaView {
    fn burst(&mut self, position: [f32; 2], count: u32, speed: f32, color: u32) {
        for _ in 0..count {
            self.spark_count += 1;
            let angle = self.spark_count as f32 * GOLDEN_ANGLE % TAU;
            let speed = speed * (0.4 + 0.6 * (self.spark_count as f32 * 0.618_034).fract());
            let velocity = [angle.cos() * speed, angle.sin() * speed];
            self.sparks.push(Spark { position, velocity, color, life: 1.0 });
        }
    }
}

impl View for ArenaView {
    type Game = Arena;

    const TITLE: &'static str = "Lindworm arena";
    const TICKS_PER_SECOND: u32 = TICKS_PER_SECOND as u32;
    const VIEW_HALF: [f32; 2] = VIEW_HALF;

    fn inputs(&mut self, game: &Arena, controls: &Controls) -> Vec<ArenaInput> {
        let player = to_point(game.player.position);
        let turns = (controls.mouse[1] - player[1]).atan2(controls.mouse[0] - player[0]) / TAU;
        vec![ArenaInput {
            move_x: 127
                * controls.axis(
                    &[KeyCode::KeyA, KeyCode::ArrowLeft],
                    &[KeyCode::KeyD, KeyCode::ArrowRight],
                ),
            move_y: 127
                * controls
                    .axis(&[KeyCode::KeyS, KeyCode::ArrowDown], &[KeyCode::KeyW, KeyCode::ArrowUp]),
            // Going through i32 wraps negative angles around.
            aim: Angle::from_raw((turns * 65_536.0) as i32 as u16),
            shoot: controls.button(MouseButton::Left) || controls.key(KeyCode::Space),
        }]
    }

    fn wants_restart(&self, game: &Arena, controls: &Controls) -> bool {
        game.outcome != Outcome::Playing
            && (controls.key(KeyCode::KeyR) || controls.key(KeyCode::Enter))
    }

    fn after_tick(&mut self, before: &Arena, after: &Arena) {
        for spark in &mut self.sparks {
            spark.position[0] += spark.velocity[0];
            spark.position[1] += spark.velocity[1];
            spark.velocity = spark.velocity.map(|speed| speed * 0.92);
            spark.life -= 0.04;
        }
        self.sparks.retain(|spark| spark.life > 0.0);
        self.shake = (self.shake - 0.05).max(0.0);

        for (id, enemy) in before.enemies.iter() {
            if after.enemies.get(id).is_none() {
                self.burst(to_point(enemy.position), 14, 0.22, ENEMY);
            }
        }
        for (id, bullet) in before.bullets.iter() {
            if after.bullets.get(id).is_none() {
                self.burst(to_point(bullet.position), 3, 0.1, BULLET);
            }
        }
        if after.player.health < before.player.health {
            self.burst(to_point(after.player.position), 24, 0.3, PLAYER);
            self.shake = 1.0;
        }
    }

    fn draw(&self, before: &Arena, after: &Arena, blend: f32, canvas: &mut Canvas) {
        canvas.background = Color::hex(0x10131d);
        let strength = 0.35 * self.shake * self.shake;
        canvas.camera =
            [(self.shake * 90.0).sin() * strength, (self.shake * 70.0).cos() * strength];

        draw_arena(canvas);
        for spark in &self.sparks {
            canvas.circle(
                spark.position,
                0.12 * spark.life,
                Color::hex(spark.color).opacity(spark.life),
            );
        }
        for (id, bullet) in after.bullets.iter() {
            let position = to_point(bullet.position);
            let earlier =
                before.bullets.get(id).map_or(position, |bullet| to_point(bullet.position));
            canvas.circle(mix(earlier, position, blend), to_f32(BULLET_RADIUS), Color::hex(BULLET));
        }
        for (id, enemy) in after.enemies.iter() {
            let position = to_point(enemy.position);
            let earlier = before.enemies.get(id).map_or(position, |enemy| to_point(enemy.position));
            let position = mix(earlier, position, blend);
            let color = Color::hex(if enemy.stunned_for > 0 { 0xffffff } else { ENEMY });
            canvas.circle(position, to_f32(ENEMY_RADIUS), color);
            canvas.circle(position, to_f32(ENEMY_RADIUS) * 0.45, Color::hex(FLOOR));
        }
        draw_player(before, after, blend, canvas);
        draw_status(after, canvas);
    }

    #[cfg(not(target_family = "wasm"))]
    fn ended(&mut self, replay: &lindworm_run::Replay, crash: Option<&lindworm_run::Crash>) {
        let name = if crash.is_some() { "crash" } else { "last" };
        let path = format!("runs/arena-{name}.replay");
        let saved =
            std::fs::create_dir_all("runs").and_then(|()| std::fs::write(&path, replay.to_text()));
        match saved {
            Ok(()) => println!("recording saved to {path}"),
            Err(error) => eprintln!("cannot save the recording to {path}: {error}"),
        }
    }
}

fn draw_arena(canvas: &mut Canvas) {
    let [half_x, half_y] = to_point(ARENA_HALF);
    canvas.rect([0.0; 2], [half_x + 0.25, half_y + 0.25], Color::hex(WALL));
    canvas.rect([0.0; 2], [half_x, half_y], Color::hex(FLOOR));
    for x in -7..=7 {
        canvas.rect([x as f32 * 2.0, 0.0], [0.03, half_y], Color::hex(FLOOR_LINE));
    }
    for y in -4..=4 {
        canvas.rect([0.0, y as f32 * 2.0], [half_x, 0.03], Color::hex(FLOOR_LINE));
    }
    for wall in WALLS {
        let (center, half) = (to_point(wall.center), to_point(wall.half));
        canvas.rect(center, half, Color::hex(WALL));
        canvas.rect(center, [half[0] - 0.12, half[1] - 0.12], Color::hex(WALL_TOP));
    }
}

fn draw_player(before: &Arena, after: &Arena, blend: f32, canvas: &mut Canvas) {
    let player = &after.player;
    if player.health == 0 {
        return;
    }
    // Flicker while nothing can hurt the player.
    let opacity = if player.safe_for / 5 % 2 == 1 { 0.35 } else { 1.0 };
    let color = |rgb: u32| Color::hex(rgb).opacity(opacity);
    let position = mix(to_point(before.player.position), to_point(player.position), blend);
    let radius = to_f32(PLAYER_RADIUS);
    let [aim_x, aim_y] = to_point(player.aim.direction());
    for step in 1..=4 {
        let reach = radius * (0.8 + 0.15 * step as f32);
        let barrel = [position[0] + aim_x * reach, position[1] + aim_y * reach];
        canvas.circle(barrel, 0.15, color(TEXT));
    }
    canvas.circle(position, radius, color(PLAYER));
    canvas.circle(position, radius * 0.55, color(0x2b86b8));
}

fn draw_status(game: &Arena, canvas: &mut Canvas) {
    let text = Color::hex(TEXT);
    for pip in 0..PLAYER_HEALTH {
        let color = if pip < game.player.health { Color::hex(PLAYER) } else { text.opacity(0.15) };
        canvas.rect([-15.7 + f32::from(pip) * 0.7, 9.62], [0.25, 0.2], color);
    }
    canvas.text([0.0, 9.62], 0.5, text, &format!("WAVE {}/{WAVE_COUNT}", game.waves.number));
    canvas.text([14.4, 9.62], 0.5, text, &format!("KILLS {}", game.kills));

    let (title, color) = match game.outcome {
        Outcome::Playing => return,
        Outcome::Won => ("YOU WIN", 0x9be88f),
        Outcome::Lost => ("YOU DIED", ENEMY),
    };
    canvas.rect([0.0, 0.0], [17.8, 2.6], Color::hex(0x10131d).opacity(0.8));
    canvas.text([0.0, 0.6], 2.0, Color::hex(color), title);
    canvas.text([0.0, -1.4], 0.6, text, "PRESS R TO PLAY AGAIN");
}
