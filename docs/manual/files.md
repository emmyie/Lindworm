# Project files

A project is a normal folder with a normal Rust package. Everything in it apart from pictures, sounds and fonts is text, so you can read it, compare it, and keep it in Git.

| File | What it is |
|---|---|
| `scenes/*.scene` | The scenes, one in each file. `main.scene` is the one that every game starts with. |
| `pictures/` | PNG files for [sprites](objects.md#sprite). They become part of exported games. |
| `pictures/keys/` | Pictures for the [keys in texts](input.md#show-the-key-in-a-text), if your game has some |
| `sounds/` | WAV and OGG files for [sounds and music](sound.md). They become part of exported games too. |
| `fonts/` | TTF and OTF files for [texts](editor.md#fonts). They become part of exported games too. |
| `animations/` | How each picture is cut into frames, the names of its animations, and which of its frames are [solid tiles](editor.md#solid-tiles) or belong to a [kind](editor.md#kinds-of-tiles). The editor writes these files, one for each picture that needs it. |
| `imports/*.import` | What a [map of Tiled or LDtk](editor.md#maps-from-tiled-and-ldtk) said when it was last read, so that reading it again keeps your changes. The editor writes these files. |
| `tables/*.table` | The rows of your [tables of data](tables.md), one file for each table |
| `languages/*.language` | What the game says in [other languages](translations.md), one file for each |
| `input.actions` | What the player can do, and [the keys for it](input.md). There is none if the game has no actions. |
| `game.settings` | The [settings of the game](#gamesettings), such as its title. There is none if everything is as usual. |
| `runs/*.run` | [Runs that tests repeat](#runs-that-tests-repeat). Click one to watch it. |
| `src/main.rs` | The list of all components and systems |
| `src/*.rs` | Your code |
| `Cargo.toml` | The name of the game, and the libraries it uses |
| `Cargo.lock` | The exact versions of those libraries |
| `exports/` | Exported games. Git leaves them out. |
| `.lindworm/` | What the editor keeps for itself: built programs, saved runs, which objects are hidden or locked, and work that is not saved yet. Git leaves it out. If you delete it, everything but the built programs is lost, so never do that while the editor is open. |
| `target/` | Built files. Git leaves them out, and you can delete them while the editor is closed. |

## main.rs

The editor adds and removes your components here. You only have to change it to add or sort systems, or to add [bots](code.md#bots) and [checks](code.md#checks):

```
mod basket;

lindworm::project! {
    components {
        basket: basket::Basket,
    }
    // They run one after the other, 60 times per second.
    systems {
        basket::update,
        lindworm::physics,
    }
}

fn main() -> std::io::Result<()> {
    lindworm::run!(World, "../scenes/main.scene")
}
```

`basket: basket::Basket` makes the table `world.basket`. The last line starts the game with the main scene. All scenes become part of an exported game.

## Scenes

The name of a scene is the path of its file below `scenes`, without `.scene`, such as `levels/cave`.

```
lindworm-scene 1

object 3fa91c02 Lantern
  place
    position 3 0.5
  shape
    color ffd766

object 00c4e871 Glow
  in 3fa91c02
  place

object 9b1e0c44 Way out
  from portal
  place
    position -5 -1
```

- Every object has a number that never changes, and a name.
- `in` names the object that it is inside of. If there is no such object, or if the object would be inside of itself, the game reports it and puts the object on the outside.
- `from` makes the object a copy of another scene, here `scenes/portal.scene`. It only lists the values that are its own.
- Below that are the components, with the values that differ from their defaults.
- The points of a [free form](editor.md#free-forms) are pairs of x and y with commas between them, such as `points 0 0, 4 0, 4 2.5`. They are counted from the place of the object.
- A [map](objects.md#tiles) has one line for each row of cells, from top to bottom. It begins with the column and the row of its first cell, and then come the numbers of the tiles. `7*4` stands for four times the same, `.` for an empty cell, `7f` for a mirrored tile, and `7t1` for one that is turned by a quarter, or by a sixth in a map of hexagons.

Only one person at a time should change a scene, but if two did, Git can often merge it. If another program changes, adds or removes a scene file while the editor has the project open, the editor shows that at once, and **Undo** takes it back. Only for a scene that you also changed and did not save, it asks which version to keep when you save.

## Tables

```
lindworm-table 1

row bow
  damage 12
  price 30

row long bow
  as bow
  damage 16
```

Each `row` has a name, and below it are the values that differ from the default. `as` names the row that it [builds on](tables.md#rows-that-build-on-others). The name of the file is that of the table in `main.rs`, which lists all of them between the components and the systems:

```
tables {
    weapons: weapons::Weapon,
}
```

## Languages

```
lindworm-language 1

text Play
  as Speel

text {points} {points|one=star|other=stars}
  as {points} {points|one=ster|other=sterren}
  check
```

`text` is what the game says in its own language, and `as` is the [translation](translations.md). `check` marks one whose text was changed since. The name of the file is the code of the language, such as `nl` or `pt-BR`.

## input.actions

```
lindworm-actions 1

direction move
  W A S D
  LeftStick

button jump
  Space
  PadA
  second Enter
```

`button` and `direction` start an action. Below it is one line for each key. A direction has a stick, or four keys for up, left, down and right. Keys have the names of their places on a US keyboard, and the names of everything on a controller start with `Pad`. A line that begins with `second` has keys for a [second person](players.md#two-at-the-same-keyboard) at the same keyboard.

## game.settings

What you choose in the [settings](editor.md#settings), on the page **Project**. There is one line for each value that is not the usual one:

```
lindworm-game 1

title Night garden
window 1600 900
smooth_edges false
gravity 0
```

| Setting | Usual | Meaning |
|---|---|---|
| `title` | | The name in the title of the window, on the web page and in the details of a Windows program. Without one, it is made from the name in `Cargo.toml`. |
| `version` | | The version of your game, in any form |
| `icon` | | A file in `pictures`. If it has frames, the first one is the icon. |
| `language` | `en` | The code of the language that you write your game in, for its [translations](translations.md) |
| `window` | 1280 720 | Width and height of the window when the game starts |
| `resizable` | `true` | Whether players can change the size of the window with the mouse |
| `full_screen`, `whole_pixels`, `low_latency` | `false` | Where the [settings of the player](code.md#let-the-player-choose-settings) start |
| `vsync`, `smooth_edges` | `true` | The same |
| `resolution`, `fps_cap`, `background_fps_cap` | 0 | The same |
| `smooth_pictures` | `false` | Whether pictures are [smooth](editor.md#pictures) that do not say anything else |
| `background` | 14161b | The background of every [camera](objects.md#camera) that has no color of its own |
| `gravity` | 20 | The gravity of every [body](objects.md#body) that has none of its own |
| `sleeping` | `true` | Whether [bodies that lie still sleep](physics.md#sleeping), which saves a lot of time. Without it none does, whatever its own **Sleeps** says. |
| `cores` | 0 | The most cores of the processor that the game uses, or 0 for all of them. A run is the same with any number. |
| `far` | `Runs` | What things do [far from the players](objects.md#far-from-the-players): `Rests`, `RunsSlower` or `Runs`. A new game has `Rests`. |
| `far_every` | 10 | For `RunsSlower`: every so many ticks |
| `far_screens` | 2 | How many screens beyond what a camera shows still count as near |
| `far_objects` | `Stay` | In a level that is loaded in regions: `Stay`, or `Leave`, which puts the objects of far regions away to save memory |
| `load_ticks` | 30 | After how many ticks a region arrives that a level needs. The disk has that long. |
| `way_steps` | 50000 | How much searching for [ways](ways.md#how-quick-it-is) one tick may do, or 0 for no limit |

The background and the gravity are for the objects in your scenes. A rule that adds a body itself chooses its gravity itself, and can ask for this one with `world.game_settings().gravity`.

## Regions of a level

A level with a line `regions 128` under its first line is [loaded in regions](objects.md#large-levels-in-regions) of 128 units. What is always there is in its scene file, and each region with something in it has a file of its own, named after its place counted in regions from the origin, such as `scenes/island.regions/3_-2.region`:

```
lindworm-region 1

map 00000010
  384 -5 0*128

object 00000100 Chest
  place
    position 400 2
```

After `map` comes the [ID](#scenes) of a map of the level, and then the rows of its tiles in this region. The objects are written as in a scene.

## Runs that tests repeat

A [test](code.md#repeat-a-run-in-a-test) can play a run from a file. It has its own copy of the scenes, so it stays the same when you change a level. The rows of long values, such as the cells of a large map, are packed, so that the file of a large level stays small. They stand as letters between a line such as `packed 8456014` and the line `packed end`, and everything else can still be read and changed.

```
lindworm-run 1

seed 7
pressed 0 0 1 9
pressed 60
pressed 3 1

lindworm-scene 1
```

- The seed gives the random numbers.
- Each `pressed` has a number of ticks, and then what was held down during them as up to three hexadecimal numbers. Without any, nothing was held.
- A `pressed 0` with three numbers is for no tick. It names the version of Lindworm that the run was played with, here 0.1.9. Files of older versions do not have it.
- The rest are the scenes as above, with everything else that the run started from: the actions, the pictures that are cut into frames, all other scenes, and what the game had [saved](code.md#save-progress).

If you rename a component or a field, the test tells which value does not fit the code any more. Change its name in this file too.

## Cargo.toml

You can add any Rust library here. Rules should only use libraries that give the same result on every computer, so avoid those that work with `f32`, clocks or random numbers of their own.

The path to `lindworm` leads to the engine on your computer. The editor corrects it if you open the project somewhere else.

## Themes

The button with the palette changes the look of the editor. There are four themes: Graphite, Viper, Ember and Paper.

**Edit the theme**, in the same menu, opens the theme editor at the right side of the window. The whole editor shows every change at once:

- **Background** and **Accent** are the colors that all others follow from. **Contrast**, **Round corners** and **Gaps** change the rest of the look.
- Below them is every single color. One that you have changed has an arrow, which lets it follow the two main colors again.
- The arrow at the top takes back one change after the other.
- The themes that come with the editor stay as they are. If you change one of them, the change goes to a copy, such as **My Graphite**. **Make a copy of the theme** makes one by hand.
- You can rename your own themes. **Delete**, in the menu with the three dots, puts one into the trash.

The theme editor is a [plugin](editor.md#plugins). Each theme of yours is a file, which you can also change with any other program. The editor shows the changes as soon as you save it:

```
base = 1f2430
accent = ffb454
contrast = 1.0
corner = 5
gap = 1
```

Only `base` and `accent` are needed, and all other colors follow from them. `contrast`, `corner` and `gap` are numbers from 0 to 20.

You can also set any single color by its name:

- Surfaces: `window`, `bar`, `panel`, `raised`, `raised_hover`, `field`, `line`
- Text: `text`, `muted`, `faint`
- What you are looking at: `accent` for the scene, `live` for the running game, `past` for a frozen one
- Messages: `good`, `warning`, `bad`
- Code: `code_keyword`, `code_type`, `code_function`, `code_text`, `code_number`, `code_comment`

Themes are in `~/.config/lindworm/themes`, or in `%APPDATA%\lindworm\themes` on Windows. To share one, send the file.
