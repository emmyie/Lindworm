# Objects and components

A scene is a list of objects. An object by itself is only a name. Its **components** say what it is and does: one gives it a place, another a shape, and those you write give it rules.

There are no other kinds of objects. A player, a wall and a score are all put together from the same parts, so you can change any of them at any time.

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

**Levels.** The main scene stays for the whole game, and one level at a time is open inside of it. Put into the main scene what every level needs, such as the camera and the score. [Rules change the level](code.md#change-the-level), for example when the player walks through a portal. Everything that does not belong to the main scene is gone then.

The [arena](../../games/arena) is put together like this.

## Units

- One unit is one square of the grid. How large that is on the screen depends on the camera.
- `x` points right and `y` points up.
- Angles are in degrees, counterclockwise. 0 points right.
- Speeds are in units per second.
- Positions reach about 32,000 units in every direction. Bodies stop at 16,000.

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

Draws a box or a circle.

| Field | Starts at | Meaning |
|---|---|---|
| Form | Box | Box or Round. A round shape is a circle, or a pill if its sides differ. |
| Size | 1, 1 | Width and height |
| Color | c9cdd6 | Two more digits at the end make it see-through |
| Corner | 0 | How round the corners of a box are, from 0 to 1 |
| Border | 0 | The width of the line around the shape, from 0 to 1 |
| Border color | 23262d | |
| Order | 0 | Whatever has a higher number is drawn on top: shapes, sprites and texts |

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

How many frames a picture has belongs to the picture itself, so that all sprites share it. Click the picture in **Files** to [cut it into frames](editor.md#pictures).

### Animation

Shows the frames of a **Sprite** one after the other while the game runs.

| Field | Starts at | Meaning |
|---|---|---|
| Frames | All frames | One of the animations of the picture, by its name |
| Speed | 1 | From 0 to 4. 1 is as fast as the picture says, and 2 twice as fast. |
| Time | | Only in a running game: how many frames have passed since it started |
| Rest | | Only in a running game: a part of a frame that is too small for **Time** |
| Over | | Only in a running game: whether the last frame was shown. An animation that repeats is never over. |

The names, the frames and how fast they change [belong to the picture](editor.md#pictures).

[Rules can change the animation](code.md#change-the-animation), for example when someone starts to walk.

### Text

Writes text with the pixel font of the engine.

| Field | Starts at | Meaning |
|---|---|---|
| Text | Text | |
| Size | 1 | The height of a line, from 0 to 4 |
| Color | ffffff | |
| Order | 10 | Like that of a shape, so that text is on top of most shapes |

### Body

Lets the object move by itself, fall and be pushed. [Physics](physics.md) explains the details.

| Field | Starts at | Meaning |
|---|---|---|
| Velocity | 0, 0 | In units per second |
| Spin | 0 | In degrees per second, counterclockwise |
| Weight | 1 | From 0.1 to 20. Heavy things push light ones. |
| Gravity | 20 | How fast it speeds up downward, from 0 to 60. Use 0 in games seen from above. |
| Drag | 0 | How quickly it loses speed and spin, from 0 to 20 |
| Bounce | 0 | How much speed it keeps when it hits something, from 0 to 1 |
| Upright | off | Never falls over. Good for people. |

### Collider

The part of an object that touches others. It can differ from the shape.

| Field | Starts at | Meaning |
|---|---|---|
| Form | Box | Box or Round |
| Size | 1, 1 | Width and height. Round ones use the larger of the two. |
| Solid | on | Stops bodies. If it is off, touches are only noticed, as for a coin or a goal. |
| Friction | 0.5 | How well it grips, from 0 to 1. At 0, everything slides off. |

### Hinge

Holds an object at one point, so that it can only turn: a door, a wheel, a seesaw. The object needs a **Body**.

| Field | Starts at | Meaning |
|---|---|---|
| To | nothing | The object it hangs on. With nothing, it hangs on the background. |
| At | 0, 0 | The point that is held, seen from the middle of the object |
| Spring | 0 | How strongly it turns back to where it started, from 0 to 5 swings per second |

### Camera

What the player sees. The view is centered on the object. If there are several, only the first one counts.

| Field | Starts at | Meaning |
|---|---|---|
| Height | 10 | How much of the world fits on the screen from top to bottom, from 1 to 50 |
| Background | 14161b | The color behind everything |

Put the camera inside of the player to make it follow.

## Your own components

Press **Add**, type a new name and press Enter. [Writing code](code.md) shows what goes into the file.
