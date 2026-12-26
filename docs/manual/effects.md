# Effects

Sparks, smoke, fire, rain, light, things that move and fade by themselves, and a dark screen between two levels: all of them are ordinary objects and components. The editor has ready-made ones to start from, and you can change every value of them.

![A campfire in the editor, with its smoke and the values of its particles](../images/effects.png)

## Your first effects

This makes [your first game](first-game.md) look alive. In another project, use the objects that you have there.

### 1. Light a fire

1. Press **F1** for the scene, and **Escape** to select nothing. Press **Add effect** on the right, and choose **Fire**.
2. Drag it to where it should burn. Effects play in the scene all the time, so you see it without starting the game.
3. Press **Open scene** at the top of the inspector. The fire is a scene of your project now, with the name `parts/fire`, and it is yours to change. It has two objects with particles: **Flames** and **Embers**.
4. Select **Flames**, and drag **Rate**, **Size** and **Life** to other values. Choose another **Color**. The fire changes at once, and so does every other fire in the game.

### 2. Throw sparks

1. Click the tab **main**, press **Escape** and then **Add effect**, and choose **Sparks**. In the editor, they fly again and again. In the game, they fly once.
2. Press **Delete**. A rule is going to add them, so they are not needed here. Their scene `parts/sparks` stays under **Files**.
3. Open `star.rs`, and write this line above `world.objects.remove(id);`:

   `world.add_scene("parts/sparks", world.place[id].position);`

4. Press **Ctrl S** and **F5**. Every star that you catch bursts.

### 3. Let the stars shine

1. In `rain.rs`, find the line with `Shape { form, size, color`, and make it `Shape { form, size, color, glow: fx!(1), ..Shape::default() }`.
2. In the scene, select the camera. **Bloom** says how strongly everything that glows shines on what is around it.

### 4. Let the points jump

1. Select **Score**, press **Add**, and choose **Tween**. It changes an object over time.
2. Set **Seconds** to 0.3, **Plays** to **Backwards**, and both numbers of **Grow to** to 1.6. The text now starts large, and goes back to its own size.
3. It should do that with every star. In `star.rs`, change the loop that counts the points:

   `for (id, score) in world.score.iter_mut() { score.points += 1; world.tween[id].start_over(); }`

4. Press **Ctrl S** and **F5**, and catch a star.

### 5. Fade to the next level

For this, your game needs [levels](code.md#change-the-level).

1. Press **Add effect** and choose **Fade**. This one is not placed in a scene. It makes the scene `parts/fade`, and shows it to you.
2. In your rule, write `world.open_level_with("cave", "parts/fade");` instead of `world.open_level("cave");`.

The screen gets dark, the level changes, and the new one appears. A button does the same without a rule: choose **OpenLevel** for **Does**, and `parts/fade` for **Through**.

## The ready-made ones

| Effect | |
|---|---|
| **Sparks** | Once, such as for a hit. They remove themselves. |
| **Explosion** | Once: a flash, sparks and smoke |
| **Smoke** | Goes on and rises |
| **Fire** | Goes on, with embers |
| **Rain** | Goes on. It is as wide as the view of a new camera. |
| **Snow** | The same with flakes that sway |
| **Fade** | Between levels: the screen gets dark |
| **Circle** | Between levels: a circle closes and opens again |
| **Wipe** | Between levels: the dark comes in from the left |

For rain that follows the player, put it inside of the camera.

## Make your own particles

1. Press **Ctrl Shift N** for an empty object, and give it a name.
2. Press **Add** and choose **Particles**.

They fly to where the object points, and that is to the right at first. Turn it with the circle above it, or with its **Angle**. **Spread** says how far they fly apart, and at 360 they fly everywhere.

[Particles](objects.md#particles) in the list of components explains every value. These are the ones that matter for what you often want:

| What you want | How |
|---|---|
| All at once, such as sparks | **Rate** 0, and a number for **Burst** |
| The object should be gone afterwards | Add a **Lifetime** with **Seconds** 0 to the outermost object. It waits until the last particle is gone. |
| Something soft, such as smoke | **Soft** 1, and an **End size** larger than the **Size** |
| Lines, such as rain and fast sparks | A small number for **Stretch** |
| It should not look as if it just began | **Ahead** |
| From a wide place, such as snow from the sky | **Area** and **Area form**. The scene shows the area while the object is selected. |
| A trail of smoke | **Speed** 0, and put it inside of what moves. For a smooth streak, use a [trail](#trails-and-lines) instead. |
| A shield or an aura that moves along | **Follows** |
| Everything flows into the middle | **Area form** on **Ring**, **Speed** 0, **Pull** 1, and some **Swirl** |
| Leaves, coins, or an animation | A **Picture**. If it has several frames, each particle shows them once in its life. |
| They should not all be alike | **Vary** |

Larger effects are made of several objects with particles in one scene. Open **Explosion** to see how its flash, its sparks and its smoke go together. **Order** says which one is on top.

If an object is removed, its particles fly on to the end of their life. So the trail of a bullet stays when the bullet hits something.

Particles are only there to be seen. They touch nothing, and stand still while the game is [paused](code.md#pause), apart from those in an [overlay](interface.md).

## Trails and lines

A **Trail** draws a smooth ribbon behind whatever has it. Add it to a bullet, and give it a **Life** of 0.1 for a short streak or 0.5 for a long one. For a sword, put an empty object with a trail at its tip. With a **Color** and an **End color** of its own, it looks like fire, ice or light.

A **Line** goes through points that you [draw in the scene](editor.md#lines), or from its object to another one, if you choose that under **To**. A rope between two boats needs nothing else: the line follows both of them.

[Trail](objects.md#trail) and [Line](objects.md#line) in the list of components explain every value.

## Layers with depth

Mountains that go by slowly and clouds that go by even slower make a world look deep. Each of them is a layer:

1. Press **Ctrl Shift N** for an empty object, and call it `Mountains`.
2. Put a sprite of mountains inside of it, and give the sprite a low **Order**, such as -10, so that it is behind everything else.
3. Press **Add** and choose **Backdrop** for `Mountains`. Its **Scroll** says how fast the layer goes by: 0.5 for mountains, 0.2 for something far away, 0 for a sky that never moves, and 1.3 for leaves right in front of the camera.
4. If the picture fits to itself at its left and right edge, set the first number of **Repeat** to its width. Then the layer never ends, however far the camera goes.

**Drift** lets a layer move by itself, such as clouds or fog. With a **Repeat**, it goes on forever.

The scene in the editor shows every layer at its own place. In the game, it is there while the camera is in the same place, and goes by at its own speed from then on. So put the layer where the camera starts.

## Light

A **Shape**, a **Sprite**, a **Text**, a **Line**, a **Trail** and **Particles** have a value called **Glow**. At 0, the thing covers what is behind it. At 1, its color is added to what is behind it, so that many of them together get brighter, up to white. It also shines on what is around it. How strongly it does that is the **Bloom** of the camera, and with 0 there is none.

- Light looks best on a dark background. On a white one, nothing can get brighter.
- What does not glow covers the light of what is behind it.
- A glowing object is not a lamp. It does not make other things visible in the dark.

## Move, turn and fade

A **Tween** changes its object, and everything inside of it, for some seconds. It works in the world and in menus.

| What you want | How |
|---|---|
| Floats up and down | **Plays** BackAndForth, **Move by** 0, 0.3 |
| Turns all the time | **Plays** Loop, **Turn by** 360, **Ease** Linear |
| Pops up when it appears | **Plays** Backwards, **Grow to** 0, 0, **Ease** Back |
| Slides into a menu | **Plays** Backwards, **Move by** -20, 0. The outermost object takes the whole menu along. |
| Fades away and is gone | **Opacity** 0 and **Removes** |
| Flashes when it is hit | Let a [rule](#from-a-rule) add the tween |

**Once** goes from how the object is to the values of the tween. **Backwards** goes from those values to how the object is, so that you draw the scene as it looks in the end.

A rule can move and turn the object at the same time, and give its **Scale** a new value. A **Stack** or a **Pin** still puts it in its place. The tween comes on top of all that.

An object has one tween. For two movements at once, such as something that turns quickly and floats slowly, put it inside of an empty object, and give each of them a tween.

The scene in the editor shows everything at rest. Start the game to see it move.

## A change of level of your own

The outermost object of such a scene has an **Overlay**, which keeps it on the screen, and a **Transition**, which says how long it takes. Everything inside of it is up to you.

1. Press **Add effect** and choose **Fade**. Under **Files**, press the right mouse button on `parts/fade`, choose **Duplicate**, and open the copy.
2. Change **Darkness**: give it another color, or a picture instead of the shape. Add other things, such as a text or a turning wheel.
3. Draw everything as it looks **while the screen is covered**. A tween with **Plays** on **Backwards** says how it gets there: from an **Opacity** of 0, or from a place outside of the screen, as in **Wipe**. That one also has a **Pin**, so that it begins at the edge of every screen.
4. Give the tweens as many **Seconds** as the transition has under **Closes**. When the screen opens again, they all run back by themselves.

The game stands still meanwhile if the overlay has **Pauses** on, as the ready-made ones do.

## From a rule

This lets dust fly while the basket moves, if it has particles:

```rust
pub fn dust(world: &mut World) {
    let is_moving = world.keys.direction() != Vec2::ZERO;
    for id in world.basket.ids() {
        if let Some(particles) = world.particles.get_mut(id) {
            particles.on = is_moving;
        }
    }
}
```

And this makes a small burst without a scene:

```rust
pub fn puff(world: &mut World, position: Vec2) {
    let (rate, burst, soft) = (Fx::ZERO, 12, Fx::ONE);
    let puff = world.objects.add("Puff");
    world.place.set(puff, Place::at(position));
    world.particles.set(puff, Particles { rate, burst, soft, ..Particles::default() });
    // It goes when the last particle is gone.
    world.lifetime.set(puff, Lifetime::of(Fx::ZERO));
}
```

This lets something flash and jump up in size when it is hit:

```rust
pub fn hit(world: &mut World, id: EntityId) {
    if let Some(tween) = world.tween.get_mut(id) {
        tween.start_over();
        return;
    }
    let (plays, color, grow_to) = (Plays::Backwards, Color::WHITE, vec2!(1.3, 1.3));
    world.tween.set(id, Tween { plays, color, grow_to, seconds: fx!(0.15), ..Tween::default() });
}
```

`start_over` puts the object back to how it was first. A new tween begins from how the object is now, so with one for each hit, the object would get larger and larger.

| Code | What it does |
|---|---|
| `world.add_scene("parts/sparks", position)` | Adds an effect that is a scene |
| `world.particles[id].on = false` | No new ones come. Those that are there fly on. |
| `world.particles[id].throw(10)` | Throws 10 at once, on top of the others |
| `world.particles[id].count()` | How many are there |
| `world.particles[id].is_over()` | Whether the last one is gone, and no more come by themselves |
| `world.tween[id].start_over()` | Plays a tween again from the beginning. What it has done so far is undone. |
| `world.tween[id].is_over()` | Whether it has come to its end |
| `world.tween.set(id, Tween { … })` | Begins another movement from where the object is now |
| `Ease::Bounce.at(part)` | The same curves for your own rules. Both numbers go from 0 to 1. |
| `world.open_level_with("cave", "parts/fade")` | Changes the level behind a transition, and returns its outermost object |
| `world.transition[id].covered()` | How much of the screen is covered, from 0 to 1 |

If a transition is still closing, `open_level_with` lets that one open the new level. The last call counts, also if it is `open_level`.

## If something does not work

| What happens | Why |
|---|---|
| Nothing is there | The object has no **Place**, **On** is off, or something with a higher **Order** covers it |
| They fly to the side | They fly to where the object points. Turn it. |
| Nothing shines | The **Bloom** of the camera is 0, or the background is too bright |
| All of them vanish at once | **Follows** is on, so they go together with their object |
| An effect is never removed | It has no **Lifetime**, or something in it goes on: a **Rate** above 0 needs a number for **Seconds** |
| A tween hardly moves or turns something | A rule sets its **Position** or **Angle** in every tick. Put the tween on an object inside of it, such as its picture. |
| Something gets larger and larger | A rule changes its **Scale** a little in every tick, such as `scale * fx!(1.01)`, while a tween has made it larger. Put the tween on an object inside of it. |
| Something gets larger with every hit | A rule sets a new tween each time. Use `start_over`, as [above](#from-a-rule). |
| The game gets slow | Too many particles. There are about as many as **Rate** times **Life**. The engine sets no limit, and one particle needs 32 bytes of memory. While you edit a scene, it shows at most about 100,000 of each object. The game has all of them. |
