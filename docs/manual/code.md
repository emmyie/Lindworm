# Writing code

The rules of a game are Rust. You write them in the editor, or in any other program: the editor notices when a file changes, and builds it.

A component has two parts, usually in one file: a **struct** with its data, and a **system** with its rule. [Your first game](first-game.md) shows how to make one. The examples on this page use the components of that game.

## Components

```rust
/// Shown in the editor when you add the component.
#[derive(Component)]
pub struct Ghost {
    /// Shown when the mouse is over the field.
    #[default(4)]
    #[range(0..=10)]
    pub speed: Fx,
    pub mood: Mood,
    /// Any object in the scene.
    pub target: Option<EntityId>,
    /// Only for the rules. The editor does not show it.
    #[hidden]
    pub until_it_wakes: Timer,
}

#[derive(Choice, Default)]
pub enum Mood {
    #[default]
    Calm,
    Angry,
}
```

These types can be fields:

| Type | In the editor |
|---|---|
| `Fx` | A number with a fraction. A slider if it has a `#[range(…)]`. |
| `i32`, `u8` and other whole numbers up to 64 bits | A whole number |
| `bool` | A switch |
| `Vec2` | `x` and `y` |
| `Angle` | Degrees |
| `Color` | A color |
| `String` | Text that a player can read, and that can be [translated](translations.md). With `#[name]` before the field, only for your rules, such as the name of a door. |
| `Option<EntityId>` | Another object, picked from a list |
| `Timer` | A number of seconds, for something that [takes a while](#wait-for-a-while) |
| `SceneFile` | A [scene](objects.md#scenes), picked from a list |
| An enum with `#[derive(Choice, Default)]` | A list to choose from |
| `RowOf<Weapon>` | A row of a [table of data](tables.md), picked from a list |
| `Vec<…>` of numbers, texts, enums or rows | [Several of them](tables.md#what-a-column-can-be), with commas between them |

A `#[hidden]` field can also be a list of anything else here, such as `Vec<EntityId>`. Without `#[default(…)]`, numbers start at 0 and switches are off.

If you rename a field, the scenes still have their values under the old name. **Problems** lists it once for all of them. Click **Move the values** and choose the new field, and every object in every scene keeps its value. Fields where none of the values fit are not offered.

## Systems

A system is a function that gets the world. `main.rs` lists all of them, and they run one after the other, 60 times per second:

```
systems {
    basket::update,
    rain::update,
    score::update,
    star::update,
    lindworm::physics,
}
```

Before `systems`, there can be a list `always { … }` of systems that also run [while the game is paused](#pause).

The order matters. Rules that push bodies belong before `lindworm::physics`. Rules that react to touches can go after it, so that they see the touches of the same tick.

The editor adds the `update` function of a new component by itself. A component without a rule does not need one, and one file can have several systems. Add them to the list by hand.

## The world

| In the world | What it is |
|---|---|
| `world.place`, `world.shape`, `world.rain`, … | A table for each component, built-in ones and yours |
| `world.weapons["bow"]` | A row of a [table of data](tables.md#read-a-table-in-a-rule) of yours. It never changes while the game runs. |
| `world.objects` | All objects, with their names |
| `world.keys` | What the [player does](input.md) |
| `world.pressed_button()` | The name of the [button](interface.md#react-to-a-button) that is pressed in this tick, or `None` |
| `world.click("Play")` | What a player does to [click on a button](interface.md#let-a-bot-press-buttons), for bots and tests |
| `world.mouse()` | Where the mouse points in the world |
| `world.keys.of(2)` | What only [player 2](players.md) does |
| `world.touches` | What [touched what](physics.md#touches) in the last physics |
| `world.near(position, fx!(3))` | The objects [around a place](physics.md#what-is-near), the closest first |
| `world.is_resting(id)` | Whether an object [rests, far from the players](objects.md#far-from-the-players) |
| `world.passed(id)` | How many ticks went by since rules last saw it: 1, or more after a rest |
| `world.think_together(ids, …)` | Lets many objects [decide at once](#think-about-many-things-at-once), on all cores |
| `world.sounds` | Plays [sounds and music](sound.md#from-a-rule), and says [how they are heard](sound.md#muffled-hall-and-echo) |
| `world.settings` | What the [player chose](#let-the-player-choose-settings), such as a full screen |
| `world.game_settings()` | The [settings of the game](files.md#gamesettings), such as its title and version. They never change while it runs. |
| `world.saved` | [Progress](#save-progress) that stays when the game is closed |
| `world.random` | [Random numbers](#do-something-at-random) |
| `world.log` | Notes for the timeline |
| `world.debug` | [Lines, circles and values](#see-what-a-rule-is-doing) that only the editor shows |
| `world.tick` | The number of this tick, starting at 1 |
| `world.tile_kind(map, cell)` | What is in a cell of a [map](#maps) |
| `world.add_scene("bullet", position)` | Adds a copy of a [scene](objects.md#scenes), and returns its outermost object |
| `world.open_level("cave")` | Changes the level after this tick |
| `world.open_level_with("cave", "parts/fade")` | The same, while a [transition](effects.md#5-fade-to-the-next-level) covers the screen |
| `world.level()` | The name of the level that is open, or `None` |
| `world.restart()` | Starts from the main scene again after this tick |
| `world.pause()`, `world.resume()` | [Stops the game](#pause) after this tick, and goes on |
| `world.is_paused()` | Whether it is stopped |
| `world.quit()` | Closes the game after this tick. In the editor it stops the run, and in a browser it does nothing. |
| `world.shake_camera(fx!(0.3))` | [Shakes the picture](#let-the-camera-follow) for a moment |

A table works like a map from objects to values:

| Code | What it does |
|---|---|
| `world.rain[id]` | The value. It stops the game if the object has none. |
| `world.rain.get(id)` | The value, or `None` |
| `world.rain.has(id)` | Whether the object has the component |
| `world.rain.set(id, …)` | Adds the component, or replaces it |
| `world.rain.remove(id)` | Takes it away |
| `world.rain.iter()`, `iter_mut()` | All objects with the component, and their values |
| `world.rain.ids()` | A list of those objects |
| `world.rain.iter_all()`, `iter_all_mut()`, `ids_all()` | The same, with those that [rest](objects.md#far-from-the-players) |

**Rust complains that `world` is borrowed?** Loop over `ids()`. That list is a copy, so you can change everything inside of the loop.

## Numbers

Rules use `Fx` and not `f32`, because a run has to give the same result on every computer.

- `fx!(0.5)` writes a number down, and `vec2!(1, 0.5)` a vector. `vec2!` takes only numbers that are written out. For everything else, such as a variable, use `Vec2::new(x, y)`.
- `Fx::int(points)` turns a whole number into one, and `Fx::ratio(1, 3)` makes a fraction.
- `value.floor()` goes back to a whole number by rounding down, and `value.round()` to the nearest one.
- `STEP` is the length of a tick in seconds. Multiply everything that is "per second" by it.

`HashMap`, clocks and files can also make a run come out differently. So can `usize`, if you calculate with it: it is smaller in a browser. Count with `i32` or `u32`, and use `usize` only as the place in a list. In a new project, `cargo clippy` reports all of these, except for files and `usize`. An older one gets that with the `[lints.clippy]` part of `Cargo.toml` and the file `clippy.toml` of [the arena](../../games/arena). [Determinism rules](../DETERMINISM.md) has the full list.

## Keep every value in the world

Whatever a rule remembers belongs in a component, also if it is only there to save work. The editor goes back in a run by restoring the world and playing the ticks again. A value in a `static`, a `thread_local!` or a `OnceLock` stays as it was, so the past looks different from what happened, and the next game starts with what the last one left.

- For something about one object, use a `#[hidden]` field of its component.
- For something about the whole game, make a component and give it to an object of the main scene.
- A `const` is fine, because it never changes.

A [test](#tests) with `check_rollback` and `check_independent` finds most of these mistakes. It does not find a value that is worked out once and then stays, such as one in a `OnceLock`.

## Recipes

### React to a key

Make an action on the page **Input**, give it some keys, and ask for it by its name. `held` is true as long as one of its keys is down, `pressed` only in the tick it goes down, and `released` only when it is let go.

```rust
pub fn hurry(world: &mut World) {
    let is_fast = world.keys.held("run");
    for (_, basket) in world.basket.iter_mut() {
        basket.speed = if is_fast { fx!(20) } else { fx!(12) };
    }
    if world.keys.pressed("again") {
        world.restart();
    }
}
```

[Keys and controllers](input.md) has the rest, such as directions, and how players choose their own keys.

To try something out, a rule can also ask for a key itself, as in `world.keys.held(Button::Shift)`. There are the letters `W A S D Q E R F G T Z X C V`, the digits `Digit1` to `Digit5`, the arrows `Left Right Up Down`, `Space`, `Enter`, `Shift`, `Control`, `Tab`, `Escape`, and `MouseLeft`, `MouseRight`, `MouseMiddle`.

### Jump

Nobody jumps out of thin air, so the rule asks whether there is ground under the object.

```rust
pub fn jump(world: &mut World) {
    for id in world.basket.ids() {
        if world.keys.pressed("jump") && world.ground_under(id).is_some() {
            world.body[id].velocity.y = fx!(10);
        }
    }
}
```

### Look at the mouse, and shoot

```rust
pub fn shoot(world: &mut World) {
    for id in world.basket.ids() {
        let position = world.place[id].position;
        let direction = (world.mouse() - position).normalized_or(vec2!(1, 0));
        world.place[id].angle = direction.angle();
        if world.keys.pressed("shoot") {
            let shot = world.add_scene("shot", position + direction);
            world.body[shot].velocity = direction * fx!(15);
        }
    }
}
```

This needs a scene `shot`: one object with a small round **Shape**, and a **Body** without gravity. How a shot looks is then up to the scene, and the rule only sends it on its way. The copy is there at once, so you can change its values right after adding it.

If there is no such scene, the game stops at this line and says so. The editor also lists the wrong name under **Problems**.

### Change the level

A portal knows where it leads, and each copy of it can lead somewhere else:

```rust
#[derive(Component)]
pub struct Portal {
    pub leads_to: SceneFile,
}

pub fn travel(world: &mut World) {
    for id in world.portal.ids() {
        let is_entered = world.touches.of(id).any(|touch| world.basket.has(touch.other));
        if is_entered {
            world.open_level(world.portal[id].leads_to.clone());
        }
    }
}
```

`open_level` waits until all systems of the tick are done, and until then `world.level()` is still the old one. Then everything goes that is not a part of the main scene, and the new level comes. So the points of the player belong to an object of the main scene if they should last for more than one level.

`world.open_level_with("cave", "parts/fade")` covers the screen before the level changes. [Effects](effects.md#5-fade-to-the-next-level) shows where that scene comes from.

To open the first level, let a rule of the main scene do it: `if world.level().is_none() { world.open_level("title"); }`.

### Change the animation

`play` starts an animation of the picture by [its name](editor.md#pictures). If it is playing already, it just goes on, so you can call this in every tick.

```rust
pub fn animate(world: &mut World) {
    let direction = world.keys.direction();
    for id in world.basket.ids() {
        if let Some(animation) = world.animation.get_mut(id) {
            animation.play(if direction == Vec2::ZERO { "stand" } else { "walk" });
        }
        if let Some(sprite) = world.sprite.get_mut(id).filter(|_| direction.x != Fx::ZERO) {
            sprite.flip = direction.x < Fx::ZERO;
        }
    }
}
```

The editor lists a name that no picture has under **Problems**.

An animation that does not repeat stays at its last frame. `is_over()` tells when that was shown, and `start_over()` shows it again. Without a name, `play(0..=3)` shows these frames again and again.

`reaches` tells when a frame appears. It is true for one tick, so this plays a sound each time a foot touches the ground:

```rust
pub fn steps(world: &mut World) {
    for id in world.basket.ids() {
        // The third frame of the animation, counted from 0.
        let has_landed = world.animation.get(id).is_some_and(|animation| animation.reaches(2));
        if has_landed {
            world.sounds.play("step.wav");
        }
    }
}
```

A rule can also make an object with an animation:

```rust
pub fn explode(world: &mut World, position: Vec2) {
    let id = world.objects.add("Explosion");
    world.place.set(id, Place::at(position));
    world.sprite.set(id, Sprite { picture: "explosion.png".into(), ..Sprite::default() });
    world.animation.set(id, Animation::of("explode"));
    // It goes when the animation is over.
    world.lifetime.set(id, Lifetime::of(Fx::ZERO));
}
```

### Write letter by letter

A [text](objects.md#text) with a **Speed** appears letter by letter, as in a conversation. `say` gives it other words, and starts again from the first letter. If it says the same already, it just goes on.

```rust
#[derive(Component)]
pub struct Talk {
    #[hidden]
    pub line: i32,
}

const LINES: [&str; 3] = [
    "Who goes there?",
    "Ah, it is you! Take this {coin.png}.",
    "Press {#ffcc33}{jump}{#} to reach the roof.",
];

pub fn talk(world: &mut World) {
    let is_next = world.keys.pressed("jump");
    for (id, talk) in world.talk.iter_mut() {
        let Some(text) = world.text.get_mut(id) else { continue };
        if is_next && !text.is_over() {
            // Whoever is in a hurry gets the rest of the line at once.
            text.finish();
        } else if is_next && talk.line + 1 < LINES.len() as i32 {
            talk.line += 1;
        }
        text.say(LINES[talk.line as usize]);
    }
}
```

`letters_shown()` tells how many letters are there, for example to play a sound with each of them. Letters go on to appear while the game is paused, so that a conversation can stop everything else.

In the [arena](../../games/arena), a little robot talks like this. `guide.rs` and the scene `parts/speech` show how its mouth and its voice go with the letters.

If a text has a number in it, write it with `say_with`, as in `text.say_with("Wave {wave}", &[("wave", &wave)])`. Then it can be [translated](translations.md#texts-in-code) as a whole.

A font has a name like a picture: `text.font = "title.ttf".into()`, or `"pixel"` and `"smooth"` for those of the engine.

### Wait for a while

A `Timer` counts down. Keep it in a hidden field, and let it run once in every tick:

```rust
#[derive(Component)]
pub struct Wand {
    #[hidden]
    pub loading: Timer,
    #[hidden]
    pub glitter: Timer,
}

pub fn cast(world: &mut World) {
    for id in world.wand.ids() {
        let wand = &mut world.wand[id];
        wand.loading.run();
        if world.keys.pressed("cast") && !wand.loading.is_running() {
            wand.loading.start(fx!(0.5));
            world.sounds.play("spell.wav");
        }
        if wand.glitter.run_every(fx!(0.1)) {
            let spark = world.add_scene("spark", world.place[id].position);
            world.lifetime.set(spark, Lifetime::of(fx!(0.4)));
        }
    }
}
```

| Code | What it does |
|---|---|
| `timer.start(seconds)` | Runs for this long from now on |
| `timer.run()` | Goes on by one tick. It is true in the tick in which the time is over. |
| `timer.run_every(seconds)` | The same, but it starts again by itself |
| `timer.is_running()` | Whether there is time left |
| `timer.left()` | How many seconds are left |
| `timer.stop()` | Ends it before its time |

If something should only be gone after a while, it needs no rule at all. Give it a [Lifetime](objects.md#lifetime). To move, grow or fade something over time, give it a [Tween](effects.md#move-turn-and-fade).

### Make a form with corners

```rust
pub fn drop_a_rock(world: &mut World) {
    let points = Points::new([vec2!(-1, -0.5), vec2!(1, -0.5), vec2!(0.5, 0.6), vec2!(-0.4, 0.8)]);
    let rock = world.objects.add("Rock");
    world.place.set(rock, Place::at(vec2!(0, 6)));
    world.shape.set(rock, Shape { form: Form::Free, points: points.clone(), ..Shape::default() });
    world.collider.set(rock, Collider { form: Form::Free, points, ..Collider::default() });
    world.body.set(rock, Body::default());
}
```

`Points::new` stops the game if lines cross. For points that a rule works out, there is `Points::try_new`, which returns a `Result`.

### Put an object inside of another one

```rust
pub fn give_it_a_hat(world: &mut World) {
    let Some(basket) = world.objects.find("Basket") else { return };
    let hat = world.objects.add("Hat");
    world.place.set(hat, Place::at(vec2!(0, 0.5)));
    world.shape.set(hat, Shape { size: vec2!(1, 0.5), ..Shape::default() });
    if let Some(object) = world.objects.get_mut(hat) {
        object.parent = Some(basket);
    }
}
```

`world.place` is relative to the outer object. `world.objects.place(&world.place, hat)` gives the place in the world.

`world.objects.parents(hat)` gives everything around the hat, from the closest on, and `world.objects.children(basket)` what is directly inside of the basket.

### Rules and things that rest

Things [far from the players](objects.md#far-from-the-players) rest. Loops over `ids()` and `iter()` leave them out. When a rule has to count all of them, it asks for all, or it would think that every star was caught as soon as none is awake:

```rust
pub fn praise(world: &mut World) {
    // With those that rest far away.
    if world.tick % 600 == 0 && world.star.ids_all().is_empty() {
        world.log.write("All stars are caught");
    }
}
```

Something with **Counts time** rests too, and hears how long it was left alone. This star glows a little more for every second that went by, seen or not:

```rust
pub fn ripen(world: &mut World) {
    for id in world.star.ids() {
        // 1 while somebody is near, and all the missed ticks after a rest.
        let seconds = Fx::int(world.passed(id) as i32) * STEP;
        world.shape[id].glow = (world.shape[id].glow + seconds).min(Fx::ONE);
    }
}
```

### Remove things that are out of sight

```rust
pub fn tidy_up(world: &mut World) {
    for id in world.star.ids() {
        if !world.place[id].position.is_within(fx!(30), Vec2::ZERO) {
            world.objects.remove(id);
        }
    }
}
```

Removed objects are gone once the current system is done, together with everything inside of them.

### Let the camera follow

If both are in the same scene, choose the player in the field **Follow** of the [camera](objects.md#camera). With levels, the camera is usually in the main scene, and a rule tells it whom to follow:

```rust
pub fn follow(world: &mut World) {
    let basket = world.basket.ids().first().copied();
    for (_, camera) in world.camera.iter_mut() {
        camera.follow = basket;
        // The view stops at the edges of this level.
        camera.area = vec2!(40, 20);
    }
}
```

The camera moves at the end of each tick, after all rules. When it gets something new to follow after nothing, or after something that is gone, it is there at once.

`world.shake_camera(fx!(0.3))` shakes the picture for a moment, for example when something explodes. The number is how far it moves at first. Only the picture shakes: the place of the mouse stays the same, and so does what is inside of the camera.

### Maps

A cell of a [map](objects.md#tiles) has a whole number for its column and one for its row, counted from the place of the object. Rules know the tiles by their number in the picture, and by the name of their [kind](editor.md#kinds-of-tiles).

| Code | What it does |
|---|---|
| `world.cell_at(map, position)` | The cell at a place in the world |
| `world.cell_center(map, cell)` | Where the middle of a cell is in the world |
| `world.tile_kind(map, cell)` | The name of the kind that is there, such as `Some("wall")` |
| `world.cells_of(map, "gold")` | All cells with this kind, from the lowest row to the highest |
| `world.set_tile(map, cell, "wall")` | Puts the tile of a kind there that fits, and fits those around it |
| `world.set_tile(map, cell, 7)` | Puts exactly this tile there |
| `world.set_tile(map, cell, None)` | Empties the cell |
| `world.tiles[map].cells.get(cell)` | The tile itself, or `None` |
| `cell.beside(1, 0)` | The cell in the next column |
| `world.cells_beside(map, cell)` | All cells that have a side in common with it: four, or six in a map of [hexagons](editor.md#isometric-maps-and-hexagons) |
| `world.cell_distance(map, from, to)` | How many steps it is from one cell to another, over the sides of cells and with nothing in the way |
| `world.cell_route(map, from, to, cost)` | The cheapest [way over the cells](ways.md#turn-based-games-on-a-map), around what cannot be entered |
| `world.cells_in_reach(map, from, 5, cost)` | Every cell that can be reached with 5 points |

In a map of hexagons, the cells around one have other numbers in every second row or column. So ask with `cells_beside`, and not with `beside`. Then the rule works in every kind of map.

Here, a star breaks the wall that it falls on. It touches the map as a whole, and the tile is a little further on, against `away`:

```rust
pub fn break_walls(world: &mut World) {
    for id in world.star.ids() {
        let hit = world.touches.of(id).find(|touch| world.tiles.has(touch.other));
        let Some(hit) = hit else { continue };
        let inside = world.place[id].position - hit.away * fx!(0.5);
        let cell = world.cell_at(hit.other, inside);
        if world.tile_kind(hit.other, cell) == Some("wall") {
            world.set_tile(hit.other, cell, None);
        }
        world.objects.remove(id);
    }
}
```

What changes is a part of the run: it goes back when you go back on the timeline, and it is there again when the run is repeated. The scene stays as you painted it.

### Pause

`world.pause()` stops the game once the tick is over. Physics, animations and lifetimes stand still, and of all systems only those run that `main.rs` lists under `always`:

```
always {
    menu::update,
}
systems {
    basket::update,
    lindworm::physics,
}
```

One of them has to end the pause again:

```rust
pub fn pause_or_go_on(world: &mut World) {
    if !world.keys.pressed("pause") {
        return;
    }
    if world.is_paused() {
        if let Some(menu) = world.objects.find("Menu") {
            world.objects.remove(menu);
        }
        world.resume();
    } else {
        world.add_scene("menu", Vec2::ZERO);
        world.pause();
    }
}
```

A menu does not need any of this. Its [overlay](interface.md#your-first-menu) pauses the game by itself, and goes on when it is closed.

The systems under `always` run in every tick, also without a pause, and before all others. Music goes on while the game is paused, and sounds that repeat are silent. Another level or `world.restart()` ends the pause.

### Let the player choose settings

[Sliders, switches and choices](interface.md#settings-without-code) can change these without a rule. The window and the mouse follow at once:

| Setting | Starts at | Meaning |
|---|---|---|
| `world.settings.full_screen` | `false` | Fills the whole screen |
| `world.settings.resolution` | 0 | How many rows of pixels are drawn, such as 1080 for 1920 x 1080. A window gets this size. On a full screen, fewer rows look softer and are less work for a slow graphics card. With 0, the window keeps its size, and the picture is as sharp as the screen. |
| `world.settings.vsync` | `true` | Shows a new picture only when the screen is ready for it, so that it never tears |
| `world.settings.fps_cap` | 0 | How many pictures are shown in a second at most, up to 1000. With 0 there is no cap. With vsync, there are never more than the screen shows. Browsers always use vsync. |
| `world.settings.background_fps_cap` | 0 | The same while another window is in front, which saves power. With 0 there is only the other cap. The rules go on at their speed. |
| `world.settings.low_latency` | `false` | Prepares only one picture ahead, and not two. The screen shows a little sooner what the player does, but a slow computer shows fewer pictures. |
| `world.settings.whole_pixels` | `false` | For [pixel art](editor.md#pixel-art). With a `resolution`, every pixel of the picture becomes a sharp square of 2 x 2, 3 x 3 or more pixels on the screen, and all are the same size. What is left over at the edges stays black. A window keeps its size. |
| `world.settings.smooth_edges` | `true` | Blends the edges of shapes and turned pictures with what is behind them (anti-aliasing). Without it they have steps, as in old games. |
| `world.settings.brightness` | 1 | How bright everything is. More is for screens that are too dark, and black stays black. 0.5 to 1.5 is a good range. |
| `world.settings.bloom` | 1 | How strongly things shine, as a part of the **Bloom** of the [camera](objects.md#camera). With 0, a slow graphics card has less to do. |
| `world.settings.shake` | 1 | How far `world.shake_camera` shakes the picture. Some players get sick from it, so let them choose 0. |
| `world.settings.particles` | 1 | How many of all [particles](effects.md) are drawn, from 0 for none to 1 for all. Rules never notice. |
| `world.settings.mouse_speed` | 1 | How fast the mouse is while the game has a [crosshair](input.md#a-crosshair-instead-of-the-arrow) |
| `world.settings.rumble` | 1 | How strongly [controllers shake](input.md#let-the-controller-shake), from 0 for not at all to 1 |
| `world.settings.language` | empty | The [language](translations.md) that the player chose, such as `nl`. If it is empty, the game speaks that of the computer if it can. |
| `world.settings.interface_size` | 1 | How large menus and everything else in an [overlay](objects.md#overlay) is, for players who need larger letters |

The first eight can start with other values. Choose them in the [settings of the project](editor.md#settings).

For everything else, choose a name of your own. Such a setting is a number:

```rust
pub fn choose_help(world: &mut World) {
    if world.keys.pressed("more_help") {
        world.settings.set("aim_help", fx!(0.5));
    }
    if world.keys.pressed("full_screen") {
        world.settings.full_screen = !world.settings.full_screen;
    }
}

pub fn aim_help(world: &World) -> Fx {
    // 0, if the player never chose anything.
    world.settings.get("aim_help").unwrap_or(fx!(0))
}
```

Settings stay when the level changes, and after `world.restart()`. An exported game also remembers them until the next time, together with the [volumes](sound.md#let-the-player-set-the-volume) and the [keys](input.md#let-the-player-choose-other-keys). In the editor, every run starts with the values that a new player has, and the window of the editor never changes.

The [arena](../../games/arena) has a whole menu for all of this. Look at its scenes `settings` and `pause`.

### Save progress

What is in `world.saved` stays when the game is closed, such as gold, best scores and what is unlocked. Give every value a name:

```rust
pub fn earn(world: &mut World) {
    if world.keys.pressed("sell") {
        let gold = world.saved.get("gold").unwrap_or(0);
        world.saved.set("gold", gold + 50);
    }
    if world.keys.pressed("hire") {
        let mut heroes = world.saved.list::<String>("heroes");
        heroes.push("mage".to_owned());
        world.saved.set_list("heroes", heroes);
    }
}
```

| Code | What it does |
|---|---|
| `world.saved.get("gold")` | The value, or `None` if it was never saved |
| `world.saved.set("gold", 50)` | Saves it, in place of the last one |
| `world.saved.list::<i32>("best")` | A list, which is empty if it was never saved |
| `world.saved.set_list("best", [30, 20])` | Saves a list, in place of the last one |
| `world.saved.remove("gold")`, `clear()` | Forgets one value or all of them |

Whole numbers, `Fx`, `bool` and `String` can be saved. Ask for a value as what it was saved as: a number that is too large for an `i32` is `None` if you ask for one, so use `i64` for numbers above two billion.

This also stays when the level changes, and after `world.restart()`. You do not have to write a file: an exported game does it within a second, and when it is closed. `best.rs` in the [arena](../../games/arena) keeps the best time and the most kills like this.

In the editor, every run starts with nothing saved. To try out a shop, switch on **Game > Keep progress between runs**. Each run then starts with what the last one that you played had saved, together with its [settings](#let-the-player-choose-settings) and [volumes](sound.md#let-the-player-set-the-volume), but not with its keys. **Forget the kept progress** starts over. Runs that you [played before](playing.md#runs-you-played-before) always repeat with what they started with.

### Do something at random

```rust
pub fn twinkle(world: &mut World) {
    for id in world.star.ids() {
        // Once per second on average.
        if world.random.below(60) == 0 {
            let part = world.random.between(fx!(0), fx!(1));
            world.shape[id].color = Color::hex(0xFFD766).mix(Color::WHITE, part);
        }
    }
}
```

### Think about many things at once

A rule does one object after the other, on one core of the processor. If each of many objects has to work something out, such as who is near or what is in the way, `world.think_together` lets them all do it at once, on all cores:

```rust
pub fn spread_out(world: &mut World) {
    let stars = world.star.ids();
    // All of them look at the world as it is now.
    let ways = world.think_together(stars, |world, id| {
        let place = world.place[id].position;
        let near = world.near(place, fx!(1)).into_iter().filter(|other| world.star.has(*other));
        near.fold(Vec2::ZERO, |way, other| way + place - world.place[other].position)
    });
    // Then each of them moves, one after the other.
    for (id, way) in ways {
        world.place[id].position += way.normalized_or(Vec2::ZERO) * STEP;
    }
}
```

- The function gets the world only to look at it. It cannot change anything or draw random numbers. Do that when you go through the answers.
- The answers come in the order of the list, and are the same on every computer, however many cores it has.
- It pays for thousands of objects, or for a few that each search for long. With 20,000 that each look around, eight cores take about a sixth of the time. For a handful, a loop is as quick.
- Whatever the function takes from the rule around it has to be moved into it, as in `move |world, id| …`.

## Find mistakes

- `world.log.write(format!("…"))` leaves a mark on the timeline, together with the tick.
- `println!` writes to the **Output** panel. It keeps the last 2,000 lines, and cuts very long ones.
- If a rule panics, the game stops at that tick. You see the line of code, and can go back to what happened before.

[Playing and looking back](playing.md) shows what you can do with a frozen game.

### See what a rule is doing

Draw what the rule is thinking. The editor shows it over the game, also when you go back in a run. Exported games never do.

```rust
pub fn show_ways(world: &mut World) {
    for (id, body) in world.body.iter() {
        let position = world.objects.place(&world.place, id).position;
        world.debug.line(position, position + body.velocity, Color::hex(0x7CDB8A));
        world.debug.circle(position, fx!(1), Color::hex(0xFFD766));
        world.debug.text(position + vec2!(0, 1.3), world.objects.name(id), Color::WHITE);
    }
}
```

There is also `rect(center, size, color)` for the outline of a box. Everything stays for one tick, so draw it again in every tick. The lines are thin at any zoom, and the texts are always small.

A value that belongs to no place goes to the [statistics](playing.md#see-how-fast-it-runs), which **F9** shows:

```rust
pub fn count_stars(world: &mut World) {
    world.debug.value("Stars", world.star.iter().count());
}
```

It also stays for one tick. With the same name again, it takes the place of the one before.

## Bots

A bot plays the game in place of a person. An [AI](ai.md) can use it to play whole games, because it reacts to what happens. It is a function that looks at the world and returns what to press in the next tick:

```rust
/// Walks to the nearest star, and stops after ten points.
pub fn collector(world: &World) -> Option<Pad> {
    let (basket, _) = world.basket.iter().next()?;
    let basket = world.place[basket].position;
    let ways = world.star.iter().map(|(id, _)| world.place[id].position - basket);
    let way = ways.min_by_key(|way| way.length_squared()).unwrap_or(Vec2::ZERO);
    let key = if way.x > Fx::ZERO { Button::Right } else { Button::Left };
    let is_done = world.score.iter().any(|(_, score)| score.points >= 10);
    (!is_done).then(|| world.press(&[key], basket + way))
}
```

`world.press` takes the buttons that are down, and the place in the world that the mouse points to. If your game has [actions](input.md), use `world.act(&["jump"], &[("move", way)], place)`: what is held, where each direction points, and the place of the mouse. It does exactly these actions. A player who presses a key does all actions that are on it, and so does `world.press_keys(&[Key::E, Key::PadA], place)`. The run ends when the bot returns `None`.

List your bots in `main.rs`, after the systems:

```
bots {
    bots::collector,
}
```

A bot only sees the world and cannot change it, so it can do nothing that a player could not do. The run it plays is saved like any other, as a list of inputs. When an AI plays many games in a row, only the first ones that crash or break a [check](#checks) are saved.

One bot is always there. `random` presses anything, with the keys, the mouse and your actions, and finds situations that nobody thought of. Together with checks it is a good way to look for mistakes: "Play 50 games with the random bot, and tell me what goes wrong." A run of it that crashes or breaks a check is [made shorter](#find-mistakes-with-random-play) before it is saved, unless that would lose some of what went wrong.

## Checks

A check says what has to be true after every tick, whatever the player does. It is a function that looks at the world, and returns what is wrong or `None`:

```rust
/// Nobody steers the basket out of the picture.
pub fn basket_is_in_sight(world: &World) -> Option<String> {
    let (id, _) = world.basket.iter().next()?;
    let x = world.place[id].position.x;
    (x.abs() > fx!(20)).then(|| format!("the basket is at {x}"))
}
```

List your checks in `main.rs`, after the systems and the bots:

```
checks {
    checks::basket_is_in_sight,
}
```

After them can come a list of the levels whose [land the game makes](endless.md), such as `generate { "island" => land::island }`.

From then on, every run is checked: when you play, when an [AI](ai.md) plays, and in [tests](#tests) with a `Trial`. The game goes on, and the first tick where a check does not hold is listed under **Problems**. Click it to see that tick. A check cannot change the world, and exported games do without them.

## Tests

A game is an ordinary Rust project, so `cargo test` works in its folder. On a computer where you never opened the project in the editor, run `lindworm-editor setup path/to/game` first, so that cargo finds the engine. Tests can play it without a window, much faster than in real time. Put them at the end of a file of your code:

```rust
#[cfg(test)]
mod tests {
    use lindworm::prelude::*;
    use lindworm::testing::{Recording, check_independent, check_rollback, play};
    use lindworm::{Scene, Sim};

    use crate::World;

    /// The main scene, all other scenes and the animations of the pictures.
    fn scenes() -> Scene {
        lindworm::start_scene!("../scenes/main.scene").unwrap()
    }

    #[test]
    fn stars_fall() {
        // Everything that the scenes say fits the code.
        assert_eq!(lindworm::check::<World>(&scenes()), []);

        // A game with the seed 1, and a recording of it.
        let mut sim = Sim::<World>::new(1, &scenes());
        let mut recording = Recording::<World>::new(1, &scenes());
        let hold_left = Pad::new([Button::Left].into_iter(), [0, 0]);
        for _ in 0..2 * 60 {
            sim.step(&[hold_left]);
            recording.push(&[hold_left]);
        }
        assert_eq!(sim.game().star.ids().len(), 1);

        // The run gives the same result every time.
        check_rollback(&recording, 8).unwrap();
        check_independent(&recording).unwrap();
        assert_eq!(play(&recording).unwrap().last(), Some(&sim.hash()));
    }
}
```

`start_scene!` takes the path from the file that it is written in to the main scene. Load the scenes with it, and not only `main.scene`, or the test plays a game without its other scenes and animations.

| Code | What it does |
|---|---|
| `Sim::<World>::new(seed, &scenes)` | A game before its first tick. The same seed gives the same random numbers. |
| `sim.step(&[pad])` | Plays one tick with what is pressed. With [several players](players.md#bots-tests-and-ais), it is `sim.step(&pads)`. |
| `sim.game()` | The [world](#the-world), to look at |
| `Pad::new(buttons, mouse)` | What is pressed. `sim.game().press(&buttons, place)` points the mouse at a place in the world instead, and `sim.game().act(&["jump"], &[], place)` does [actions](input.md). |
| `Trial::<World>::new(seed, &scenes)` | A game whose `trial.world` the test can change, to try one rule. `trial.step(pad)` plays a tick, and `trial.wait(60)` a second without keys. It cannot be recorded. It prints what it cannot use in the scenes, such as a misspelled field, as `cargo run` does. A scene that the test makes itself has none of the game's actions: `Scene::default().with_actions(lindworm::actions!())` gives them to it. |
| `broken_check(sim.game())` | The first of your [checks](#checks) that does not hold. A `Trial` asks them after every tick, and fails. |
| `explore::<World>(seed, &scenes, ticks)` | [Plays with random keys](#find-mistakes-with-random-play), to find what crashes the rules or breaks a check |
| `shorten::<World>(&run)` | Makes a failing `RunFile` as short as it can |
| `RandomPlayer::new(seed, &scenes().actions)` | Presses anything. `player.press()` gives the pad for the next tick. |
| `check_rollback(&recording, 8)` | Goes back 8 ticks on every tick, and fails if a value is missing from the state |
| `check_rebuild(&recording, 1)` | Every so many ticks, here on every one, goes on from a copy of the world in which everything that is only kept to save time is worked out anew. It also checks the copies of the world that only take over what changed. It fails if any of that changes what happens, which is a fault in the engine. |
| `check_independent(&recording)` | Runs two games in turn, and fails if they share a value outside of the world |
| `check_wrong_guesses(&recording, 1..=12)` | Goes ahead with inputs from other ticks, goes back up to 12 ticks, and repeats the right ones, as rollback netcode does |
| `kept_run::<World>(text, &scenes().actions)` | A recording from [a file](#repeat-a-run-in-a-test) |
| `play_to_end(&recording)` | The game at the end of a recording, as a `Sim`. It fails if a rule panics, or if one of your checks does not hold. |
| `hashes_to_store(&recording)` | The run summed up as a short text, to keep in a file |
| `check_stored_hashes(&recording, stored)` | Compares a run with such a text, and fails if any tick is another one |
| `play(&recording)` | A hash of the state before the first tick and after each one |

The stored text tells whether a run still comes out as it did before, or on another computer. A check that fails says after which tick the state first differs, and in which parts of it: in a component, or in the random numbers, the objects, the keys and so on. Where it has both states, it also names the first object and field. A stored text has no states, so it names what differed by the end of that second. A test that starts in a level, as **Play this scene** does, loads `Scene { level: Some("cave".to_owned()), ..scenes() }`.

The [tests of the arena](../../games/arena/src/tests.rs) do most of this. [Its check](../../games/arena/src/checks.rs) holds while random keys are pressed, [its bot](../../games/arena/src/bots.rs) plays whole games, and stored hashes show whether they come out the same on every system.

### Find mistakes with random play

`explore` presses random keys for as many ticks as you give it, and asks your [checks](#checks) after every tick. Keys that are pressed from the start of a game rarely get far. So `explore` keeps the states in which something new happened, such as another level, place, object, value or sound, and goes on from them with other keys. You have to write nothing for this. The same seed does the same.

```rust
#[cfg(test)]
mod random_play {
    use lindworm::testing::explore;

    use crate::World;

    #[test]
    fn nothing_goes_wrong() {
        let scenes = lindworm::start_scene!("../scenes/main.scene").unwrap();
        if let Err(failure) = explore::<World>(1, &scenes, 20_000) {
            std::fs::create_dir_all("runs").unwrap();
            std::fs::write("runs/found.run", failure.run.write()).unwrap();
            panic!("{failure}This run is in runs/found.run.");
        }
    }
}
```

The run of a `failure` is made short before you get it: ticks are taken out and keys let go, as long as the same check still fails, or the same rule still panics. Its message says when that happens, and what is pressed. With the two lines above, the run is also in the list of files of the editor, to [watch it](#repeat-a-run-in-a-test). Name the file after the mistake once you have corrected it, and keep it as a test.

A run that passes can still hide mistakes. Random keys rarely win a fight or solve a puzzle, and what needs that stays unseen. A [bot](#bots) can get there.

### Repeat a run in a test

When you corrected a mistake, a test can repeat the run in which it happened, so that it never comes back. Point at the run under **Runs**, click **Keep it for a test**, and give it a name. An AI can do the same. That writes a [file](files.md#runs-that-tests-repeat) with the scenes and everything that was pressed, which this test reads:

```rust
#[cfg(test)]
mod old_mistakes {
    use lindworm::testing::{kept_run, play_to_end};

    use crate::World;

    #[test]
    fn a_lost_star_starts_a_new_round() {
        let scenes = lindworm::start_scene!("../scenes/main.scene").unwrap();
        let text = include_str!("../runs/lost-star.run");
        let run = kept_run::<World>(text, &scenes.actions).unwrap();
        let end = play_to_end(&run).unwrap();
        let (_, score) = end.game().score.iter().next().unwrap();
        assert_eq!(score.points, 0);
    }
}
```

If the mistake was a crash, the test is done after `play_to_end`. When you change a rule, the run can go on differently, so only check what matters. To see what a run does, click its file in the list of files.
