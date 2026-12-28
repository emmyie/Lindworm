# Objects and components

A scene is a list of objects. An object by itself is only a name. Its **components** say what it is and does: one gives it a place, another a shape, and those you write give it rules.

There are no other kinds of objects. A player, a wall and a score are all put together from the same parts.

## Objects inside of others

Drag an object onto another one in the list to put it inside. It then moves, turns and grows together with the outer one, and its **Place** is relative to it. Removing the outer object also removes everything inside.

A tank, for example, can be a box with a second box inside for the gun. Rules then only move the tank, and only turn the gun.

## Scenes

A game starts with its **main scene**. A small game needs no other. When it grows, make a scene of everything that you want to

- place more than once, such as a gate or a wall,
- add while the game runs, such as a bullet,
- or swap, such as a level.

All of them are the same kind of file. A level can hold rooms, a room can hold gates, and each of them is a scene that you can open, change and play.

**Copies.** Drag a scene from **Files** into another one to place it. The copy stays connected: if you change the gate in its own scene, every gate in the game changes. A copy can also have values of its own, such as another color or the level that a portal leads to. These stay when the scene changes. Its position is always its own.

Only the outermost object of a copy can have values of its own. What is inside of it is changed in its scene, for all copies.

A scene can only be placed if one object holds all others, because that object stands for the whole copy. The main scene and levels can have as many as they like.

**Levels.** The main scene stays for the whole game, and one level at a time is open inside of it. Put into the main scene what every level needs, such as the camera and the score. [Rules change the level](code.md#change-the-level), for example when the player walks through a portal, and a [transition](effects.md#5-fade-to-the-next-level) can cover the screen meanwhile. Everything that does not belong to the main scene is gone then.

The [arena](../../games/arena) is put together like this.

## Units

- One unit is one square of the grid. How large that is on the screen depends on the camera.
- `x` points right and `y` points up.
- Angles are in degrees, counterclockwise. 0 points right.
- Speeds are in units per second.
- Positions reach about two billion units in every direction. Bodies stop at one billion, which the log of the game tells you, and a map has room for tiles up to 500 million cells from its object.

## Far from the players

In a large world, most things are nowhere near anybody. So that they cost no time, they **rest** there: they stand still until a player comes near.

**Near** is everything that a camera shows, and two screens beyond its edges. What is farther away is still in the world, and is drawn if it comes into view, but

- your rules do not see it: `for id in world.zombie.ids()` goes through the zombies that are awake,
- time stands still for it: tweens, animations, particles and [Lifetime](#lifetime) stop,
- physics leaves it alone. A body keeps its speed, and goes on when somebody comes. It is still a wall for others, and moves when something hits it, until it lies still again.

A new game starts like this. A game that was made with an older version of Lindworm goes on as before, and nothing in it rests until you choose it on the page **Project** of the [settings](editor.md#settings).

**Some things rest and others must not.** Give an object the component [**Far**](#far) to say what it does, whatever the settings of the game say. A train that drives across the whole map gets **Does** `Runs`. A field of carrots that grows far away gets **Counts time**: it rests, and when you come back, its rules hear how long you were gone. [Rules and things that rest](code.md#rules-and-things-that-rest) shows how.

**A rule that has to count all of them** asks for all of them, or it would think that all are gone as soon as none is awake.

**Good to know:**

- Only what can be seen or touched rests: something with a shape, sprite, text, line, drawing, trail, particles, collider or body. An object with none of those, such as one that spawns waves, is always awake. Maps, cameras and what is on the screen, such as menus, never rest.
- Objects inside of one that can rest are awake together with it, and if any of them is near, all are.
- A thing wakes and rests within an eighth of a second, not in the very tick in which a camera comes near. That is screens away from where anybody looks.
- `world.is_resting(id)` tells whether an object rests.

## Large levels in regions

A level can be so large that it should not be in memory all at once. Then it is loaded **in regions**: squares of it, only those near the players.

**Turn it on:** right-click the level's file and choose **Load in regions**. In the editor the level stays in one piece, and you work on it as before. Its file keeps what is always there, and a folder beside it, such as `scenes/island.regions`, gets one file for each square. An AI can do the same with the change `regions` of `edit_scene`.

**When not to:** a level of a few screens is quicker as a whole, and resting is enough for it.

A level can also go on without end, with land that [your game makes](endless.md) as the players get near.

**Always there** are maps (but not their tiles), cameras, menus, backdrops, objects without a place, and objects with **Always loaded** of the component [Far](#far), each with everything inside of it.

**What happens to the rest:**

- The tiles of a region are in their maps only while it is near. A map of such a level stays where it is.
- Objects come when their region does, and then they stay, and [rest](#far-from-the-players). With the setting **Objects of far regions** on `Leave with it`, they are put away to save memory, and come back as they were.
- What players and rules changed is kept, also of what was put away.

**Good to know:**

- A region comes half a second after it is needed, which is long before anybody sees it. It leaves only once it is well away, so nothing comes and goes at an edge.
- Objects that refer to each other, such as a door and its switch, should both be **Always loaded**, or be in the same square. Otherwise the reference is empty, and the log says so.
- An object that was put away keeps its ID, so a reference to it stays. It has no components meanwhile: ask `world.objects.is_away(id)` before you use one.
- `world.is_loaded(place)` tells whether what is at a place is there yet.
- A square is 128 units wide. A line `regions 64` in the scene file, or the change `regions` with a `side`, gives another size.
- An exported game has all regions packed in one file beside the program, which has to stay there, or in its page on the web.

## Built-in components

These come with the engine. The names are those you see in the editor, and in code they are written in small letters with `_`, such as `world.shape[id].border_color`.

### Place

Where the object is. Every object that is drawn or moves needs one.

| Field | Starts at | Meaning |
|---|---|---|
| Position | 0, 0 | Relative to the object it is in, if there is one |
| Angle | 0 | In degrees |
| Scale | 1, 1 | Also makes everything inside larger or smaller |

### Shape

Draws a box, a circle or another form in one color.

| Field | Starts at | Meaning |
|---|---|---|
| Form | Box | One of the forms below |
| Size | 1, 1 | Width and height |
| Points | nothing | The corners of a free form, which has no size. [Draw them](editor.md#free-forms) in the scene. |
| Color | c9cdd6 | Two more digits at the end make it see-through |
| Corner | 0 | How round the corners of a box are, from 0 to 1 |
| Border | 0 | The width of the line around the shape, from 0 to 1 |
| Border color | 23262d | |
| Order | 0 | Whatever has a higher number is drawn on top: shapes, sprites and texts |
| Glow | 0 | At 1, its color is added to what is behind it, and it [shines](effects.md#light). At 0, it covers what is behind it. |

| Form | |
|---|---|
| Box | |
| Round | A circle, or a pill if its sides differ |
| Capsule | A pill along the longer side. Good for people, because it does not get caught at edges. |
| Triangle | With the tip at the top |
| Ramp | Goes up to the right. With a **Scale** of -1, 1 it goes up to the left. |
| Diamond | |
| Hexagon | Two of its six corners are at the left and right. If all sides should be equal, the width is 1.155 times the height. |
| Free | Goes around its own points: a hill, a rock, a bowl. It has up to 64 corners, and can have dents. |

### Sprite

Draws a picture, or one frame of it. **Files** has a **+** that [adds pictures](editor.md#pictures). Drag one from there into the scene.

| Field | Starts at | Meaning |
|---|---|---|
| Picture | nothing | A PNG file in the folder `pictures`. A pink box means that it is missing. |
| Size | 1, 1 | Width and height of one frame |
| Frame | 0 | Which frame is shown. They are counted from 0, from left to right and then from top to bottom. |
| Flip | off | Shows it as in a mirror, for example to look to the left |
| Color | ffffff | The picture is multiplied with this color, so white leaves it as it is |
| Order | 0 | Like that of a shape |
| Glow | 0 | At 1, its color is added to what is behind it, and it [shines](effects.md#light). At 0, it covers what is behind it. |

How many frames a picture has belongs to the picture itself, so that all sprites share it. Click the picture in **Files** to [cut it into frames](editor.md#pictures).

### Animation

Shows the frames of a **Sprite** one after the other while the game runs.

| Field | Starts at | Meaning |
|---|---|---|
| Frames | All frames | One of the animations [of the picture](editor.md#pictures), by its name |
| Speed | 1 | From 0 to 4. 1 is as fast as the picture says, and 2 twice as fast. |
| Time | | Only in a running game: how many frames have passed since it started |
| Rest | | Only in a running game: a part of a frame that is too small for **Time** |
| Over | | Only in a running game: whether the last frame was shown. An animation that repeats is never over. |

[Rules can change the animation](code.md#change-the-animation), for example when someone starts to walk.

### Tiles

A map: a grid that you paint with small pictures, for floors, walls and whole levels. [Paint a map](editor.md#maps) shows how.

| Field | Starts at | Meaning |
|---|---|---|
| Picture | nothing | A PNG file in the folder `pictures`. Each of its frames is a tile. |
| Size | 1, 1 | Width and height of one cell |
| Color | ffffff | The picture is multiplied with this color, so white leaves it as it is |
| Order | 0 | Like that of a shape. A floor needs a lower number than what stands on it. |
| Friction | 0.5 | How well solid tiles grip what touches them. At 0, everything slides off. |
| Layers | nothing | What its solid tiles are, such as `wall`. [Who meets whom](physics.md#who-meets-whom) explains it. |
| Meets | nothing | The layers that its solid tiles touch. With nothing, they touch everything. |
| By row | off | Lets every row of tiles stand on the ground by itself, so that somebody walks behind one wall and in front of the next. This needs **By height** in the [Drawing](#drawing) of the map. |
| Cells | | Which tile is where. You paint this. |

- The lower left corner of the first cell is at the place of the object. In an isometric map it is the left corner.
- The cells are squares, [diamonds or hexagons](editor.md#isometric-maps-and-hexagons). That belongs to the picture.
- A map is never mirrored: with a **Scale** below zero, its own or that of an object around it, it is as large as with the same number above zero.
- Which tiles are solid belongs to the picture, so that it is the same in all maps. A map needs no **Collider**. With one that has **Solid** off, nothing stops at its tiles.
- Tiles can [move](editor.md#moving-tiles), such as water.
- One object is one layer. For something that hangs over the player, add a second map with a higher **Order**.
- [Rules can read and change maps](code.md#maps) while the game runs.
- Far out, where a cell is only a few pixels on the screen, the game and the editor draw a small picture of each part of a map in place of its tiles, in which every pixel is the mean color of the tiles of a cell or of some cells next to each other. A map of millions of cells stays as fast as a small one. Tiles fade into it over a range of zoom, so that nothing jumps. You can say which tiles [stay visible there, and give them their own colors](editor.md#tiles-far-out).

### Text

Writes text, in one or more lines.

| Field | Starts at | Meaning |
|---|---|---|
| Text | Text | **Enter** keeps what you typed. **Shift Enter** starts a new line. |
| Font | Small capitals | One of the fonts that every game has, or a [file of your own](editor.md#fonts). A text that you add in the editor starts with **Pixel**. |
| Size | 1 | The height of a capital letter, from 0 to 4 |
| Width | 0 | Lines that would be longer go on in the next one. With 0, they are as long as their words. |
| Shrinks | Off | For words that have to fit in every [language](translations.md): a line that is wider than **Width** makes the whole text smaller, instead of going on in the next one |
| Color | ffffff | |
| Align | Center | Which part of the text is at the place of the object: its left end, its center or its right end. The rest moves when the text gets longer. |
| Vertical | Middle | The same from top to bottom, for when it gets more lines |
| Outline | 0 | The width of a line around all letters, from 0 to 0.5. It makes a text readable on any background. |
| Outline color | 000000 | |
| Shadow | 0, 0 | How far away the shadow is. With 0 and 0 there is none. |
| Shadow color | 000000 | |
| Speed | 0 | How many letters appear per second, from 0 to 60. With 0, all of them are there at once. [Rules](code.md#write-letter-by-letter) can wait for the end. |
| Order | 10 | Like that of a shape, so that text is on top of most shapes |
| Glow | 0 | At 1, its color is added to what is behind it, and it [shines](effects.md#light). At 0, it covers what is behind it. |
| Shown | | Only in a running game: how many letters have appeared since it started |

**Fonts.** Every game has three:

| Font | What it is for |
|---|---|
| Small capitals | Short words and numbers in games with few pixels. It writes everything in capitals. |
| Pixel | Pixel art. It has small letters too. |
| Smooth | Everything that is not pixel art. It stays smooth in every size. |

They have the letters of all languages that use the Latin alphabet, Greek and Cyrillic, and many signs, such as `€ → ♥ ★ ✓`. If a font does not have a letter, another one steps in: first those of the engine, and then the files in the folder `fonts` in the order of their names. For Chinese or Japanese, put a font there that has the letters. Languages that are written from right to left do not work yet.

**Marks** in braces change a part of a text, or put something else into it:

| Mark | What it does |
|---|---|
| `{#ff5555}` | Goes on in this color, until `{#}` |
| `{coin.png}` | A [picture](editor.md#pictures), as high as a capital letter. `{coin.png 3}` is one frame of it. |
| `{jump}` | [The key](input.md#show-the-key-in-a-text) for the action `jump`, and `{jump 2}` the one of player 2 |

So `Pay {#ffcc33}20{#} {coin.png} with {buy}` shows a yellow 20, a coin and a key.

### Drawing

Changes how an object is drawn, together with everything inside of it.

| Field | Starts at | Meaning |
|---|---|---|
| Hidden | off | Shows nothing of it. It still moves, touches things and runs its rules. In a menu it cannot be chosen, and a **Stack** closes the gap. |
| Order | 0 | Added to the **Order** of the object and of everything inside of it, so that all of it goes to the front or the back at once |
| By height | off | Whoever stands further down is in front, as in games that are seen from above at an angle |
| Foot | 0 | How far below its middle it stands on the ground. A line shows it in the scene while the object is selected. |
| Stays visible | off | Draws it also where it is smaller than a pixel on the screen, as large as a pixel. |

What is smaller than a pixel on the screen, such as a unit on a very large map that a camera sees from far up, would flicker as it moves, so the game leaves it out. Switch **Stays visible** on for what has to be seen even then. The scene of the editor shows everything.

With **By height** on the player, the enemies and the trees, somebody can walk behind a tree and in front of it. It sorts all things that have it and the same **Order**. An object with several parts, such as a tree with a trunk and a crown, needs it only on the outermost one, and then stays together.

A rule hides something with `world.drawing.set(id, Drawing { hidden: true, ..Drawing::default() })`.

### Backdrop

Makes a layer out of the object and everything inside of it, which goes by slower or faster than the world. [Layers with depth](effects.md#layers-with-depth) shows how.

| Field | Starts at | Meaning |
|---|---|---|
| Scroll | 0.5, 0.5 | How fast it goes by when the camera moves, to the sides and up or down. 1 is as fast as the world. Less looks further away, more looks closer, and 0 stays on the screen. |
| Repeat | 0, 0 | After how many units it begins again, to the sides and up or down. With 0, it is only there once. Where dozens of copies would lie on top of each other, some are left out. |
| Drift | 0, 0 | How far it moves by itself in a second, such as clouds |
| Age | | Only in a running game: for how many ticks it has been drifting |

A layer is only there to be seen. What it moves on the screen does not change where things are for the rules.

### Body

Lets the object move by itself, fall and be pushed. [Physics](physics.md) explains the details.

| Field | Starts at | Meaning |
|---|---|---|
| Velocity | 0, 0 | In units per second |
| Spin | 0 | In degrees per second, counterclockwise |
| Weight | 1 | From 0.1 to 20. Heavy things push light ones. |
| Gravity | 20 | How fast it speeds up downward, from 0 to 60. Use 0 in games seen from above. The [settings of the project](editor.md#settings) can change where it starts for all bodies. |
| Drag | 0 | How quickly it loses speed and spin, from 0 to 20 |
| Bounce | 0 | How much speed it keeps when it hits something, from 0 to 1 |
| Upright | off | Never falls over. Good for people. |
| Falls through | off | Gets down through [platforms](physics.md#platforms-to-jump-through) that only stop what comes from above. For rules. |
| Sleeps | on | Costs hardly any time once it [lies still](physics.md#what-lies-still-sleeps), until something happens to it |

### Collider

The part of an object that touches others. It can differ from the shape.

| Field | Starts at | Meaning |
|---|---|---|
| Form | Box | The same [forms](#shape) as for a shape. Only a round one is always a circle. |
| Size | 1, 1 | Width and height. Round ones use the larger of the two. |
| Points | nothing | The corners of a free form. The editor can also [find them in the picture](editor.md#free-forms). |
| Offset | 0, 0 | Where its middle is, seen from the middle of the object, and turned and scaled with it: `0, -0.5` puts it half a unit down, such as at the foot of a tree. |
| Solid | on | Stops bodies. If it is off, touches are only noticed, as for a coin or a goal. |
| Friction | 0.5 | How well it grips, from 0 to 1. At 0, everything slides off. |
| One way | off | Only stops what comes from above, for [platforms](physics.md#platforms-to-jump-through) |
| Layers | nothing | What it is, such as `player` or `enemy, flying`. [Who meets whom](physics.md#who-meets-whom) explains it. |
| Meets | nothing | The layers that it touches. With nothing, it touches everything. |

### Hinge

Holds an object at one point, so that it can only turn: a door, a wheel, a seesaw. The object needs a **Body**.

| Field | Starts at | Meaning |
|---|---|---|
| To | nothing | The object it hangs on. With nothing, it hangs on the background. |
| At | 0, 0 | The point that is held, seen from the middle of the object |
| Spring | 0 | How strongly it turns back to where it started, from 0 to 5 swings per second |
| Limited | off | Whether it only turns between **Lowest** and **Highest** |
| Lowest | 0 | How far it turns clockwise from where it started, from -180 to 0 degrees |
| Highest | 0 | The same counterclockwise, from 0 to 180 degrees. From -180 to 180 it stops 2 degrees short of each end, which are the same place |
| Motor speed | 0 | Degrees per second that its motor turns it, counterclockwise, from -720 to 720 |
| Motor force | 0 | The force of the motor, from 0 to 100. With 1, it just lifts a weight of 1 that sits one unit from the point. 0 means no motor. |
| Breaks at | 0 | It comes off once it has to hold more than this weight, from 0 to 100. 0 means never. |
| Collides | off | Whether the object and what it hangs on can hit each other |

See [Hinges](physics.md#hinges).

### Rail

Holds an object on a line, so that it can only slide along it and not turn: a lift, a drawer, a piston, a sliding door. The object needs a **Body**.

| Field | Starts at | Meaning |
|---|---|---|
| To | nothing | What the line belongs to. With nothing, it belongs to the background. |
| At | 0, 0 | The point of the object that is on the line, seen from its middle |
| Direction | 0 | Which way the line goes, in degrees: 0 to the right, 90 upward. It turns with what it belongs to. |
| Spring | 0 | How strongly it slides back to where it started, from 0 to 5 swings per second |
| Limited | off | Whether it only slides between **Lowest** and **Highest** |
| Lowest | 0 | How far it slides back from where it started, from -10 to 0 |
| Highest | 0 | How far it slides along **Direction**, from 0 to 10 |
| Motor speed | 0 | Units per second that its motor moves it along **Direction**, from -20 to 20 |
| Motor force | 0 | The force of the motor, from 0 to 100. With 1, it just lifts a weight of 1. 0 means no motor. |
| Breaks at | 0 | It comes off once it has to hold more than this weight sideways, from 0 to 100. 0 means never. |
| Collides | off | Whether the object and what the line belongs to can hit each other |

See [Rails](physics.md#rails).

### Rope

A rope from a point of the object to a point of another one, or of the background. It only pulls. The object needs nothing else, and a Body on either end is pulled.

| Field | Starts at | Meaning |
|---|---|---|
| To | nothing | What the far end is tied to. With nothing, it is tied to the background. |
| At | 0, 0 | The point of the object that the rope is tied to, seen from its middle |
| There | 0, 3 | Where the far end is: seen from the middle of **To**, or else from where the object is at the start |
| Loose | off | The far end hangs free. **There** then only says which way the rope lies at the start. |
| Solid | off | Things touch it: it lies on floors, bends around corners and can carry somebody |
| Length | 0 | How long it is, from 0 to 50 units. At 0, as long as the way between its ends at the start. |
| Weight | 1 | What the whole rope weighs, from 0.1 to 20 |
| Gravity | 20 | How fast it falls |
| Drag | 0.25 | How much of its speed it loses to the air in each second, from 0 to 10 |
| Breaks at | 0 | It tears once a piece has to hold more than this weight, from 0 to 1000. 0 means never. |
| Width | 0.1 | How thick it is drawn, from 0 to 2 |
| Color | brown | Its color |
| Order | 0 | Whatever has a higher number is drawn on top |

See [Ropes](physics.md#ropes).

### Camera

What the player sees. The view is centered on the object. If there are several, only the first one counts, unless they are for [several players](players.md#3-share-the-window) or have a small **Part** of the window.

| Field | Starts at | Meaning |
|---|---|---|
| Height | 10 | How much of the world fits on the screen from top to bottom, from 1 to 50 |
| Background | 14161b | The color behind everything. The [settings of the project](editor.md#settings) can change where it starts. |
| Bloom | 0.5 | How strongly everything that [glows](effects.md#light) shines on what is around it, from 0 to 1 |
| Follow | nothing | The object that the camera goes after |
| Delay | 0.2 | How many seconds it is behind that object, from 0 to 2. At 0 it is always right there. |
| Area | 0, 0 | Width and height of the part of the world that can be seen while the camera follows something. The view stops at its edges. With 0, there is no edge. |
| Area center | 0, 0 | The middle of that part |
| Player | 0 | Whose view it is. The cameras of all players who are there [share the window](players.md#3-share-the-window). With 0, it is for everybody. |
| Part | 1, 1 | How much of the window it has, to the sides and up. With less than all of it, it is a small view over the others, such as [a map in a corner](players.md#a-map-in-a-corner). |
| Side | Middle | Where a small view is |
| Away | 0, 0 | How far a small view is away from that side, as a part of the window |
| Shaking | | Only in a running game: how far the picture shakes right now |
| Followed | | Only in a running game: what it followed in the last tick |

A camera follows after all rules have run. What should stay next to it goes inside of it. A rule that places something by itself asks `world.next_camera_position(camera)`, or it would be a tick behind.

**Follow** picks an object of the same scene. If the player is in a level and the camera in the main scene, [a rule tells it whom to follow](code.md#let-the-camera-follow).

While the camera is selected, the scene shows its **Area** as a box.

What is inside of the camera stays where it is on the screen. This is the place for points and hearts. What is inside of a camera for one player, or of a small one, is only seen in its own part of the window.

### Sound

Plays a WAV or OGG file. [Sound and music](sound.md) explains the details.

| Field | Starts at | Meaning |
|---|---|---|
| File | nothing | A file in the folder `sounds`. With several, [one of them by chance](sound.md#sounds-that-do-not-get-boring). |
| Play | Once | **Once** when the object appears, **Loop** for as long as it is there, or **Music**, which goes on until other music starts |
| Volume | 1 | From 0 to 1, where 1 is as loud as the file |
| Pitch | 1 | From 0.5 to 2, where 2 is an octave higher and twice as fast |
| Vary | 0 | How much the pitch changes by chance, from 0 to 0.5 |
| Reach | 0 | How far from the middle of the view it can be heard. With 0, it does not matter where the object is. |
| Group | nothing | Sounds of a group get louder and quieter together. With nothing, it is `effects`, or `music` for music. |
| Age | 0 | How many ticks ago it started. You only see this while the game runs. |

### Acoustics

Changes how sounds are heard while the middle of the view is inside of its area: muffled, in a large room, or with an echo. [Sound and music](sound.md#muffled-hall-and-echo) shows how.

| Field | Starts at | Meaning |
|---|---|---|
| Size | 8, 6 | How large the area is, around the object. With 0 by 0, it is everywhere. It does not turn with the object. |
| Dull | 0 | Muffled, as behind a wall or under water, from 0 to 1 |
| Hall | 0 | How much of a large room is heard around each sound, from 0 to 1 |
| Hall size | 0.5 | How large that room is, which is how long it rings on, from 0 to 1 |
| Echo | 0 | How loud each sound comes back, from 0 to 1 |
| Echo after | 0.3 | After how many seconds it comes back, from 0.05 to 2 |
| Group | nothing | Which group of sounds it changes. With nothing, it is `effects`. `all` is every sound. |

### Particles

Throws many small things, such as sparks, smoke, fire or rain. [Effects](effects.md) shows how to begin, and which values to change for what.

| Field | Starts at | Meaning |
|---|---|---|
| On | on | Whether new ones come |
| Rate | 20 | How many come every second, from 0 to 200 |
| Burst | 0 | How many come all at once at the start, and whenever a rule turns **On** on again |
| Seconds | 0 | For how long new ones come, from when they are turned on. With 0, it never ends. |
| Ahead | off | Looks as if it had been going on for long, such as rain in a new level |
| Life | 1 | How many seconds each of them is there |
| Vary | 0.4 | How different they are. With 0.4, some are up to 40 % slower, smaller and shorter there. |
| Area | 0, 0 | Width and height of the area where they appear. With 0, it is a point. |
| Area form | Circle | **Circle**, **Box**, or **Ring** for only the edge of a circle |
| Speed | 4 | In units per second. Below 0, they fly backward. |
| Spread | 360 | How far they fly apart, in degrees. At 0, all of them fly to where the object points. |
| Outward | off | They fly away from the middle of the area, wherever the object points |
| Gravity | 0 | How fast they speed up downward. Below 0, they rise. |
| Drag | 0 | How quickly the air slows them down |
| Sway | 0 | How far each of them wanders from its way, such as smoke and snow |
| Swirl | 0 | How fast they circle around the middle, in degrees per second |
| Pull | 0 | How much of the way back to the middle they are pulled by the end of their life, from 0 to 1 |
| Follows | off | They move along with the object. If it is off, they stay behind, like smoke. |
| Picture | nothing | A PNG file. If it has several frames, each particle shows them once in its life. Without one, they have a **Form**. |
| Form | Round | The same [forms](#shape) as for a shape |
| Soft | 0 | How much of the form fades out toward its edge. At 1, only its middle is solid. |
| Size | 0.3 | How large they are at the start of their life |
| End size | 0 | How large they are at the end of it |
| Stretch | 0 | Draws them as long as the way that they fly in this many seconds, such as sparks and rain |
| Spin | 0 | How fast they turn, in degrees per second, some to the left and some to the right |
| Color | ffe08a | At the start of their life |
| Middle color | ff8a3c | In the middle of it |
| End color | c0302000 | At the end of it. The last two digits say how see-through it is, so this one fades out. |
| Glow | 0 | At 1, their colors are added to what is behind them, and they [shine](effects.md#light) |
| Order | 0 | Like that of a shape |

### Trail

Draws a ribbon along the way that the object came, such as the streak of a bullet or of a sword.

| Field | Starts at | Meaning |
|---|---|---|
| On | on | Whether it gets longer. If a rule turns it off, what is there still fades, and with the next time another piece begins. |
| Life | 0.3 | For how many seconds the way stays there, so a fast object has a long trail |
| Width | 0.3 | How wide it is at the object |
| End width | 0 | How wide it is at its end |
| Color | ffe08a | At the object |
| End color | ff8a3c00 | At its end. The last two digits say how see-through it is, so this one fades out. |
| Glow | 0 | At 1, its color is added to what is behind it, and it [shines](effects.md#light) |
| Order | 0 | Like that of a shape |
| Way | | Only in a running game: how many points it has |

If the object is removed, its trail stays until it has faded. When a rule puts the object somewhere else, `world.trail[id].clear()` keeps the trail from going there in a straight line.

### Line

Draws a line through points, or from one object to another, such as a rope, a laser or a path on a map. [Draw it](editor.md#lines) in the scene.

| Field | Starts at | Meaning |
|---|---|---|
| Points | 0 0, 2 0 | Where it goes, seen from the place of the object. It can have as many as you like. |
| Closed | off | Goes back from the last point to the first |
| To | nothing | The last point is at this object instead, wherever it goes. If that object is removed, there is no line. |
| Width | 0.1 | |
| Color | ffffff | |
| Glow | 0 | At 1, its color is added to what is behind it, and it [shines](effects.md#light) |
| Order | 0 | Like that of a shape |

Nothing touches a line. [`world.on_line`](physics.md) tells a rule what is in its way. A rule gives it other points with `world.line[id].points = Path::new([vec2!(0, 0), vec2!(3, 1)])`.

### Pathfinder

Walks to a place or to another object, around the walls, and in a game seen from the side over ledges and gaps. [Finding ways](ways.md) shows how, and what rules can do with it.

| Field | Starts at | Meaning |
|---|---|---|
| To | nothing | The object to go to, wherever it goes. Without one, it goes where a rule sends it. |
| Speed | 3 | In units per second |
| Stops at | 0.1 | How near it has to come to be there |
| Grip | 1 | How quickly it gets up to speed. At 1 at once, lower like on ice. Below 1, a push to its body shows and wears off. |
| Width | 0 | How wide it is, to find ways and to keep away from others. 0 takes the width of its collider. |
| Others | Avoids | What it does about others who walk: it steers around them (**Avoids**), walks through them (**Passes**), or does not step aside, so that bodies push each other (**Shoves**) |
| Turns | off | It turns toward where it walks |
| Jump | 0 | How high it can jump, in a [game seen from the side](ways.md#games-seen-from-the-side). With 0 it does not jump. |

### Follower

Goes along a [Track](#track) or a [Line](#line). With a **Body**, physics moves it there, so that it carries what stands on it and pushes what is in its way.

| Field | Starts at | Meaning |
|---|---|---|
| Track | nothing | The object whose track or line it goes along |
| Speed | 2 | In units per second. Below 0 it goes from the end to the start. |
| Start | 0 | How far along the track it begins |
| End | Stops | What it does at the end: **Stops**, **StartsOver** or **TurnsBack**. A closed track has no end. |
| Aside | 0 | How far to the right of the track it goes |
| Turns | off | It turns toward where it goes |

### Track

A set way for [followers](#follower). It is not seen. Put a **Line** on the same object if it should be.

| Field | Starts at | Meaning |
|---|---|---|
| Points | nothing | Where it goes, seen from the place of the object, such as `0 0, 4 0, 4 3` |
| Closed | off | It goes back from the last point to the first |

### Tween

Moves, turns, grows, colors and fades the object over time, with everything inside of it. [Move, turn and fade](effects.md#move-turn-and-fade) has examples.

| Field | Starts at | Meaning |
|---|---|---|
| Seconds | 1 | How long it takes |
| Delay | 0 | How many seconds it waits at first |
| Plays | Once | See below |
| Ease | InOut | How it gets from one value to the other, see below |
| Move by | 0, 0 | How far it moves |
| Turn by | 0 | How far it turns, in degrees, counterclockwise. 720 is twice around. |
| Grow to | 1, 1 | How many times as wide and as high it gets |
| Opacity | 1 | How solid it gets, from 0 for invisible to 1 |
| Color | ffffff00 | The color that it takes on. The last two digits say how much: 00 changes nothing, and with ff or without them it gets this color. |
| Border by | 0 | How much wider the line around its shape gets |
| Removes | off | The object is removed at the end |

| Plays | |
|---|---|
| Once | From how the object is to the values of the tween |
| Backwards | From the values of the tween to how the object is, such as something that appears |
| Loop | Again and again from the start |
| BackAndForth | There and back, again and again |

| Ease | |
|---|---|
| Linear | At the same speed all the time |
| In | Slowly at first |
| Out | Slowly at the end |
| InOut | Slowly at both ends |
| Back | A little too far, and back |
| Bounce | Falls onto its goal, and jumps up a few times |
| Elastic | Swings around its goal, like something on a spring |

### Transition

Covers the screen while the level changes. It belongs on the outermost object of a scene, next to an **Overlay**. [A change of level of your own](effects.md#a-change-of-level-of-your-own) shows how to make one.

| Field | Starts at | Meaning |
|---|---|---|
| Closes | 0.5 | How many seconds it takes to cover the screen |
| Stays | 0.1 | How many seconds it stays covered |
| Opens | 0.5 | How many seconds it takes to show the new level |

### Lifetime

Removes the object by itself, together with everything inside of it. This is for things that are made while the game runs, such as a shot that hits nothing, or a cloud of smoke.

| Field | Starts at | Meaning |
|---|---|---|
| Seconds | 1 | How long the object is there. With 0, it goes when its **Animation** is over and the last [particle](#particles) is gone, also of what is inside of it. Something that repeats is never over. |

While the game runs, **Seconds** shows how much is left.

### Far

What an object does [far from the players](#far-from-the-players). An object without it does what the settings of the game say.

| Field | Starts at | Meaning |
|---|---|---|
| Does | `AsGame` | `Rests`: stands still. `Runs`: goes on as if somebody were there. `RunsSlower`: its rules run every few ticks, and physics leaves it alone, so that a walker or follower with a **Body** waits. `AsGame`: what the game says. |
| Every | 10 | For `RunsSlower`: rules see it every so many ticks. There are 60 in a second. |
| Counts time | off | Time goes on while it rests. `world.passed(id)` tells the rules how many ticks went by. |
| Keeps awake | 0 | How far around it the world stays awake, as around a camera. A base that you watch over gets one. With a generator, all of that land is made: more than fits in memory is left out, and you are told. |
| Always loaded | off | In a level that is loaded in regions: it is always in memory, and does not leave with its region. |

### Overlay

Keeps everything inside of it in front of the camera, such as a menu or a health bar. It has the same size on the screen, no matter how much of the world the camera shows. [Menus and other interfaces](interface.md) shows how to make one.

It belongs on the outermost object of its scene. Overlays lie over the world, whatever **Order** things have there. If several of them have something to choose, the highest one gets the keys.

| Field | Starts at | Meaning |
|---|---|---|
| Height | 20 | How many units of it fit on the screen from top to bottom, in a window of 16 : 9. A narrower window shows more above and below, so that nothing is cut off. |
| Layer | 0 | Overlays with a higher number lie over the others. With the same number, the one that was opened last is on top. |
| Player | 0 | Who can use it. It lies in the [part of the window](players.md#4-give-everybody-a-menu) of this player. With 0, it lies over all of the window, and is for everybody. |
| Pauses | off | The game is paused as long as it is there. A pause that a rule began before goes on after it. |
| Closes | on | The action `menu_back` closes it |
| Move sound | none | When something else is chosen, or a slider moves |
| Press sound | none | When a button is pressed |
| Resizes | on | Follows the [setting](code.md#let-the-player-choose-settings) `interface_size` |
| Hint text | none | The text that shows the hint of whatever is chosen |
| Chosen | none | What is chosen at first. Without this, it is the highest one. |

### Pin

Holds on to an edge or a corner of the screen, whatever shape the window has. Inside of an object with a shape or a sprite, it holds on to that instead.

| Field | Starts at | Meaning |
|---|---|---|
| To | Middle | The edge or corner |
| Away | 0, 0 | How far it is away from there, to the inside. Along an edge and in the middle, it goes to the right and up. |

### Stack

Puts everything inside of it below or next to each other, such as the buttons of a menu. Drag them in the scene to change their order. What rules add comes last. Something with a **Pin** is left out.

The place for a text is as wide as its **Width**, because rules never know how wide letters are.

| Field | Starts at | Meaning |
|---|---|---|
| Columns | 1 | How many are next to each other before the next line begins. With 0, all of them are in one line. |
| Gap | 0.3 | The space between them |
| Holds | Middle | Which part of it stays where it is when it gets larger. If it has a shape or a sprite, its content holds on to this edge of that. |
| Room | 0 | The space between its edge and what is inside |
| Fits | off | Its own shape or sprite gets as large as its content |
| Shows | 0 | How much of it can be seen, from top to bottom, or from left to right if it is one line. The rest scrolls with the wheel, and follows what is chosen. With 0, all of it can be seen. |
| Thumb | none | The object that shows how far it is scrolled. It moves inside of the object that it is in, and the mouse can drag it. |

### Pages

Shows only one of the objects inside of it, such as the pages of a menu with tabs.

| Field | Starts at | Meaning |
|---|---|---|
| Shown | none | The object that is shown. Without this, it is the first. |

### Button

Can be chosen and pressed with the mouse, the keyboard and a controller. Its shape or sprite is where the mouse can press it. Like a slider, a picker and an entry, it works inside of an **Overlay**.

| Field | Starts at | Meaning |
|---|---|---|
| Label | empty | What its text says. Without this, the text stays as it is. |
| Label text | none | The text for the label |
| Does | Nothing | What happens when it is pressed, see below |
| Scene | none | The scene for **Open** and **OpenLevel** |
| Through | none | For **OpenLevel**: a scene with a **Transition**, which covers the screen meanwhile |
| Page | none | The object that **ShowPage** shows. The button looks chosen while it is shown. |
| Action | empty | The action that **ChangeKey** changes |
| Value text | none | The text that shows the key of that action |
| Sound | none | Instead of the press sound of the overlay |
| Hint | empty | What the hint text of the overlay says while this is chosen |
| Chosen color | 34507a | The color of its shape while it is chosen |
| Grows | 0.06 | How much larger it gets while it is chosen. With 0, it stays as it is. |
| Off | off | It can neither be chosen nor pressed, and looks dim |

| Does | When it is pressed |
|---|---|
| Nothing | Only [your rules](interface.md#react-to-a-button) notice it |
| Open | Adds a scene, such as another menu, on top of this one |
| Close | Closes the overlay that it is in |
| OpenLevel | Changes the level, and ends the pause |
| Restart | Starts the game again from the main scene |
| Quit | Ends the game |
| ChangeKey | Asks the player for another key for an action |
| FirstKeys | Gives all actions their first keys again |
| ShowPage | Shows a page |
| Type | Writes its label into an entry. The label `Space` writes a space. |
| Delete | Takes the last letter of an entry out again |

### Slider

A number that the player changes with the mouse, or with left and right.

| Field | Starts at | Meaning |
|---|---|---|
| Label | empty | What its text says. Without this, the text stays as it is. |
| Label text | none | The text for the label |
| Value | 0 | The number |
| Least | 0 | The smallest that it can be |
| Most | 1 | The largest that it can be |
| Step | 0.1 | How far it goes with one press. With 0, it is a tenth of the way. |
| Sets | Nothing | The setting that it changes by itself, see below |
| Name | empty | Which volume, or which setting of your own |
| Bar | none | The object that the mouse drags along |
| Fill | none | The object inside of the bar that fills it |
| Value text | none | The text that shows the value |
| Percent | off | Shows 0.5 as 50 % |
| Hint | empty | What the hint text of the overlay says while this is chosen |
| Chosen color | 34507a | The color of its shape while it is chosen |
| Grows | 0.02 | How much larger it gets while it is chosen |
| Off | off | It cannot be chosen, and looks dim |

| Sets | What it changes |
|---|---|
| Nothing | Nothing. Your rules use its value. |
| Volume | How loud a [group of sounds](sound.md) is. The name is `all`, `music`, `effects`, or a group of your own. |
| FullScreen | Whether the game fills the screen |
| Resolution | How many rows of pixels the picture has. 0 is as many as the window. |
| Vsync | Whether the game waits for the screen |
| FpsCap | The most pictures in a second. 0 is no limit. |
| SmoothEdges | Whether edges are smooth |
| WholePixels | Whether pixel art has sharp pixels that are all alike. It needs a resolution. |
| LowLatency | Whether the screen shows sooner what the player does |
| BackgroundFpsCap | The most pictures in a second while another window is in front |
| Brightness | How bright everything is. 1 is as you made it. |
| Bloom | How strongly things shine. 1 is as strongly as the camera says. |
| Shake | How far the picture shakes. 1 is as far as your rules say. |
| Particles | How many of all particles are drawn, from 0 to 1 |
| MouseSpeed | How fast the crosshair is |
| Rumble | How strongly controllers shake, from 0 to 1 |
| InterfaceSize | How large every overlay is that **resizes**. 1 is as you made it. |
| Language | The [language](translations.md) of the game. Only for a picker, which lists all of them by itself. |
| Own | A setting that only your game has, by its name |

All of them are [settings](code.md#let-the-player-choose-settings), which an exported game remembers.

### Picker

One of several choices, such as Off and On. Left and right change it, and so does a click.

| Field | Starts at | Meaning |
|---|---|---|
| Label | empty | What its text says. Without this, the text stays as it is. |
| Label text | none | The text for the label |
| Choices | Off, On | The words, with commas between them |
| Picked | 0 | Which one it is, counted from 0 |
| Sets | Nothing | The setting that it changes by itself, as with a slider |
| Name | empty | Which volume, or which setting of your own |
| Numbers | empty | The number that each choice stands for in the setting, such as `0, 30, 60`. Without this, they are 0, 1, 2 and so on. |
| Value text | none | The text that shows the choice |
| Hint | empty | What the hint text of the overlay says while this is chosen |
| Chosen color | 34507a | The color of its shape while it is chosen |
| Grows | 0.02 | How much larger it gets while it is chosen |
| Off | off | It cannot be chosen, and looks dim |

### Entry

A line that the player can write, such as a name. Enter or a click begins and ends it, and Escape gives it up. Meanwhile, no key does anything else in the game.

| Field | Starts at | Meaning |
|---|---|---|
| Text | empty | What is written |
| Empty | empty | What it shows as long as nothing is written |
| Most | 12 | The most letters it can have |
| Value text | none | The text that shows what is written |
| Keyboard | none | The scene of a keyboard on the screen. It opens for a player who uses a controller. |
| Hint | empty | What the hint text of the overlay says while this is chosen |
| Chosen color | 34507a | The color of its shape while it is chosen |
| Grows | 0.02 | How much larger it gets while it is chosen |
| Off | off | It cannot be chosen, and looks dim |

### Bar

Shows how much there is of something, such as health. It works in an overlay, and also in the world, such as over an enemy.

| Field | Starts at | Meaning |
|---|---|---|
| Value | 1 | How much there is |
| Most | 1 | The value with which it is full |
| Fill | none | The object inside of it that fills it |
| Rest | none | Another one behind that, which follows more slowly and shows how much is lost |
| From | Left | The edge where it begins |
| Room | 0 | The space between its edge and what fills it |
| Glides | on | Glides to a new value instead of jumping there |
| Value text | none | The text that shows the value |
| Percent | off | Shows 3 of 4 as 75 %, and not as 3 / 4 |

## Your own components

Press **Add**, type a new name and press Enter. [Writing code](code.md) shows what goes into the file.
