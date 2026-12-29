# The editor

[Install it](install.md) first. In a terminal, add the folder of a project to open it right away: `lindworm-editor path/to/game`.

Only one editor at a time can have a project open, so that two never write over each other's work. A second one says so and leaves the project alone. The [AI tools](ai.md) and `export` work beside an open editor.

![The editor with a frozen game. An enemy is selected, and a line shows the way it walked](../images/editor.png)

## The window

- **Objects** on the left lists what is in the scene. **Files** below it holds the code.
- The middle shows the **Scene**, your **Code**, the [keys of the player](input.md) under **Input**, your [tables](tables.md) and [translations](translations.md) under **Data**, or the running game under **Play**. Switch at the top, or with F1, F3, F8, F10 and F4.
- The **Inspector** on the right shows what the selected object is made of.
- The panel at the bottom has the **Problems**, the **Output** of the game, the **Log** of your rules, the **Timeline**, the [**Speed**](playing.md#see-how-fast-it-runs) of your rules, your last **Runs**, and what you **Find** in the code.
- The line at the very bottom tells what the keys do where you are now.

The highlights show what you are looking at. They have the color of your theme while you edit, are green while the game runs, and orange while it is frozen.

While nothing happens, the editor stops drawing, so it does not keep the computer busy. It draws again as soon as you do something, or something changes on the screen, such as a file that another program wrote.

**Ctrl P** finds everything: actions, scenes, the objects in all of them, the rows of tables, components and files. For a component, it lists every scene that has it, and selects all objects with it there.

## Objects

**Make one.** Draw it with **B** (box), **O** (circle), **D** ([any form](#free-forms)) or **T** (text), or press **+** above the list. The menu of the right mouse button puts it exactly where you clicked.

**Select.** Click it in the scene or in the list. Shift or Ctrl selects several.

- Drag to draw a box, and it selects everything inside. Start on an empty place, or on something large such as a floor.
- A large object is only dragged once it is selected. Click it first.
- If objects cover each other, press the right mouse button. The menu starts with the names of everything under the mouse. A selected object can be dragged even if something covers it.
- Fog, stars and all else that repeats without end is only clicked where there is nothing else.
- Objects that are tiny on the screen can be clicked a little next to them.

**Cameras.** Click a camera at the line of its frame or at its name. Once it is selected, you can also drag it from inside the frame. The game looks through the first camera of the main scene, or through the first of the level if the main scene has none. The others are fainter and say **not used**.

**Change it with the mouse.** Drag the object to move it, a corner to change its size, and the circle above it to turn it. Pull a [text](#fonts) at its left or right side to make its lines shorter or longer. **Esc** while you drag puts everything back.

| Held key | While you drag |
|---|---|
| Shift | Moves in a straight line, or keeps the sides equal while you draw |
| Alt | Moves a copy |
| Ctrl | Does not snap to the grid, or snaps if **Snap to grid** is off |

**Menus.** What is inside of an object with the component [Overlay](objects.md#overlay) stays on the screen of the player, which has a white frame. The button that says `16 : 9` shows it in windows of other shapes, and the one next to it in [other languages](translations.md), if the game has some. In a [stack](objects.md#stack), dragging changes the order.

**Effects.** [Particles](effects.md) fly in the scene all the time, also without starting the game. While you change one of their values, you see at once what it does.

**Move the view.** Scroll to zoom, and drag with the middle mouse button. Without one, such as on a laptop, hold **Space** and drag. A tap on Space still watches a run again. **F** shows the selection, and **H** shows everything.

**Find.** Point at an object in the list, and the scene outlines it. Click it, and the view moves to it if it is outside. **F** zooms to the selected one. If it is outside of the view, hidden or locked, the line at the very bottom says so.

**Sort.** Drag objects in the list to change their order, or onto another object to put them inside. The eye hides an object in the editor only, and the lock keeps the mouse from selecting it.

### Free forms

The button next to the circle has more shapes: a capsule, a triangle, a ramp, a diamond and a hexagon. For everything else there is **Draw a free form** (**D**):

- **Corner by corner.** Click each corner. The first one, a double click or Enter closes the form. The right button takes the last corner back.
- **By hand.** Hold the button and draw around it. The line becomes a form with a few corners.

![A free form with a dot at every corner](../images/forms.png)

While a free form is selected, it has a dot at every corner:

- Drag a dot to move the corner, and one of the small dots between them to make a new corner.
- The right button removes a corner.
- The squares around it change the size of the whole form.

Lines cannot cross each other. While they do, they are red, and the form stays as it was.

In the inspector, **Form** turns any shape or collider into a free one that looks the same, so that you can go on from there. The buttons next to **Points** draw it anew, find the outline of the picture, or leave out the corners that matter least.

**Form** also turns a free form into a box or one of the other forms, with the same width and height and in the same place. For that, the object moves to the middle of the free form. It does not move if something else would move on the screen with it: a sprite, a text, a camera, a map, a hinge, an object inside of it, or a shape or collider that is not free. A copy of a scene does not move either. The new form is then around the place of the object, and can jump. If you choose **Free** again, your corners come back, unless you have changed the form or the size in between.

**Find the outline of the picture** is for objects with a sprite. It goes around everything that can be seen in the frame, along its largest part. Do that once for the collider, and then correct it by hand. With several objects selected, it does this for each one, and names those for which it cannot.

If the shape and the collider of an object have the same corners, both change together. If they differ, click the number of corners in the inspector to see the dots of that one.

### Lines

**Draw a line** (**L**) works the same way: click point by point, or hold the button and draw by hand. Enter or a double click ends the line, and a click on its first point closes it. The right button takes the last point back.

While a line is selected, it has a dot at every point. Drag one to move it, or one of the small dots between them for a new point. The right button removes one. Unlike a form, a line can cross itself.

The [line](objects.md#line) can also end at another object. Choose that in the inspector under **To**.

## Components

The buttons at the top of the inspector are the components of the object. Click one to jump to it, or press **Add** for another. The search also makes new components: type a name that does not exist yet. Enter adds the marked component, and Shift Enter keeps the search open for the next one.

- Drag a number sideways to change it, or click it to type. While you drag, Shift makes the steps ten times larger, and Alt ten times smaller, except for whole numbers. **Tab** goes on to the next value.
- The arrow next to a changed value sets it back to the default.
- Right-click a component to copy it with its values, paste it onto another object, or remove it.
- Drag a component by its name to change the order. A copy of a scene keeps the order of the scene.
- If several objects are selected, a change goes to all of them.
- Some components show a hint if something is missing, such as a body without a collider. The button next to it repairs that.

## Scenes

A scene is a file with objects, and every scene can have copies of others in it: a portal that is in every cave, or a player in every level. A copy is a link. Change the scene, and all copies change with it.

**Place one.** Drag a scene from the list of files into the scene, or onto an object in the list of objects to put it inside. Only a scene with exactly one object at the top can be placed, and no scene can be inside of itself. Everything that belongs together is therefore inside of that one object.

**Make one from objects.** **Make a scene from this** turns the selected object, with everything inside of it, into a new scene, and puts a copy where it was. If other objects point at something inside of it, move the reference or the object first.

**Change a copy.** The inspector shows the values of the scene. Change one, and only this copy has the new value. The arrow next to it takes the value of the scene again. Every copy has a position of its own, and can have more components than the scene. What is inside of a copy is changed in its scene, for all copies.

**Go to the scene.** Double-click a copy, or press **Open scene** in the inspector.

**Cut the link.** **Unlink from its scene** turns a copy into ordinary objects with the same values. Changes of the scene no longer reach them.

## Files

The folders of animations, pictures, sounds and fonts start closed, so that the scenes stay in sight. Click a folder to open or close it.

**Where is it used**, in the menu of a right click, lists the objects of all scenes that use a picture, a sound, a font, a scene or the components of a code file, the rows of tables that do, and the places in your code that name it. Look there before you delete something.

**+** above the list makes a scene, a component, a [table](tables.md), a file for other code, or a folder. Right-click a file to rename, copy or delete it, and drag it into another folder. **F2** renames the marked one, and **Delete** deletes it.

If you rename a component, it changes `main.rs`, all your code and all scenes. If you delete one, it first tells you what will change. Deleted files go to your trash, and **Ctrl Z** brings them back.

The menu of a level also has **Load in regions**, for [levels too large to be in memory all at once](objects.md#large-levels-in-regions).

Scenes are renamed, copied, moved and deleted in the same way, also a whole folder of them. A new name reaches their copies, the fields that lead to them, and `add_scene`, `open_level` and `open_level_with` in your code. Before a scene is deleted, the editor says who still needs it. A scene does not go to your trash, but **Ctrl Z** brings it back while the project is open. The menu of a scene also starts the game with it, as **Play this scene** does.

- The main scene keeps its name and place.
- A scene can only be in the folder `scenes` or a folder inside of it.
- A folder with scenes can only be renamed, moved or deleted while it holds nothing else.
- Names that differ only in upper and lower case count as the same.

## Pictures

**Add pictures, sounds, fonts or maps** copies PNG files into the folder `pictures` of your project. It is in the menu of the **+** above the files. You can also drag files from your file manager into the window. Or save them into the folder yourself: the editor finds them.

Drag a picture from the list into the scene to make an object with a [sprite](objects.md#sprite). A double click opens it in your drawing program. When you save it there, the scene and the running game show it at once.

A game can have any number of pictures, which take as much of the memory of the graphics card as they need. One picture can be as large as the card of whoever plays can hold. For a game that runs on every computer, keep each at 4096 pixels a side or less.

Click a picture to see how it is cut into frames, in place of the inspector:

![The frames and animations of a picture](../images/picture.png)

- **Columns** and **Rows** say how many frames there are. A row of three or more squares is cut by itself when you use it the first time.
- **Smooth** blends the pixels of drawn or painted pictures. Leave it off for pixel art. If all of your pictures should be smooth, turn it on in the [settings of the project](#settings) instead.
- **Sharp small** is for a picture that is often drawn smaller than it is, such as in a view that is zoomed far out. Usually the game then shows the mean of the pixels that fall on each pixel of the screen, so that nothing flickers. With this switched on it shows single pixels of the picture instead, which looks crisp in a still image but flickers as things move.
- **Edge** is for panels and buttons. So many pixels at each side keep their form when a sprite gets larger, and only what is between them is stretched. Then **Edge size** says how wide these sides are in the world.
- **Add** gives some of the frames a name, such as `walk`. Drag over the frames to choose them, and set how many are shown in a second, and whether they start over at the end.

The buttons **Solid**, **Kinds**, **Moving** and **Far out** above the frames are for pictures with [tiles](#maps).

All objects with the picture share this. Choose one of the names in their **Animation**, or [start it from a rule](code.md#change-the-animation).

You can rename pictures and animations at any time. All scenes and your code follow.

### Pixel art

A picture with large pixels only looks right if all of them are squares of the same size on the screen. For tiles of 16 x 16 pixels that are one square of the grid each:

1. Choose how many rows of pixels your game has, such as 180, in the [settings of the project](#settings) under **Rows of pixels**.
2. Switch on **Whole pixels** below it, and switch off **Smooth edges**.
3. Give the [camera](objects.md#camera) the **Height** 11.25, which is 180 divided by 16.

On a screen with 1080 rows, every pixel is then a sharp square of 6 x 6. Where the screen has rows left over, they stay black, and a wider screen shows more of the world at its sides.

This counts in the game that you [export](export.md). The panel **Game** in the editor always draws as many pixels as it has.

## Maps

A map is a grid that you paint with tiles. One large map is easier to make, and faster, than hundreds of small objects.

**Start one.**

1. Add a picture with all your tiles, and set its **Columns** and **Rows** so that every tile is a frame of its own.
2. Press **Add map of tiles** in the menu **Object**, and choose the picture in its component **Tiles**.
3. Press **P** and paint.

![A map while it is painted. The tiles are in the inspector on the right](../images/maps.png)

**Paint.** Choose in the inspector what you paint with: a [kind of tiles](#kinds-of-tiles), or tiles from the picture. Drag over several of them to paint them all at once. In a larger area, they repeat.

| Mouse | What it does |
|---|---|
| Left button | Paints |
| Right button | Erases |
| Shift and drag | Fills a rectangle, or empties it with the right button |
| Alt and drag | Takes tiles from the map, to paint a copy of them somewhere else |

The buttons above the tiles are the brush, the rectangle, a bucket that fills everything of the same kind, and the eraser. With the rectangle, you drag without Shift. A rectangle or a bucket fill can be of any size. If it has more cells than the computer has memory for, the editor says so and leaves the map as it was. Erasing with a rectangle works however large it is. A very large rectangle shows only its outline while you drag, and is painted when you let go. When painting takes a while, the editor shows how far it is, and **Stop** or **Escape** leaves the map as it was. **X** mirrors the tiles in the brush, and **R** turns them. The cells can also be [diamonds or hexagons](#isometric-maps-and-hexagons).

Each stroke is one step for **Undo**. **Esc** while you paint puts back what the stroke changed, and otherwise it ends painting. Choosing another tool ends a stroke and keeps what it painted. While a stroke goes on, and while a large step is still being painted behind its progress window, the panel **Game** keeps the scene from before it, so that painting a large map stays fast; what you painted reaches the game once, when the stroke and any such threaded painting have both ended — which can be after you let go of the button — and not with every step of the drag.

**Move it.** Click the map to select it, and then drag it. A map that is not selected stays where it is, so that you can drag over it to select what stands on it. To keep the mouse away from it entirely, use **Lock against the mouse**.

### Solid tiles

![The solid tiles of a picture in green, and a kind of tiles in blue](../images/tiles.png)

Click the picture in **Files**, and then **Solid**. Choose a form, and drag over the tiles that have it: whole tiles, halves, and slopes, also gentle ones that are two tiles long. A second click takes it away again. This counts for every map with the picture.

The forms at the end, which have a strong line at the top, only stop what comes from above. [Physics](physics.md#platforms-to-jump-through) says more about them.

**Outlines of colliders** (**C**) draws a green line around everything that is solid. Of a platform, only the side where something can stand is strong.

### Kinds of tiles

A kind is made of all tiles of a wall, or of a lake. When you paint with it, every tile finds its edges and corners by itself, and so do the tiles next to it.

Click the picture in **Files**, and then **Kinds**. **Add** makes a kind. Then tell it which tile goes where:

- **With a layout**, if your tiles are drawn as a block. Choose it, and click the upper left tile of the block in the picture.

| Layout | Tiles in the picture |
|---|---|
| **3x3** | The corners, the sides and the middle of a block |
| **4x4** | The same, with a last column for upright walls that are one tile thick, a last row for flat ones, and a single tile in the corner |
| **inside** | 2x2 tiles with the corners that go inward |

- **By hand.** Click the middle of a tile to add it, and then its edges and corners where the kind goes on. They are blue. The right end of a wall, for example, only goes on to the left.

If no tile fits exactly, the closest one is used, so a few are enough to begin with. If several fit, they are mixed, which makes a long wall less even. Rules also know the kinds [by their names](code.md#maps).

### Moving tiles

Water, lava and torches are tiles that show several frames in turn. All frames of a tile are in the same picture, each as far from the one before: next to each other, or below each other.

1. Click the picture in **Files**, and then **Moving**.
2. Say how many **frames** a tile has, how many tiles further the next one is (the **step**), and how many are shown in a second. If the frames of a tile are below each other, the step is as large as the number of **Columns**.
3. Drag over the first frame of all tiles that move this way. They are marked strongly, and their other frames weakly. A second click takes the mark away again.

Paint with the first frame. In the game, all tiles that are the same move at the same time, in every map with the picture. In a pause, they stand still.

### Tiles far out

Where a cell of a map is only a few pixels on the screen, such as in a view that is zoomed far out or with a camera that sees a very large level, a map is drawn as a small picture of its parts in which every pixel is the mean color of the tiles of one or more cells. Tiles fade into it, so that nothing jumps. That keeps very large maps fast, but one tile among many of another color is soon lost in such a pixel.

Click the picture in **Files**, and then **Far out**.

- **Stays visible.** Drag over the tiles that must not be lost, such as roads, rivers or walls. They keep at least half of their color in a pixel that has any of them in it. A second click takes the mark away again.
- **Color.** Choose a color, and drag over the tiles that have it far out, instead of the mean color of their pixels. A spot of the color shows which tiles have one. A second click with the same color takes it away again.

This counts for every map with the picture, in the scene and in the game.

### Isometric maps and hexagons

![An isometric map and one of hexagons, both while they are painted](../images/grids.png)

The cells of a map do not have to be squares. How they lie belongs to the picture, as its tiles are drawn for it.

1. Click the picture in **Files**, and set its **Columns** and **Rows** as for any other map.
2. Choose under **Cells** how they lie. Blue lines in the picture show where a cell is in each tile.
3. If your tiles are larger than their cells, such as a tree on a small piece of grass, **Sticks out** is on now. Look at the blue lines. If they do not go around the ground of the tile, change the numbers below: where the ground begins, and how large it is, in pixels from the lower left corner of a tile.
4. Click the map, and press **P** to paint. If it says that the cells are stretched, press **Fit**. That gives them the width and height that they have in the picture.

| Cells | How they lie | Column and row |
|---|---|---|
| **Squares** | Next to each other and above each other | To the right and up |
| **Isometric** | Diamonds, for a view from above at an angle. The whole map is a large diamond. | To the lower right and to the upper right |
| **Isometric in rows** | The same diamonds in rows, so that the whole map is a rectangle | To the right and up |
| **Hexagons in rows** | With a corner at the top. Every other row begins half a cell further right. | To the right and up |
| **Hexagons in columns** | With a flat side at the top. Every other column begins half a cell further up. | To the right and up |

In a map of diamonds, do not assume that cells with neighboring column and row numbers share a side: how the numbers lie depends on the grid. In **Isometric in rows**, for example, the cell (32, 20) shares sides with (32, 19), (32, 21), (31, 21) and (31, 19), while (33, 20) and (31, 20) in its own row touch it only at a corner. Paint roads and walls along the sides that cells actually share, and use `world.cells_beside` to ask the engine which cells those are.

Everything else works as in any map, with a few differences:

- **Solid.** A hexagon is solid as a whole, or a platform. In an isometric map, the forms lie flat on the ground.
- **Kinds.** A hexagon has six edges where the kind can go on, and no corners.
- **Brush.** **R** turns hexagons by a sixth. Isometric tiles cannot be turned, because they show only one side of what is on them.

What sticks out covers the cells behind it. If somebody walks through the map, put everything that stands on the ground into a second map with **By row** on, and turn on **By height** in its **Drawing** and in that of the player. Then the player goes behind one wall and in front of the next. The ground itself stays in the first map, with a lower **Order**.

If you see thin lines between the tiles, they come from the soft edges in the picture. Draw each tile one pixel larger than its cell on all sides, and set the ground to the part inside.

### Maps from Tiled and LDtk

A map that you drew in [Tiled](https://www.mapeditor.org) or [LDtk](https://ldtk.io) becomes an ordinary scene: maps of tiles, objects and pictures that you change like any other.

**Take it in.**

1. Open the menu of the **+** above the files, and press **Add pictures, sounds, fonts or maps**. Or drag the map file onto the window.
2. Choose the `.tmx` or `.tmj` file of Tiled, or the `.ldtk` file of LDtk. Its pictures and tilesets have to be where the map says they are.
3. The new scene opens: one for a map of Tiled, and one for each level of LDtk. The pictures of the tilesets are in `pictures`, with their frames, [solid tiles](#solid-tiles) and [moving tiles](#moving-tiles).
4. If something could not be taken over, a window lists it.

One step of **Undo** takes all of it back.

**Objects.** An object whose class (in LDtk, an entity whose name) is that of one of your scenes becomes a copy of that scene. An object of Tiled without a class counts by its name. So make a scene called `coin` with all that a coin does, and every object of the class `coin` is one, at its place. A rectangle gives the collider and the shape of the scene its size. Properties fill the fields of its components: `friction` fills **Friction** if just one component has it, and `collider.friction` says which one. An object without a scene becomes what it looks like:

| In Tiled | In Lindworm |
|---|---|
| Rectangle, ellipse, capsule, polygon | A [collider](objects.md#collider) that only notices touches. It is solid if its class is `solid`, or a property `solid` is on. |
| Line that is not closed | A [track](objects.md#track) that a follower can go along |
| Tile object | A [sprite](objects.md#sprite) with that tile |
| Text | A [text](objects.md#text) |
| Point | An empty object |

The entities of LDtk are rectangles. A field that refers to another entity fills a field that takes an object, a point fills a field that takes a place, which is its place in the level, and a list of points fills a track, such as a patrol.

**Read it again.** Change the map in Tiled or LDtk, save it there, open its scene here, and press **Read the map again** in the menu **Project**. Only what you did not change here follows the map:

- What you moved, changed or painted stays as you have it. The cells of maps count one by one.
- What you deleted stays deleted, and what you added stays.
- What is gone from the map goes away, unless you changed it.

Adding the same file again does the same. What the map said last time is in a file in the folder `imports`, so keep that folder with the project. Delete the file to take the map in anew.

**Not taken over:** terrain sets (the tiles stay as they were placed), fonts of texts, blend modes, background pictures and fields of levels of LDtk, animated tiles whose frames are not equally far apart or equally long, and solid parts of tiles that match no [form](#solid-tiles). The window says so when it happens. The values of IntGrid layers of LDtk become squares of their colors, which are solid.

## Sounds

**Add pictures, sounds, fonts or maps** also copies WAV and OGG files, into the folder `sounds`. Click one in the list to hear it. Its page shows how loud it is from start to end, and plays it again. Drag it into the scene to make an object that plays it.

You can rename sounds at any time too. [Sound and music](sound.md) has the rest.

## Fonts

A [text](objects.md#text) can use one of the fonts that every game has, or your own. **Add pictures, sounds, fonts or maps** also copies TTF and OTF files, into the folder `fonts`. Click one in the list to see how it looks. Drag it into the scene to make a text with it, or choose it as the **Font** of any text.

![A text with a font, colors, a picture and an outline](../images/text.png)

- The editor sees by itself whether a font is made of squares, as fonts for pixel art are. Its letters then stay sharp, and its page tells how many squares high a capital letter is. Such a font looks best if each square is as large as a pixel of your pictures.
- All other fonts are smooth in every size.
- Pull a text at its left or right side to choose how long its lines are. A corner makes the letters larger, and the lines stay the same.
- You can rename fonts at any time. All scenes and your code follow.

## Code

![The code of a component, next to the scene](../images/code.png)

**Ctrl S** saves and builds. Mistakes are marked in the code and listed under **Problems**. Click one to jump there, and open its details for the full text of the compiler.

F12, or Ctrl and a click, jumps to where a name in your code is made. If you prefer another program for writing code, use it. The editor takes over every file you save there. If you have unsaved changes in the same file, it asks which version to keep.

## Problems

**Problems** lists what the compiler reports, and mistakes in all your scenes: components and [fields](code.md#components) that no longer exist, values that no longer fit, a hinge that hangs on itself, a picture, a sound, a font, an animation or a scene that does not exist, a copy of a scene that cannot be placed, a [layer](physics.md#who-meets-whom) that nothing is in, and a scene file that is damaged. The rows of [tables](tables.md) are checked in the same way, and so is what stands in braces in a [translation](translations.md). Wrong names of pictures, sounds, animations, scenes, rows and [actions of the player](input.md) are also found in your code. Many of these come with a button that repairs them.

If you have more than one scene, a problem says which one it is in. Click it to go there.

## If something goes wrong

The editor keeps a copy of unsaved work and offers it the next time you open the project. A game that crashes or hangs does not take the editor with it.

## Projects of other versions

If a project was last opened with an older version of the editor, the editor asks whether to upgrade it, and lists what that would change. If you choose **Not now**, it asks again the next time.

An upgrade gives your code the new names of things that were renamed in the engine. If your code uses something that is gone, **Problems** says what to write instead.

The old version of every file that an upgrade changes stays in `.lindworm/before-upgrade`. **Undo upgrade** in the project menu brings them back. A file that you changed since then stays as it is.

If a project was last opened with a newer version, the editor warns you before you change anything. The version is in the `Cargo.toml` of the project.

An export from the command line and an [AI](ai.md) never upgrade a project. They only say that it can be.

Whatever opens a project makes its `Cargo.lock` fit the engine, without asking. If the project has other versions of the libraries that the engine uses, it gets the ones that the engine was tested with. Libraries that you added yourself keep their versions.

## Settings

**Ctrl ,** or the button with the gear opens all settings, also on the start screen. At the left are the pages, and the field at the top searches in all of them. Changes count at once.

![The page Project of the settings](../images/settings.png)

- **Project** is about the game that is open: its title, version and icon, the [language](translations.md) that you write it in, the window that it starts with, FPS caps, how many pixels are drawn, smooth or hard edges, smooth or sharp pictures, the background and gravity of everything that has none of its own, and what things do [far from the players](objects.md#far-from-the-players). These are in [`game.settings`](files.md#gamesettings). They are saved together with the scenes, and **Undo** takes them back.
- **Editor** has the theme and the volume of the editor.
- **Keys** lists every action with its key. Click a key, and then press the one that you want instead. If something else has it already, the window tells you what, and **Take it** moves the key over. The cross leaves an action without a key, and the arrow gives it its first key back.
- **Plugins** switches [plugins](#plugins) on and off, has the settings of each, and builds your own.

An arrow next to a value means that it is not the usual one. Click it to go back.

You can also search for a key, such as `Ctrl D`, to see what it does. These are only the keys of the editor. Those of your game are on the screen [Input](input.md).

While you write, letters and keys such as Ctrl C stay with the text, whatever else they do. Esc always closes what is open, and cannot be given to an action. Neither can Enter, Tab and the arrow keys by themselves.

All but the page **Project** is about the editor on your computer, and not about one project. It is in `~/.config/lindworm`, or in `%APPDATA%\lindworm` on Windows.

### Plugins

A plugin adds something to the editor. Its actions are in the menus, in the search and in the list of keys, like all others. If it has a panel, that opens in place of the inspector, and the cross closes it again.

The [theme editor](files.md#themes) comes with Lindworm. If a plugin makes a mistake, the editor switches it off, tells you, and goes on.

You can make plugins yourself, for all of your projects at once. [Making a plugin](plugins.md) shows how, step by step.

## All actions

These are the first keys. You can change them in the [settings](#settings).

### Project

| Action | Key | |
|---|---|---|
| **New project** | | Goes back to the start screen |
| **Open project** | Ctrl O | |
| **Save** | Ctrl S | Saves the scene and all code, and builds the game |
| **Export** | Ctrl E | Makes a game that runs without the editor |
| **New scene** | | Makes a [scene](objects.md#scenes), and opens it in a tab |
| **Add pictures, sounds, fonts or maps** | | Copies [PNG](#pictures), [WAV and OGG](#sounds), [TTF and OTF files](#fonts) into the project, and takes in [maps of Tiled and LDtk](#maps-from-tiled-and-ldtk) |
| **Read the map again** | | Brings the changes of the [map](#maps-from-tiled-and-ldtk) of the open scene |
| **Show folder** | | Opens the project in your file manager |
| **Undo upgrade** | | Brings back the files as they were before the last [upgrade](#projects-of-other-versions) |
| **Close project** | | |
| **Quit** | Ctrl Q | |

### Edit

| Action | Key | |
|---|---|---|
| **Undo** | Ctrl Z | Also brings back deleted files |
| **Redo** | Ctrl Shift Z | Ctrl Y works too |
| **Cut** | Ctrl X | |
| **Copy** | Ctrl C | Objects, or one component with its values |
| **Paste** | Ctrl V | |
| **Duplicate** | Ctrl D | Objects, files or lines of code |
| **Delete** | Delete | |
| **Select all** | Ctrl A | |
| **Select nothing** | Esc | Also puts a drawing tool away |
| **Settings** | Ctrl , | The theme, the sound, the keys and the plugins of the editor. See [Settings](#settings) |

### Object

| Action | Key | |
|---|---|---|
| **Add empty object** | Ctrl Shift N | It only has a place |
| **Add object inside** | | Inside of the selected one |
| **Add box** | | |
| **Add circle** | | |
| **Add text** | | |
| **Add camera** | | |
| **Add map of tiles** | | See [Maps](#maps) |
| **Add part of an interface** | Ctrl Shift I | A button, a slider, a list and so on. See [Menus and other interfaces](interface.md) |
| **Add effect** | | Fire, rain, sparks, a fade between levels and so on. See [Effects](effects.md) |
| **Rename** | F2 | |
| **Hide in the editor** | Ctrl Shift H | The game still shows it |
| **Lock against the mouse** | Ctrl L | It can no longer be clicked in the scene, for example a background |
| **Add component** | Ctrl Shift A | Finds built-in ones and yours, and makes new ones |
| **Make a scene from this** | | The selected object becomes a [scene](#scenes), with a copy in its place |
| **Unlink from its scene** | | Turns a copy into ordinary objects |

### Code

| Action | Key | |
|---|---|---|
| **New component in Rust** | | |
| **Find** | Ctrl F | |
| **Replace** | Ctrl H | |
| **Find in all code** | Ctrl Shift F | |
| **Go to line** | Ctrl G | |
| **Go to where it is made** | F12 | For the name at the cursor. Ctrl and a click do the same. |
| **Comment lines** | Ctrl / | Or removes the comment |
| **Move lines up** | Alt Up | |
| **Move lines down** | Alt Down | |
| **Close file** | Ctrl W | |
| **Open code in your own editor** | | It opens in the program your system uses for `.rs` files |

### View

| Action | Key | |
|---|---|---|
| **Show scene** | F1 | |
| **Show code** | F3 | |
| **Show input** | F8 | What the player can do, and [the keys for it](input.md) |
| **Show data** | F10 | Your [tables of data](tables.md) and [translations](translations.md) |
| **Show game** | F4 | |
| **Search for anything** | Ctrl P | Every action, scene, object, component and file |
| **Snap to grid** | N | |
| **Grid** | G | |
| **Outlines of colliders** | C | Shows what can touch what |
| **Another shape of window** | W | Shows menus as in a wide window, or as on a phone |
| **Zoom to selection** | F | |
| **Zoom to everything** | H | |

### Game

| Action | Key | |
|---|---|---|
| **Play or stop** | F5 | The whole game, from the main scene on |
| **Play this scene** | F7 | The scene that is open, with the main scene around it |
| **Freeze or play on** | F6 | |
| **Watch again** | Space | Shows a frozen run once more, without playing it |
| **Slow motion** | M | Playing and watching take four times as long |
| **One tick back** | , | |
| **One tick forward** | . | |
| **Ten ticks back** | Page Up | |
| **Ten ticks forward** | Page Down | |
| **To the start of the run** | Home | |
| **To the end of the run** | End | |
| **Previous event** | | The last line the game wrote to its log |
| **Next event** | | |
| **Saved runs** | | Lists the last runs, [yours and those of an AI](playing.md#runs-you-played-before) |
| **Mute the game** | | Turns its [sound](sound.md#in-the-editor) off and on, only in the editor |
| **Statistics** | F9 | Shows [how fast the game runs](playing.md#see-how-fast-it-runs): a little, then all, then nothing |
| **Keep progress between runs** | | Each run starts with what the last one [saved](code.md#save-progress), and with its settings and volumes, as in an exported game |
| **Forget the kept progress** | | The next run starts as if it was the first |
| **Build again** | Ctrl B | The editor also builds by itself after every change to the code |

### Help

| Action | Key | |
|---|---|---|
| **Documentation** | | Opens this manual in your browser |
| **Keys and mouse** | | Shows this list |
| **Report a problem** | | Opens the list of issues in your browser |

### Tools in the scene

| Action | Key | |
|---|---|---|
| **Select and move** | V | |
| **Draw a box** | B | Shift makes a square |
| **Draw a circle** | O | Shift makes it even |
| **Draw a capsule** | | From the button for more shapes, like the next four |
| **Draw a triangle** | | |
| **Draw a ramp** | | |
| **Draw a diamond** | | |
| **Draw a hexagon** | | |
| **Draw a free form** | D | [Corner by corner or by hand](#free-forms) |
| **Draw a line** | L | [Point by point or by hand](#lines) |
| **Write text** | T | |
| **Paint tiles** | P | Paints the selected [map](#maps), or the first one of the scene |
| **Erase tiles** | E | While you paint |
| **Mirror the tiles in the brush** | X | While you paint |
| **Turn the tiles in the brush** | R | While you paint |
