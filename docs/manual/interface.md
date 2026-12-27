# Menus and other interfaces

A menu, a health bar and a line to write a name are made of objects and components, like everything else in a game. You put them together in the scene, and the engine does the rest: they work with the mouse, the keyboard and a controller, and fit every window.

## Your first menu

This makes a menu that pauses a game. It works in any project, such as that of [your first game](first-game.md).

### 1. Make a scene for it

Press **+** above the files, choose **New scene**, and name it `menu`.

### 2. Add a panel with buttons

1. Press **Ctrl Shift I** and choose **Panel**. It is a box that gets as large as everything inside of it.
2. Press **Ctrl Shift I** again and choose **Button**. The button goes into the panel, because that is selected.
3. In the inspector, under **Button**, type `Go on` as the **Label**, and choose **Close** for **Does**.
4. Add another button. Give it the label `Quit`, and choose **Quit** for **Does**.

The white frame shows the screen of the player. Everything in this scene stays on the screen, no matter where the camera is.

![The menu in the editor, with the frame of the screen around it](../images/interface.png)

### 3. Let it pause the game

Select the outermost object, **Menu**, in the list on the left. It has the component **Overlay** now, which keeps it on the screen. Switch on **Pauses** there.

### 4. Open it with a key

1. Press **F8** for the page **Input**. The three actions that begin with `menu_` came with the first part, and move through every menu. Press **Add button**, name it `pause`, and add the key **Escape**.
2. Press **+** above the files, choose **New Rust file**, and name it `pausing`. Replace what is in it:

```rust
use lindworm::prelude::*;

use crate::World;

pub fn update(world: &mut World) {
    if world.keys.pressed("pause") {
        world.add_scene("menu", Vec2::ZERO);
    }
}
```

3. Open `main.rs` and add the line `pausing::update,` to the list under `systems`.

Press **Ctrl S**, then **F5**. Escape opens the menu, the arrow keys go up and down, and Enter presses a button. The mouse works too. Escape or **Go on** closes it, and the game goes on.

No rule closes the menu or ends the pause. Buttons do the common things by themselves, and the overlay ends the pause that it began.

## The parts

**Ctrl Shift I** adds one of these to whatever is selected. If nothing is, it goes into the overlay of the scene, and if there is none, it makes one.

| Part | What it is for |
|---|---|
| **Button** | Does something when it is pressed |
| **Switch** | Off or on |
| **Choice** | One of several words |
| **Slider** | A number, such as how loud the music is |
| **Entry** | A line to write, such as a name |
| **Bar** | How much there is of something, such as health |
| **List** | Puts what is inside below or next to each other |
| **Panel** | The same with a box around it |
| **Tabs** | Buttons that show one of several pages. While it is selected, new parts go on the page that is shown. |
| **Overlay** | Keeps everything inside of it on the screen |

**Change how they look.** The first button makes the scene `parts/button`, and every button is a copy of it. Open that scene and change its color, font or size, and all buttons change. One button can also have values of its own, such as another color. It is the same with the others.

For a panel or a button made of a picture, use a **Sprite** instead of the shape. [Edge](editor.md#pictures), on the page of the picture, keeps its corners as they are when it is stretched.

[Overlay](objects.md#overlay) and the components after it explain every value.

## Put things in their place

**Below each other.** What is in a list or a panel has no position of its own. Drag it up or down to change the order, or use the arrow keys. **Columns** makes rows and grids: 3 puts three next to each other, and 0 puts all of them in one line.

**At an edge.** Add the component **Pin** to something that belongs to a corner, such as hearts at the top left, and choose the corner under **To**. Dragging it changes how far it is away from there. A list can be pinned too, with everything in it.

**In every window.** The button at the top right of the scene says `16 : 9`. Press it, or **W**, to see the scene in a wide window and in a narrow one, such as on a phone. Whatever fits into 16 : 9 fits into every window, because the others show more at the sides, or more above and below. **Problems** says so if a button leaves the screen. If your game has [other languages](translations.md), look at each of them too, because many need more space.

**A long list.** Give the list a number under **Shows**, and only that much of it can be seen. The rest scrolls with the wheel, and with the keys. To show how far it is scrolled, draw a flat box with a small one inside of it next to the list, and choose the small one as the **Thumb**.

**Pages.** Select one of the pages of the tabs in the list of objects, and the scene shows it. What you add then goes onto that page.

## React to a button

What a button does by itself is under [Does](objects.md#button). For everything else, a rule asks which one is pressed. The name is that of the object:

```rust
pub fn shop(world: &mut World) {
    match world.pressed_button() {
        Some("Buy") => world.log.write("Bought a sword"),
        Some("Sell") => world.log.write("Sold a sword"),
        _ => {}
    }
}
```

An overlay that pauses the game also pauses this rule. List it under [`always`](code.md#pause) in `main.rs` if it is for such a menu.

| Code | What it says |
|---|---|
| `world.pressed_button()` | The name of the button that is pressed in this tick, or `None` |
| `world.button[id].is_pressed` | The same for one button |
| `world.slider[id].is_changed` | Whether the player moved it in this tick. The number is in `value`. |
| `world.picker[id].is_changed` | Whether the player chose something else. `word()` is what is chosen, and `picked` its number. |
| `world.entry[id].is_done` | Whether the player has just written something. It is in `text`. |
| `world.keys.is_writing()` | Whether the player writes right now |

A rule can also change all of it: `world.button[id].off = true` makes a button dim, and `world.picker[id].picked = 2` chooses something.

## Show health

Add a **Bar** and call it `Health`. A rule only has to say how much there is, and the bar glides there:

```rust
pub fn show_health(world: &mut World) {
    let caught = world.score.iter().map(|(_, score)| score.points).sum();
    if let Some(health) = world.objects.find("Health") {
        world.bar[health].most = fx!(10);
        world.bar[health].value = Fx::int(caught);
    }
}
```

The lighter part behind it follows more slowly, so that the player sees how much was lost. For a bar over an enemy, select the enemy before you add it.

## Settings without code

Sliders, switches and choices can change a [setting](code.md#let-the-player-choose-settings) by themselves. Choose it under **Sets**:

- For music, add a slider with **Sets** on **Volume** and the **Name** `music`.
- For the full screen, add a switch with **Sets** on **FullScreen**.
- For a cap, add a choice with **Sets** on **FpsCap**, the **Choices** `Off, 30, 60, 120`, and the **Numbers** `0, 30, 60, 120`.
- For the language, add a choice with **Sets** on **Language**. It lists [all languages of your game](translations.md) by itself.
- For something that only your game has, choose **Own** and a name. Your rules read it with `world.settings.get("aim_help")`.

They show what is chosen now, and an exported game remembers it.

**Other keys.** A button with **Does** on **ChangeKey** and the name of an action under **Action** asks the player for another key. The text under **Value text** shows which one it is now.

## Write a name

An **Entry** needs no rule to write into it. Enter or a click begins, and Enter ends it. For players with a controller, it opens a keyboard on the screen, which came with it as the scene `parts/keyboard`. Change its letters there as you like: every button on it has **Does** on **Type** and writes its label.

```rust
pub fn keep_name(world: &mut World) {
    for id in world.entry.ids() {
        if world.entry[id].is_done {
            let name = world.entry[id].text.clone();
            world.saved.set("name", name);
        }
    }
}
```

While the player writes, `world.keys` says that nothing is pressed, so that no letter makes anybody jump.

## More than one

A button with **Does** on **Open** adds another scene on top, such as the settings over the pause. What was opened last lies on top, unless another overlay has a higher **Layer**. Only the highest one with something to choose reacts to the player. The others wait until it is closed. With [several players](players.md#4-give-everybody-a-menu), each can have a menu of their own.

What is always there, such as hearts, is an overlay as well. Put it into the main scene or a level. Without a button in it, it never takes the keys.

## Fade to a level

A button with **Does** on **OpenLevel** can cover the screen while the level changes: press **Add effect**, choose **Fade**, **Circle** or **Wipe**, and choose that scene under **Through** of the button.

To let something in a menu move, grow or fade, add a [Tween](effects.md#move-turn-and-fade). Something with a **Pin**, or in a list, stays where that puts it, so give the tween to an object inside of it.

## The keys

| Action | What it does | At first |
|---|---|---|
| `menu_move` | Goes from one to the next, and changes sliders and choices | Arrow keys, W A S D, the left stick and the pad |
| `menu_press` | Presses | Enter, Space, A on a controller |
| `menu_back` | Closes | Escape, B on a controller |
| `menu_last_page`, `menu_next_page` | Turn to the page of tabs before or after | LB and RB on a controller |

They are ordinary [actions](input.md), which you can change on the page **Input**. Without them, only the arrow keys, Enter, Space and Escape work, and pages do not turn by themselves. A game gets the last two when you add **Tabs**. They go from tab to tab in the order in which the tabs are read (a tab is a button outside of the pages that does **Show page**), and leave out those that cannot be clicked: hidden ones, and those that are **Off**.

## Let a bot press buttons

`world.click("Play")` is what a player does to click on something. In one tick the mouse goes down, and in the next up again, which presses it:

```rust
pub fn start(world: &World) -> Pad {
    world.click("Play").unwrap_or_default()
}
```

It is `None` if there is nothing with this name to press now. [Bots](code.md#bots) and [tests](code.md#tests) can use it.

## If something does not work

| What happens | Why |
|---|---|
| A button cannot be chosen | It is not inside of an object with an **Overlay**, it is **off**, or another overlay lies over it |
| The mouse does not find it | It has neither a shape nor a sprite |
| My rule never notices the button | The overlay pauses the game. List the rule under `always`. |
| A text in a list lies over others | Give it a **Width**. Rules do not know how wide letters are. |
| It cannot be seen in the game | The scene of a menu has to be added, by a button with **Open** or by `world.add_scene` |
