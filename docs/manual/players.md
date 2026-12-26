# Several players

Two or more people can play at the same computer: each with a controller, one of them at the keyboard, or two at the same keyboard. Lindworm finds out who plays with what. Your rules only ask what player 1 does, and player 2.

![A small game for four. Each player has a quarter of the window, and a map lies in the middle](../images/players.png)

This page goes from a game for one to a game for four, with a part of the window for each of them. You can stop after any step.

## 1. Make a character for each player

Make a scene `hero` with one object: a **Shape**, and a component `hero` of your own that says who plays it. [Writing code](code.md) shows how to add a component. This is all of `src/hero.rs`:

```rust
use lindworm::prelude::*;

use crate::World;

#[derive(Component)]
pub struct Hero {
    /// Who plays it. The first player has the number 1.
    #[default(1)]
    #[range(1..=4)]
    pub player: i32,
}

pub fn walk(world: &mut World) {
    for (id, hero) in world.hero.iter() {
        let way = world.keys.of(hero.player).direction_of("move");
        world.place[id].position += way * fx!(6) * STEP;
    }
}
```

`world.keys.of(2)` has everything that `world.keys` has, but only for what player 2 does. `world.keys` itself is anybody, so rules for one player go on working as they are.

## 2. Let others join

At the start of a game, only one person can play, and everything that is plugged in works for them. This rule lets three more join, and gives everybody a character:

```rust
pub fn heroes(world: &mut World) {
    world.keys.join_up_to(4);
    for player in world.keys.players() {
        if !world.hero.iter().any(|(_, hero)| hero.player == player) {
            let place = Vec2::new(Fx::int(player * 2), Fx::ZERO);
            let hero = world.add_scene("hero", place);
            world.hero[hero].player = player;
        }
    }
    for id in world.hero.ids() {
        if !world.keys.is_here(world.hero[id].player) {
            world.objects.remove(id);
        }
    }
}
```

List both rules in `main.rs`, and press **F5**. You are player 1, with whatever you used last. Now press a button on a controller: it is player 2. Another controller is player 3, and so on. If you began with the controller, a key on the keyboard joins as well.

`world.keys.join_up_to` says how many can play. With the number of those who are there, nobody else can join, for example while a round runs. With a lower number, those with a higher one leave.

| Code | What it says or does |
|---|---|
| `world.keys.join_up_to(4)` | How many can play from now on |
| `world.keys.places()` | The same number again |
| `world.keys.players()` | The numbers of all who are there, such as 1 and 3 |
| `world.keys.joined()` | Those who joined in this tick, to greet them |
| `world.keys.is_here(2)` | Whether somebody is player 2 |
| `world.keys.of(2)` | What player 2 does. Nobody presses anything if there is no such player. |
| `world.keys.send_away(2)` | Player 2 leaves, and the place is free again |
| `world.keys.is_lost(2)` | Whether their controller [was unplugged](#a-controller-is-unplugged) |
| `world.keys.rumble_for(2, [strong, weak], seconds)` | Shakes only the controller of player 2 |
| `world.mouse_of(1)` | Where the mouse points for this player |
| `world.pressed_button_of(2)` | The name of the button in a menu that player 2 pressed |

With the number 0, `of` means anybody.

## 3. Share the window

With a single [camera](objects.md#camera), everybody sees the same. For a part of the window for each player, add an object with a **Camera** for each of them, and choose 1, 2, 3 and 4 as **Player**.

Only the cameras of those who are there count. Alone, player 1 has the whole window. When player 2 comes, both have a half, side by side, and with three or four, each has a quarter. In a window that is higher than wide, they are on top of each other.

A rule tells each camera whom to follow:

```rust
pub fn look_at_heroes(world: &mut World) {
    for (_, camera) in world.camera.iter_mut() {
        let own = world.hero.iter().find(|(_, hero)| hero.player == camera.player);
        camera.follow = own.map(|(id, _)| id);
    }
}
```

What is inside of a camera, such as points or hearts, is only seen in the part of that camera. A sound from a place is as loud as for whoever is closest to it.

### A map in a corner

A camera can also have a small part of the window, over all others. Add one, and give it a large **Height**, `0.25, 0.25` as **Part**, **TopRight** as **Side**, and `0.02, 0.02` as **Away**. It shows a quarter of the window in the corner at the top right, a little away from the edges. With a **Player**, it lies in the corner of that player's part, and only while they are there.

## 4. Give everybody a menu

The [overlay](objects.md#overlay) of a menu has a **Player** as well. It then lies in the part of this player, and only they move through it and press its buttons. So each player can choose a character or look into a bag, at the same time as the others.

With 0, an overlay lies over the whole window, and everybody can use it. While something can be chosen in it, the menus of single players wait.

The code tells who pressed a button:

```rust
pub fn choose_heroes(world: &mut World) {
    for player in world.keys.players() {
        if world.pressed_button_of(player) == Some("Ready") {
            world.log.write(format!("Player {player} is ready"));
        }
    }
}
```

## Two at the same keyboard

Open the page **Input** with **F8**. **Add key** at an action also has **Press a key for a second person**, and for a direction **Arrow keys for a second person**. Those keys belong to somebody else as soon as more than one can play: the first of them that is pressed lets that person join.

If W A S D and the arrow keys both move the character now, take the arrow keys away and add them again for the second person. Whoever plays alone can use both, as before.

The mouse belongs to the player with the first keys. Rules that ask for a key itself, such as `Button::Shift`, cannot tell two people at one keyboard apart, so give actions to everything they do.

## A controller is unplugged

Its player stays in the game and holds nothing. As soon as somebody presses a button on it again, or on another one that nobody plays with, that is this player. The game can wait meanwhile:

```rust
pub fn wait_for_controllers(world: &mut World) {
    let is_lost = world.keys.players().into_iter().any(|player| world.keys.is_lost(player));
    if is_lost && !world.is_paused() {
        world.pause();
    } else if !is_lost && world.is_paused() {
        world.resume();
    }
}
```

This belongs under [`always`](code.md#pause), or the pause never ends. If your game has other pauses, keep in a component which one this is.

On Windows, Lindworm knows up to four controllers.

## Bots, tests and AIs

A [bot](code.md#bots) can play everybody. It returns `Pads` then, with a `Pad` for each player:

```rust
/// All of them walk to the middle.
pub fn all_together(world: &World) -> Option<Pads> {
    let to_the_middle = |player: i32| {
        let hero = world.hero.iter().find(|(_, hero)| hero.player == player);
        let way = hero.map_or(Vec2::ZERO, |(id, _)| Vec2::ZERO - world.place[id].position);
        world.act(&[], &[("move", way)], Vec2::ZERO)
    };
    Some(Pads::of_players((1..=2).map(to_the_middle)))
}
```

Player 2 joins with the first tick in which a bot has a pad for them, and leaves with one in which it does not. The bot `random` plays everybody who can join, up to eight of them.

In a [test](code.md#tests), `sim.step(&Pads::of_players([one, two]))` plays a tick with two players. An [AI](ai.md) says what the others do with `others` in its tool `play`.

A [run](playing.md) keeps what each player did, and not with what. You can look back at it without any controller.

## If something does not work

| What happens | Why |
|---|---|
| Nobody can join | No rule calls `join_up_to`, or not with a number above 1 |
| Somebody joins, and nothing appears | A rule has to add their character |
| A controller moves player 1 and not player 2 | The rule asks `world.keys` and not `world.keys.of(…)`. Or only one person can play, and then everything is for player 1. |
| Player 2 sees nothing | Others have a camera with their number, and player 2 does not |
| The same key moves both | It is not for the second person. Look at the page **Input**. |
