# Your first game

In this tutorial you make a small game from an empty project: stars fall from the sky, and you catch them with a basket. You draw the scene, write four short pieces of Rust, play, look back in time, and export the game.

You need [the editor and Rust](install.md). You don't need to know Rust well. All code is here to copy.

## 1. Start a project

Start the editor. Type `Star catcher` as the name, and press **Create empty project**.

## 2. Draw the basket

1. Press **Add camera** on the right. The camera decides what the player sees, and its frame shows how much that is.
2. Press **B** and draw a flat box near the bottom of the frame, about 2 wide and 0.5 high.
3. Press **F2**, type `Basket`, and press Enter.
4. Pick a color in the **Shape** section on the right.

![The scene with a camera and the basket](../images/scene.png)

Press **F5** to play, and F5 again to stop. Nothing moves yet, because nothing has a rule.

## 3. Make it move

What an object is and does comes from its components. **Place** and **Shape** are built in, and now you make one yourself:

1. Select the basket and press **Add**.
2. Type `Basket` and press Enter.

![The search for components offers to create Basket in Rust](../images/new-component.png)

The editor makes the file `basket.rs`, adds it to the game, and gives the component to the object. Replace the content of `src/basket.rs`:

```rust
use lindworm::prelude::*;

use crate::World;

/// Moves left and right with the arrow keys, or with A and D.
#[derive(Component)]
pub struct Basket {
    /// Units per second.
    #[default(12)]
    #[range(0..=20)]
    pub speed: Fx,
}

pub fn update(world: &mut World) {
    for (id, basket) in world.basket.iter() {
        let direction = world.keys.direction();
        let position = &mut world.place[id].position;
        position.x += direction.x * basket.speed * STEP;
        // Not further than the edges of the view.
        position.x = position.x.clamp(fx!(-7.5), fx!(7.5));
    }
}
```

Press **Ctrl S** to save and build, then **F5** to play. The arrow keys move the basket. This is the shortest way to read them. [Keys and controllers](input.md) shows how to choose other keys and use a controller.

What the code says:

- The **struct** is the data of the component. `speed` now shows up in the inspector as a slider from 0 to 20, with your comment as its help text.
- **`update`** is the rule. The game calls it 60 times per second. `STEP` is the length of one such tick in seconds, so `speed` is in units per second.
- **`world`** holds everything in the game. There is one table for each component: `world.basket`, `world.place` and so on.
- **`Fx`** is a number with a fraction. `fx!(7.5)` writes one down. Games use it instead of `f32`, because it gives the same result on every computer.

## 4. Count points

1. Press **F1** to go back to the scene, then **T**, and click near the top of the frame.
2. Type `0` as the text, and press Enter.
3. Press **F2** and name the object `Score`.
4. Press **Add**, type `Score` and press Enter.

Replace the content of `src/score.rs`:

```rust
use lindworm::prelude::*;

use crate::World;

/// Counts the caught stars, and writes the number into the text of its object.
#[derive(Component)]
pub struct Score {
    pub points: i32,
}

pub fn update(world: &mut World) {
    for (id, score) in world.score.iter() {
        world.text[id].text = score.points.to_string();
    }
}
```

## 5. Catch a star

The basket can only catch things that it can touch. Select it, press **Add** and choose **Collider**. It takes on the size of the shape.

There is no star in the scene, because the game adds them while it runs. So this time you make a component without an object. Press **Escape** to select nothing, press **+** above the files, choose **New component in Rust**, and name it `Star`.

Replace the content of `src/star.rs`:

```rust
use lindworm::prelude::*;

use crate::World;

/// Is worth a point if the basket catches it. If it falls past, the game starts
/// again.
#[derive(Component)]
pub struct Star;

pub fn update(world: &mut World) {
    for id in world.star.ids() {
        let is_caught = world.touches.of(id).any(|touch| world.basket.has(touch.other));
        if is_caught {
            for (_, score) in world.score.iter_mut() {
                score.points += 1;
            }
            world.log.write("Caught a star");
            world.objects.remove(id);
        } else if world.place[id].position.y < fx!(-6) {
            world.restart();
        }
    }
}
```

`world.touches` knows what touched what. `world.log.write` leaves a note that you will find again in step 7.

## 6. Let it rain

1. Press **F1**, then **Ctrl Shift N** for an empty object, and name it `Rain`.
2. Press **Add**, type `Rain` and press Enter.

Replace the content of `src/rain.rs`:

```rust
use lindworm::prelude::*;

use crate::World;
use crate::star::Star;

/// Drops a star every now and then.
#[derive(Component)]
pub struct Rain {
    /// Seconds between two stars.
    #[default(1.5)]
    #[range(0.1..=5)]
    pub pause: Fx,
    /// Runs until the next star.
    #[hidden]
    pub countdown: Timer,
}

pub fn update(world: &mut World) {
    for id in world.rain.ids() {
        let rain = &mut world.rain[id];
        if rain.countdown.run_every(rain.pause) {
            drop_a_star(world);
        }
    }
}

fn drop_a_star(world: &mut World) {
    let x = world.random.between(fx!(-7), fx!(7));
    let form = Form::Round;
    let size = vec2!(0.6, 0.6);
    let color = Color::hex(0xFFD766);

    let star = world.objects.add("Star");
    world.star.set(star, Star::default());
    world.place.set(star, Place::at(Vec2::new(x, fx!(5.5))));
    world.shape.set(star, Shape { form, size, color, ..Shape::default() });
    // The basket should notice the star, and not be hit by it.
    world.collider.set(star, Collider { form, size, solid: false, ..Collider::default() });
    world.body.set(star, Body { gravity: fx!(5), ..Body::default() });
}
```

A new object starts out empty. `set` gives it one component after the other, just like the **Add** button does. **Body** is built in and makes it fall.

Press **Ctrl S** and **F5**, and catch some stars.

## 7. Look back

Press **F6** while you play. The game freezes, and the timeline shows the whole run:

![The frozen game with a selected star, the path it fell along and its values over time](../images/timeline.png)

- Drag along the timeline to go back to any moment. The white marks are the lines you wrote with `world.log.write`.
- Click a star to see the path it fell along, all its values, and how they changed.
- Press **Play on from here**, or F6, to go on from that moment. This is good for trying a hard part again.

## 8. Change the game while it runs

Is it too easy? Freeze the game, select **Rain** on the left, open the tab **At the start** on the right, and set **Pause** to 0.8. The editor repeats your run with the new value and shows the same moment. Press **F6** to play on.

This works with code too. Change something in `rain.rs`, such as the gravity of the stars, and press **Ctrl S**. The game goes on with the new rule.

## 9. Give it to others

Press **Ctrl E** and choose what to export for. You get a program for Linux or Windows, or a web page that you can upload to a site such as itch.io. Nobody needs Lindworm or Rust to play it.

## Where to go from here

- Make the stars faster with every point, or add bombs that must not be caught.
- [Make a table](tables.md#your-first-table) with different things that fall.
- [Add effects](effects.md#your-first-effects): a fire, sparks for every star, and light.
- [Add a menu](interface.md#your-first-menu) that pauses the game.
- [Objects and components](objects.md) shows everything that is built in.
- [Writing code](code.md) has short answers to common questions.
- The [arena](../../games/arena) is a larger game with a title screen, three painted levels, enemies, waves, a robot that talks, and effects. Open its folder in the editor to see how a game is put together from many scenes.
