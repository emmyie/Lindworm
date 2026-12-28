# Keys and controllers

Rules do not ask for a key. They ask whether the player jumps, and a page in the editor says which keys do that. You can then change the keys at any time, add a controller, or let the player choose, and the code stays the same.

![The page Input, with the actions of the example game next to it](../images/input.png)

Open the page **Input** at the top, or press **F8**.

## Make an action

**Add button** makes something that is pressed or held, such as jumping. Type its name, then press **Add key** and choose **Press a key or button**. The next thing you press is added: a key, a mouse button, or a button of a controller. An action can have as many as you like.

**Add direction** makes a way to go or to look, such as walking. It starts with W, A, S and D, the arrow keys and the left stick. For other keys, press the four for up, left, down and right one after the other, or push a stick.

**Add key** also has keys for a second person at the same keyboard, for games with [several players](players.md#two-at-the-same-keyboard).

Each side of Shift, Ctrl and Alt is a key of its own, such as `LeftShift` and `RightShift`, so that two people have one each. `Shift`, `Control` and `Alt` take either side. A key that you or a player presses on the page is kept with its side.

A game can have 128 buttons and 8 directions.

While you hold a key, the page shows what it does. If you play the game from this page, it runs next to it.

## Ask for it in a rule

The button with the two sheets copies the line for the action.

```rust
pub fn walk_and_jump(world: &mut World) {
    let way = world.keys.direction_of("move");
    let is_running = world.keys.held("run");
    for (_, body) in world.body.iter_mut() {
        body.velocity.x = way.x * if is_running { fx!(10) } else { fx!(5) };
        if world.keys.pressed("jump") {
            body.velocity.y = fx!(8);
        }
    }
}
```

| Code | What it says |
|---|---|
| `world.keys.held("run")` | Whether it is held |
| `world.keys.pressed("jump")` | Whether it was pressed in this tick |
| `world.keys.released("jump")` | Whether it was let go in this tick |
| `world.keys.direction_of("move")` | Where it points. The length is 0 if nobody touches it, and 1 at most. With a stick, it can be anything between, for walking slowly. |
| `world.keys.has_mouse_moved()` | Whether the mouse was moved in this tick, for games that can be aimed with the mouse or with a stick |

If you rename an action on the page, all texts follow, and so does your code where it names the action in `keys.pressed` and the like, in `act`, or in a list that a `let` keeps for `act`. A message tells where else your code still has the old name as a text, so that you can look at those places. If your code asks for one that does not exist, **Problems** says so. A game that still does it stops there, and lists the actions that there are.

## Show the key in a text

Write the name of an action in braces, such as `Press {jump}`. The game shows the key for it. A player who used the controller last sees the button of the controller. In a text that two players share, `{jump 2}` shows the key of player 2, and before anybody is player 2, the second keys of the keyboard.

A picture can take the place of the name of a key. Save it as `pictures/keys/`, the name of the key as in `input.actions`, and `.png`: `pictures/keys/Space.png`, `pictures/keys/MouseLeft.png` or `pictures/keys/PadA.png`. It is as high as a capital letter. Keys without a picture keep their names.

## Let the player choose other keys

```rust
pub fn change_keys(world: &mut World) {
    if world.keys.pressed("change_jump") {
        world.keys.ask_for_key("jump");
    }
}
```

The next key or button that the player presses is the new one for `jump`. Until then, a text with `{jump}` says `(press a key)`, and the game gets no other keys. Escape leaves everything as it was. A new key replaces those on the keyboard and the mouse, and a new button of a controller replaces the ones there. Keys for a second person stay, except for one that the player now uses: it belongs to them until `use_first_keys`.

A [button in a menu](interface.md#settings-without-code) can do this without a rule.

An exported game remembers the choice. `world.keys.use_first_keys()` brings back the keys that the game came with.

In the editor, a choice lasts until you play the next time. The page never changes by it.

## A crosshair instead of the arrow

In a game that is aimed with the mouse, the arrow is in the way, and it can leave the window by accident. With one line, the game gets the mouse for itself:

```rust
pub fn show_pointer(world: &mut World) {
    // Menus need the arrow again.
    let is_menu = world.is_paused();
    world.keys.show_pointer(if is_menu { Pointer::Arrow } else { Pointer::Crosshair });
}
```

| Pointer | What the player sees |
|---|---|
| `Pointer::Arrow` | The arrow that every program has. Every game starts with it. |
| `Pointer::Crosshair` | A white crosshair that stays inside of the window. The player can [choose](code.md#let-the-player-choose-settings) how fast it is. |
| `Pointer::Hidden` | Nothing, but it moves in the same way. Put an object of your own at `world.mouse()`. |

It stays like this until a rule chooses something else. `world.mouse()` works the same with all of them. A system that shows the pointer has to run [while the game is paused](code.md#pause) too, or a menu never gets the arrow.

In the editor, **F6** freezes the game and gives you the arrow back at any time. In a browser, the crosshair can leave the game, and is as fast as the arrow.

## Controllers

On Linux and in browsers, most controllers work. On Windows, those for Xbox do, and others that pretend to be one. The buttons have the names of those for Xbox. If more than one is connected, all of them do the same, until your game lets [several players](players.md) join.

A browser only finds a controller after a button on it was pressed.

If the page says that no controller is connected although there is one, look at whether your system knows it. On Linux, you need the right to read it, which most systems give to whoever sits in front of the computer.

### Let the controller shake

```rust
pub fn feel(world: &mut World) {
    if world.keys.pressed("jump") {
        // Half as strong as it can, for a fifth of a second.
        world.rumble(fx!(0.5), fx!(0.2));
    }
}
```

This does nothing for a player who uses the keyboard. If several shakes come together, the strongest one counts. Most controllers have two motors: `world.keys.rumble(strong, weak, seconds)` turns them separately, the strong one for a thud, and the weak one for a buzz. With [several players](players.md), `world.keys.rumble_for(2, [strong, weak], seconds)` shakes only the controller of player 2.

Not everybody likes it, so let players turn it off: a [slider](objects.md#slider) that **Sets** `Rumble` does that without a rule.

If yours stays still, open the page **Input**. At the top, it says **cannot shake** after the name of a controller for which the system does not offer it. Many controllers have several modes, and only shake in the one for Xbox, often called XInput. Their instructions say which buttons change the mode. In a browser, not every controller shakes.

## Letters and the wheel

For a name that the player writes, use an [entry](interface.md#write-a-name). It also works with a controller. The wheel scrolls [lists](interface.md#put-things-in-their-place) by itself. For anything else, such as a zoom, `world.keys.wheel()` says how many steps it turned in this tick. Up is positive.

## Runs and other keys

A [run](playing.md) keeps what the player did, and not which key it was. It stays the same if you change the keys, rename an action, or add one.

Rules can also ask for a key itself, as in `world.keys.held(Button::Shift)`. This is quick to write, but it only works with some keys, and nobody can change them.
