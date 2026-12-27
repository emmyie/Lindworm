# Architecture

This page explains how the engine and the editor work. To make a game, read [the manual](README.md) instead.

## The idea

Lindworm has two sides. **The rules** decide what happens in a game. **The outside** shows the game, gives it input and records it. The outside may read the state, but only the rules change it.

```
           inputs                       state
outside  ─────────▶  step(state, inputs)  ─────────▶  outside
(keyboard, bot,      (integers only, no              (window, browser,
 recording)           clock, no files)                editor, tests)
```

If the rules depend on nothing but the state and the inputs, then a seed, the scenes and a list of inputs describe a whole run. Most of what makes Lindworm useful follows from that:

- The editor can go back to any moment, and repeat a run with changed code.
- A copy of the state is a complete snapshot.
- Any run works without a window, which suits tests, bots and AI agents.
- Two runs can be compared with one number per tick.

The price is that rules need their own math and random numbers. The [determinism rules](DETERMINISM.md) list the details.

## Crates

| Crate | Job |
|---|---|
| **The rules** | |
| `lindworm-crew` | Shares work between the cores of the computer |
| `lindworm-sim` | Math, random numbers, storage for entities, and state hashes |
| `lindworm-world` | Objects, components, scenes, physics, and the `project!` macro |
| `lindworm-derive` | `#[derive(Component)]` and `#[derive(Choice)]` |
| **Running a game** | |
| `lindworm-run` | Recordings, history, crash reports, determinism checks and random play, without a window |
| `lindworm-draw` | What to draw, as plain data |
| `lindworm-sound` | Reads WAV and OGG files, and mixes them |
| `lindworm-app` | Window or browser, timing, controls, the graphics card and the loudspeakers |
| `lindworm-link` | Connects the editor with a game in another process |
| `lindworm-player` | Draws a world, plays its sounds and reads the keys for it, in the editor and in exported games |
| `lindworm` | The one crate that games use. It hands on what they need from the others. |
| **The editor** | |
| `lindworm-document` | The scenes of a game while they are edited, with undo |
| `lindworm-ui` | Buttons, text fields, code editing and themes |
| `lindworm-plugin` | The one crate that plugins of the editor use |
| `lindworm-editor` | The editor itself: projects, builds, runs, exports and all panels |

Crates only depend on those above them. The one exception is `lindworm-world`, which uses `lindworm-derive`. The rules use no libraries from others. Only `lindworm-derive` does, and it runs while a game is built, not while it is played.

`games/arena` is an ordinary project of the editor. It is a workspace of its own, so it is built and tested the way a game of a user is.

## How a game is put together

### Entities and tables

An object is an entry in a `Pool`, and its `EntityId` is an index with a generation number. When an object is removed, its place is used again with a higher generation, so an old ID never leads to a new object. This also holds after `world.restart()`.

Each component has a `Table`, which is a list with one row per index. Rules change one table while they read another, which is why `World` is a plain struct with public tables and not a hidden database.

### Components

`#[derive(Component)]` makes three things from a struct: default values, a hash of all fields, and a way to read and write every field as text by its name. The last one is all the editor needs. It knows nothing about the types of a game, and learns names, ranges, defaults and comments from the running game.

### The world

`project!` makes `World` from the lists of components and systems. A tick goes like this:

1. Take over the inputs, and clear the log and the debug lines. If a rule asked for a pause in the last tick, it begins now. Then find out what the player chose and pressed in [an interface](#menus-and-other-interfaces). Last, go on with the tweens in the world, so that rules and physics see where everything is in this tick.
2. Run each system in the order of the list, first those under `always`. During a pause, the others are left out, and so are step 4 and the tweens of step 1.
3. After each system, take out the objects it removed, with all their components and everything inside of them.
4. Play the sounds of new objects, remove objects whose lifetime is over, go on with all animations, and move the camera after what it follows.
5. Go on with [effects](#effects): transitions, the tweens in menus and transitions, and particles, in this order. During a pause, particles only do in a menu or a transition.
6. Do what the pressed buttons do by themselves, and put everything in an interface in its place. If a rule, a button or a transition asked for another level or for a restart, do that now. Ticks and random numbers go on.

### Scenes

A scene keeps every value as text, under the name of its component and field. It can therefore be read, changed and saved even if the code of a component is missing. Values that do not fit are reported when the scene is loaded, and never stop the game.

A scene can hold copies of others. Such an object only names the scene and keeps the values that are its own, so that a change of the scene reaches every copy. `load.rs` puts them together: it makes all objects of a scene first, because they can refer to each other, and then fills in their values, for a copy first those of its scene and then its own. In the running game nothing is left of this but two numbers on each object: its ID in the scene that it comes from, and the copy that it belongs to. The editor needs them to find an object again, and the engine to know what goes when the level changes.

The main scene stays for the whole game, and a level is an object in it with everything else inside. All scenes of a game are part of the start of a run, so adding one never reads a file, and a run can still be repeated from its recording alone.

How a picture is cut into frames, and what its animations are called, belongs to the picture and not to a scene. In a project, each picture has a file of its own for this. In memory it is a `Sheet` in the main `Scene`, because the rules need it: they choose the frames. The main scene also holds the others, so a running game and a saved run contain everything in one text.

### Tables of data

A table is a struct with `#[derive(Row)]` and a file in `tables`. Its rows are kept as text like the values of a scene, and are part of the main `Scene` for the same reason as the sheets: a run has to contain everything that it was played with. `World::load` turns them into `Rows`, which rules can only read. They are therefore not part of the state or its hash, and a copy of the world shares them.

A row can build on another one. It only has what it says itself, and `DataTable::inherited` looks up the rest, for the game as well as for the editor.

### Other languages

A game says everything in the language that it is written in, and its rules never see another one. Each translation is a file in `languages` with the words of the game and their translation, and is part of the main `Scene`, like the tables. Only when a picture of a tick is made, `Scene::in_language` looks up what stands in a `Text`. A run is therefore the same in every language, and the choice of the player is one of the settings.

A text with a value keeps its name next to it, as in `{points=12}`. So the picture can find the translation, which may have the values in another order, and choose the form that fits the number in that language. `languages.rs` in the editor collects what can be read: fields that are texts, and what the code gives to `say` and the like. It leaves out what no player sees, such as the label of a ready-made button that every copy changes.

### Actions of the player

`input.actions` lists what the player can do, and the keys for it. In memory it is a part of the main `Scene`, like the sheets, so every run contains the list that it was played with. The outside turns keys, mouse and controllers into actions, and an input only says which of them were done. A run therefore stays the same with other keys. If the list itself changed since a run, `Actions::since` says which action is which, and the inputs are translated before they are repeated.

### Several players

A tick takes a list of `Pad`s, called `Pads`. The first one has everything that belongs to nobody or to everybody: the mouse, the window, typed letters, and devices that no player has. After it comes one for each player who is there. Whoever plays alone has only the first one, so a game for one is the same as before there were others, and so are its hashes and its runs.

Who plays with what is decided outside: `Seats` in `lindworm-player` gives a free device to the next player, and keeps the place of somebody whose controller is unplugged. Rules never learn which device it is. They only say how many may join, and ask `world.keys.of(2)`.

`Cameras` in `view.rs` works out who sees what from the cameras, the players who are there and the shape of the window: a list of `View`s, each with a part of the window. The picture, the mouse, menus and sounds all ask this one place, so a click always lands where the picture is.

### New keys

Rules can ask for a new key, but this only leaves the game as a `Wish`, like the lines of the log. The outside waits for the key, and tells whoever draws the text what to put into `Press {jump}`. The state of a game never has the key in it.

### Settings of the game

`game.settings` has what the maker of a game chooses for all of it, and `GameSettings` reads it. In memory it is a part of the main `Scene` too, so a run also contains it. It is not hashed, because it never changes while the game runs, and everything that rules can notice of it is in the state from the first tick on: `load.rs` gives a new body or camera the values from here before those of its object, and the settings of the player start from `GameSettings::first_settings`. What a player chose is only written down where it differs from that.

### Physics

Physics is a system like any other, and calculates with whole numbers too. In each tick it finds pairs of colliders that are close, and then works out the pushes between them in four small steps. The pushes are a little soft, which keeps piles calm. This is the "soft step" method of [Box2D](https://box2d.org/posts/2024/02/solver2d/). The pushes of the last tick are part of the state, because the next one starts from them.

Several threads work out one tick together (`steps.rs`), and the result is the same with any number of them. For this, no two of them may ever push the same body at the same time. So each pair of colliders gets a color that no other pair with one of its bodies has (`colors.rs`), as in [Box2D](https://box2d.org/posts/2024/08/simd-matters/). A tick is then a list of stages, and each stage is a list of blocks which do not depend on each other: all pairs of one color, or all bodies. Whoever is free takes the next block, and a stage begins when the one before is done. All of this is planned before the threads begin, and nothing in the plan asks how many there are.

The rest of the tick is split up too (`tick.rs`): looking up the colliders, making their parts, finding the boxes that overlap (`sweep.rs`), the tiles, the pairs and the new places. Each of these steps looks at many things that do not depend on each other, so it cuts them into blocks of a fixed size, and puts what comes out together in the order of the blocks. The threads live longer than a tick and `unsafe` is not allowed, so they cannot borrow from the world. The tick takes the tables it needs out of the world (`world.rs`), hands them to a job that owns them, and gets them back. A tick that panics leaves the world without them, so a world must be restored from a snapshot before it is used again. Getting memory anew takes longer than much of the work done with it, so the lists keep theirs for the next tick, and so do the shapes of the tiles.

The numbers of a body that change during a tick are atomic (`live.rs`), because Rust does not know about colors. That costs almost nothing, and works without `unsafe`. The threads belong to `lindworm-crew`. They are made once, and there are as many as the processor has real cores. In a browser there is only one, which goes through the same stages. If two worlds go on at the same time, one of them has all threads, and the other one works alone.

What has no body and still moves, such as a lift with a tween, gets its speed from the physics: `Touches` remembers where every solid thing without a body was, and what is somewhere else now moves there during the four steps. Only what moved is hashed, because all other places are those of the objects.

A platform that only stops what comes from above is decided once in a tick, when the pairs are found: it stops a body whose lowest point was above it at the start of the tick, and otherwise there is no pair at all. For a map, each body has its own answer for each cell. A platform that lets it through counts as empty, so that the tiles next to it are open there.

Most of a level never moves, so physics remembers the colliders that stand still (`still.rs`). In each tick it only looks at those that changed, and at those close to something that moves. The tables note what changes for this. What it remembers is not a part of the state, and a snapshot does not contain it. A tick without it has the same result, which the tests compare.

Bodies that lie still sleep (`sleep.rs`). All that touch each other or hang on each other fall asleep together, after 30 ticks in which none of them moved faster than 1/20 of a unit per second. A sleeping group is one value in the state, with everything that the solver needs to go on: the exact places, the pushes and the hinges. While it sleeps, its colliders stand still like those of a wall, so that they cost nothing either.

Far from all players, things rest (`resting.rs`). Who is far follows from the state: the cameras, what keeps the world awake, and the hysteresis of the tick before. It is looked at again for an eighth of the things in each tick, so that a large world costs little. While the rules of a game run, tables leave resting objects out of their loops (`Table::hide`); engine code that a rule can call asks with `iter_all`. In physics a far body falls asleep at once and keeps its speed. It wakes when it is near again, or when something hits it, and then goes on until it lies still.

A level in regions (`regions/`) has only what is near in the world. Which regions are there follows from the state: they are wanted around what is awake, asked for, and arrive a fixed number of ticks later, so that a slow disk never changes a run. What was changed is kept with the state, and objects can be put away with their values. A `Land` gives the regions: files, a pack, or memory. A generator of the game adds to them (`regions/generate.rs`). It makes a region from the seed, the place and the maps as they were when the level opened, never from the world, so that it can make it again at any time, and it keeps what it made until the region leaves.

Who wakes has to follow from the state alone, because a copy of a world knows nothing about what changed before. So each group has a seal, a hash of everything that keeps it where it is: its bodies and colliders, its hinges with both ends, and the walls and tiles around it. A group wakes when the seal is not right any more. A tick that knows what changed only looks at the seals close to that, and one that does not looks at all of them. Both wake the same groups. A group also wakes when something quick gets to it, in the same tick, which then starts once more with that group awake. Otherwise a bullet would hit a wall first.

`world.near` and `world.on_line` find colliders without physics. They use an index: a box around each collider, in lists that say which boxes are in which part of the world. The tables of places and colliders and the list of objects note what changes, and each question first takes over what changed since the one before. This works although a question only has a shared world, because the index is made of atomic numbers. A call then looks at what the index finds, the way it is now. So the index only saves time, and never decides an answer. It is not a part of the state either.

With `world.think_together`, a rule lets many threads ask at the same time (`think.rs`). The world only is read while they do, so the first question takes over the changes and all later ones search without the lock.

### Maps

A map is one object with one component, `Tiles`, and not an object for each tile. Its cells are kept in chunks of 16 x 16, which copies share until one of them changes. A snapshot of a large map therefore costs almost nothing, and a rule that changes a tile copies one chunk. What is drawn shares the chunks too, so no frame copies them.

What a tile is belongs to its picture: the solid forms and the kinds are in the `Sheet`. `paint` in `tiles/kind.rs` puts tiles into cells and fits those of a kind to their neighbors. The editor, the AI tools and the rules all call this one function.

How the cells lie is a `Grid`, which also belongs to the picture. It alone knows where the middle and the corners of a cell are, which cells are next to it, and which one is at a place, all in whole quarters of a cell. Drawing, painting, physics and rules ask it, and nothing else reckons with hexagons or diamonds. Kinds and solid sides count neighbors in the two steps of the grid, so that the same code works for all of them.

A collider with corners is one or more parts without dents (`Convex`), each with a radius that is 0 for all but circles and capsules. `Points` cuts a free form into such parts when it is made, so the physics never has to. Parts know which of their sides are inside of the form, and never push at those. Boxes, circles and tiles among themselves have shorter ways of their own.

For the physics, each solid tile is a block with few corners. The blocks know which of their sides are covered by the tile next to them, and never push at those. This is what keeps things from getting caught between two tiles, which happens if a floor is made of separate boxes.

### Menus and other interfaces

The parts of a menu are ordinary objects with components from `interface/`. There is no second kind of thing for the screen. So they are drawn, saved, hashed and looked at like everything else, and an AI finds a button in the state and not in a picture.

- **At the start of a tick**, `use_interface` turns keys, mouse and wheel into what is chosen, pressed or moved. Rules run after that, so they notice a press in the same tick.
- **At its end**, `finish_interface` opens and closes scenes, and `settle` puts everything in its place: an `overlay` before the camera, what is in a `stack` in its line, and what has a `pin` at its edge. It does this after the camera has moved, or a menu would shake with it.

Rules do not know how large a text is, so a stack takes its `width`. They do know the shape of the window, because it is a part of the input. A run therefore comes out the same in every window, and shows the menus as they were for the player. A letter that the player types and a turn of the wheel are parts of the input too. While somebody writes, `Keys` holds nothing for rules, so that no letter is also a jump.

If no scene of a game uses these components, their empty tables are left out of the hash. That way, older games keep the hashes that they stored.

What a player does not see yet, such as the lower end of a long list, has a place all the same. `Showing` tells whoever draws it where to cut it off.

### Effects

Particles, tweens and transitions are components too, so an effect is seen in a snapshot, goes back in time, and comes out the same in every run.

**Particles** would make snapshots large if each of them were an object. So `Particles` keeps only what a particle started with: its number, when it came, how long it stays, and where the object was. Where it is now and how it looks follows from its age, and only `picture` works that out. All chance comes from the tick, the object and the number of the particle, and never from the random numbers of the rules, so one more spark changes nothing in a game. If an object is removed, its particles move to the hidden list `Loose`, and fly on. This happens right before, while its place and the tweens around it are still known. In a menu, all places are kept as seen from its overlay, because that goes along with the camera.

Drag and gravity together have no simple formula that is the same on every computer. `Flight` adds them up tick by tick, once for all particles of an object, for as many ticks as the oldest one has lived.

**A tween** changes its object by what is new since the last tick, so that a rule can move the same object. A size cannot be added like this, so a tween remembers the size without itself and the one it wrote last. If it finds another one, a rule or a menu has set it. Stacks, pins and overlays put things in their place in every tick, and add what the tween has moved. Colors never change in the state: `picture` tints them.

**A transition** is an overlay that outlives the level behind it. The tweens inside of it do not count ticks. They follow how much of the screen is covered, which is how they all run back when it opens.

What comes from a scene begins in the same tick, in `begin_effects`. Otherwise a menu that slides in would be seen in its last place for one picture. `World::load` does not do this, so the scene view of the editor shows everything at rest. Its particles fly all the same: `Stage::flow` goes on with those alone, about 60 times per second, and throws the sparks that come only once again and again.

As with interfaces, a game without effects keeps its hashes: their empty tables are left out, and so are the fields with `#[later]` that have their first value.

## How a run is recorded

- **`Sim`** is a running game. `step` advances it by a tick, `clone` takes a snapshot, and `hash` sums up the state.
- **`Before`** is the state before the last tick. A window mixes it with the newest one, so it is needed in every tick. Tables note which rows change, for each who asked for that, and only those rows are copied. A change that is not noted would leave the copy behind. `check_rebuild` looks for that in every tick of a run.
- **`Recording`** is a seed, all scenes and every input. An input is a list of pads, one for [each player](#several-players). A pad is 384 bits: one for each key that rules can ask for directly, the place of the mouse, one for each action, where the directions point, one for a switch between a window and a full screen, the shape of the window, a typed letter, how far the wheel turned, and whether a controller was used last.
- **`History`** is a run that can be looked at on any tick. It stores a snapshot for every second of the last minute and for every ten seconds before that, and repeats the inputs in between. While somebody steps or drags through the past, it also keeps a state every 8 ticks of the second they are in, so that a step back does not repeat the whole second. All snapshots together take about a gigabyte at most: with hundreds of thousands of particles there are fewer of them, and going back repeats more ticks. If a rule panics, it gets back to the last good state in the same way.
- **`Crash`** says which system panicked in which tick.

## Frames in an exported game

A screen can show far more pictures than there are ticks, so an exported game does a tick on a thread of its own and draws meanwhile (`lindworm-player/src/turn.rs`). The window hands the whole running game over, with the keys that are held, and gets it back with the picture of the new tick. Nothing is shared, so there is nothing to lock. A tick begins in the last frame that leaves enough time for it (`clock.rs`), and until its time has come the window shows the two ticks before it. So keys are read a few milliseconds before a tick is due. Ticks that take longer than they last slow the game down, but not its frames. The window only waits for a tick if the game would fall behind without it, or if the game waits for the screen anyway, frames last 12.5 ms or more and ticks are quick. It never asks how fast the screen is. In a browser there is one thread, which does it all one after the other.

## How a game is shown

1. `lindworm-app` waits until the screen is ready for another picture, and measures how much time has passed since the last one. `Steady` follows the steps of the screen, because the measured time trembles a little. Only then are the keys and controllers read, so that they are as new as they can be.
2. For each tick that is due, the player calls `step`. A computer that is too slow does a few ticks at most, and the game runs slower. A key that went down and up between two pictures still counts for one tick.
3. The world is turned into a **`Scenery`** for each view: a list of shapes, sprites and texts from the bottom to the top, with nothing about graphics cards in it. With one view, there is only one. With several, the overlays of each player and those for everybody lie over them as sceneries of their own.
4. The picture blends the last two ticks, so motion looks smooth at any refresh rate. What moved further than half the height of the view in one tick was put there by a rule, and is shown at its new place at once. The editor then puts the debug lines on top, which exported games throw away.
5. `lindworm-app` draws all of them in one go. The graphics card works out the edges, corners and borders of each. The tiles of maps are not turned into shapes: the card places them itself, from a texture that says which tile is where, which is kept while the map and the view allow it. [The rendering pipeline](architecture/RENDERING_PIPELINE.md) says what is kept, and when it is built again.
6. If something glows, the same drawing also fills a second picture that has only the light. What does not glow is black there, and so covers the light behind it. `bloom.rs` makes this picture smaller step by step, adds the steps up again from the smallest to the largest, which spreads the light softly, and puts the result on top. Without anything that glows, none of this happens. A frame that covers the screen more than a hundred times goes to the graphics card in several pieces, because a system takes a card for broken if one piece needs seconds.

Rules and sceneries only know the names of pictures. `lindworm-player` loads the files and puts them into one large picture for the graphics card. The editor reads them from the project, and exported games contain them.

A sheet of pictures is also kept in smaller copies, each half as large as the one before, and the shader takes the copy in which a pixel is about as large as a pixel of the screen (`lindworm-draw/src/atlas.rs`, `shapes.wgsl`). Far out, where a cell of a map is only a few pixels, `lindworm-player/src/charts.rs` draws a chunk of 16 x 16 cells as one picture in a second texture, in which every pixel is the mean color of one or more cells. A chart is made again only when its chunk changes, so a map of millions of cells costs as much as what is seen of it.

### Texts

Rules know what a text says and how many letters of it have appeared, but never how large it is: that depends on the font, and measuring one needs numbers with fractions that differ between computers. So `pieces` in `writing.rs` splits a text at its marks for the rules, and `lindworm-player` puts the letters into lines when it draws.

`Fonts` reads TTF and OTF files. It keeps a picture of each letter that was needed, in a large picture of their own with one byte per pixel:

- **Smooth fonts:** each pixel tells how far away the edge of the letter is. The graphics card finds the edge between the pixels, so one picture is enough for every size, and outlines are only another distance.
- **Fonts made of squares:** one pixel for each square. The editor and the game find out by themselves that a font is one, because all of its edges are straight and on a common grid.

The two fonts `pixel` and `smooth` are made by `tools/make-fonts.py` from fonts with a free license. It leaves out the letters that few games need, so that a game on the web stays small.

### What is heard

Rules never play anything. They only note what starts, and this note is part of the state, like the music that is on and the age of each loop. After a tick, all of it together is a **`Soundscape`**: what started in this tick, and what goes on. It follows from the state alone, so a run sounds the same when it is watched again, and a game without loudspeakers comes out the same as one with them.

Players can change how loud a group of sounds is. The volume in the editor is something else: only the `SoundPlayer` knows it.

### What the player chose

Volumes and `Settings`, such as a full screen, are part of the world, because a menu is made of rules. An exported game saves them, and puts them into `Scene.chosen` at the next start. So they are a part of the start of every run, and rules can read them without making runs differ.

Rules never touch the window. `play` compares the settings with those of the last frame, and only acts on what changed. If F11 or a browser switches the full screen, the next input says so, and the setting follows. The editor leaves out what is about the window.

While a game shows a crosshair, the window has the mouse for itself: `lindworm-app` adds up how far the mouse was moved, and `hold_mouse` turns that into a place. An input contains only this place, so the speed of the mouse is not part of the rules.

The `SoundPlayer` compares each soundscape with the one before. It starts what is new, changes what goes on, and fades out the rest. After a jump to another tick it starts loops and music where they would be by then, which their age tells it. A chance such as **Vary** is drawn from the tick and not from the random numbers of the rules.

`lindworm-sound` mixes on a thread of its own. An OGG file is decoded while it plays, so long music takes little memory. The result goes to ALSA on Linux and to WASAPI on Windows. In a browser, Web Audio does all of this instead.

## How the editor works

### The game runs in another process

```
editor  ── Run, Step, Show, Cut, Watch, … ───▶  game
        ◀── Moment, Traces, Started, … ─────────  (built by cargo)
```

The editor builds the game with cargo and starts it as another program. Both talk over standard input and output in small binary messages. A game that crashes or hangs therefore never stops the editor.

The game answers in the order of the questions, with one exception. The graphs of an object go through up to 20,000 ticks, so the game makes them only while nothing else is asked, and can answer later questions first. If the run changes before they are done, it gives them up, and the editor asks again.

The game keeps the `History`. The editor keeps the seed, the scenes and the inputs. That is enough to start a new process with new code, repeat the run, and show the same tick again. That is how a game changes while it runs. No code is swapped in a running program, so nothing of the old one is left over.

The game also measures how long each rule takes, and sends that along with the tick. The clock is in `lindworm-link`, so no rule can read it, and the times are part of neither the state nor a saved run. Exported games measure nothing.

### One list of actions

Everything the user can do is an `Action` in `actions.rs`. The menus, the shortcuts, the search and the page with all keys come from this one list. A test checks that [the manual](manual/editor.md#all-actions) explains each of them.

### Changes and undo

Only `Change` values modify the scenes, and applying one gives back the change that undoes it. All scenes share one history, and undo opens the scene in which it changes something. Undo, redo and the mark for unsaved work need nothing else. Changes to files are kept in the same list, so that undo also brings back a deleted file.

### Code that keeps itself in order

The editor reads `main.rs` line by line to add, rename and remove components. It does not parse Rust, and leaves everything alone that it does not recognize. The compiler has the last word: its messages are shown in the code and under **Problems**.

### Projects of older versions

`upgrade.rs` compares the version in the `Cargo.toml` of a project with that of the editor. It plans all changes before the user is asked, and keeps the old files for **Undo upgrade**. If you rename something that games use, add it to `RENAMES` there. If you remove something, add it to `GONE` with what to write instead.

### The interface

The panels are drawn anew every frame by plain functions, straight from the state of the `Workspace`. There are no widgets with a copy of it. A panel only remembers what it needs to notice that something changed elsewhere, such as which objects were selected. All colors come from a `Theme`.

### Interfaces of games

The scene view shows an interface as the engine puts it in its place: `Stage` loads the scene, and `show_at_rest` arranges it for a window of the chosen shape. So a drag cannot simply set a position. `stage/interface.rs` turns it into what the engine asks for: how far a pinned object is away from its edge, or the order in a stack.

The ready-made parts in `template/parts` and the effects in `template/effects` are scenes. `ready.rs` copies them into the project when they are needed for the first time, for the editor and for the AI tools alike.

### Plugins

A plugin is a crate that is compiled into the editor. Rust has no stable way to load compiled code into a running program, and a program of its own could not draw into a panel in the same frame. `plugins/theme-editor` comes with every editor.

Plugins of the user need another program. The editor writes a small package that depends on `lindworm-editor` and on those plugins, and builds it in its folder for downloads (`own/package.rs`). `lindworm-editor` then starts that program and waits until it ends (`own/start.rs`). The two talk through one small file: it says whether the window ever appeared, and whether somebody wants a restart. So the editor as it comes can take over when a plugin breaks the other one, and `export` and `mcp` never run code of plugins. A build only fits the very program that made it, so after an update the plugins are built again.

The editor asks a plugin for its name, its actions and its settings only once, and catches a panic in every call. Themes, settings and the folder of the project reach a plugin through `Host`, which is made anew for each call. `Workspace` collects events during a frame, and `app.rs` hands them on when nothing else holds the workspace.

## How a game is exported

An export is an ordinary release build with the feature `window`, which adds the window and puts the scenes, the pictures with their animations, the sounds and the fonts into the program. The editor adds what a system needs:

- **Windows, from another system:** the linker that comes with Rust, and import libraries from Rust's own download server. No other compiler is needed.
- **Web:** `wasm-bindgen` as a library. The game is compressed and put into the page, so that it is a single file that also works without a server.

Overflow checks stay on in every export, so an overflow stops the game with a message.
