# The editor

[Install it](install.md) first. In a terminal, add the folder of a project to open it right away: `lindworm-editor path/to/game`.

![The editor with a frozen game. An enemy is selected, and a line shows the way it walked](../images/editor.png)

## The window

- **Objects** on the left lists what is in the scene. **Files** below it holds the code.
- The middle shows the **Scene**, your **Code**, or the running game under **Play**. Switch at the top, or with F1, F3 and F4.
- The **Inspector** on the right shows what the selected object is made of.
- The panel at the bottom has the **Problems**, the **Output** of the game, the **Timeline**, your last **Runs**, and what you **Find** in the code.
- The line at the very bottom tells what the keys do where you are now.

The highlights show what you are looking at. They have the color of your theme while you edit, are green while the game runs, and orange while it is frozen.

**Ctrl P** finds everything: actions, objects, components and files. If you remember only one key, take this one.

## Objects

**Make one.** Draw it with **B** (box), **O** (circle) or **T** (text), or press **+** above the list. The menu of the right mouse button puts it exactly where you clicked.

**Select.** Click it in the scene or in the list. Shift or Ctrl selects several, and so does dragging over an empty part of the scene. If objects cover each other, press the right mouse button and choose **Select what is below**.

**Change it with the mouse.** Drag the object to move it, a corner to change its size, and the circle above it to turn it.

| Held key | While you drag |
|---|---|
| Shift | Moves in a straight line, or keeps the sides equal while you draw |
| Alt | Moves a copy |
| Ctrl | Does not snap to the grid |

**Move the view.** Scroll to zoom, and drag with the middle mouse button. **F** shows the selection, and **H** shows everything.

**Sort.** Drag objects in the list to change their order, or onto another object to put them inside. The eye hides an object in the editor only, and the lock keeps the mouse from selecting it.

## Components

The buttons at the top of the inspector are the components of the object. Click one to jump to it, or press **Add** for another. The search also makes new components: type a name that does not exist yet.

- Drag a number sideways to change it, or click it to type. **Tab** goes on to the next value.
- The arrow next to a changed value sets it back to the default.
- Right-click a component to copy it with its values, paste it onto another object, or remove it.
- If several objects are selected, a change goes to all of them.
- Some components show a hint if something is missing, such as a body without a collider. The button next to it repairs that.

## Files

**+** above the list makes a component, a file for other code, or a folder. Right-click a file to rename, copy or delete it, and drag it into another folder.

The editor keeps the game in order while you do that. If you rename a component, it changes `main.rs`, all your code and the scene. If you delete one, it first tells you what will change. Deleted files go to your trash, and **Ctrl Z** brings them back.

## Pictures

**Add pictures** copies PNG files into the folder `pictures` of your project. It is in the menu of the **+** above the files. You can also drag files from your file manager into the window, but not on Linux with Wayland. Or save them into the folder yourself: the editor finds them.

Drag a picture from the list into the scene to make an object with a [sprite](objects.md#sprite). A double click opens it in your drawing program. When you save it there, the scene and the running game show it at once.

Click a picture to see how it is cut into frames, in place of the inspector:

![The frames and animations of a picture](../images/picture.png)

- **Columns** and **Rows** say how many frames there are. A row of three or more squares is cut by itself when you use it the first time.
- **Smooth** blends the pixels of drawn or painted pictures. Leave it off for pixel art.
- **Add** gives some of the frames a name, such as `walk`. Drag over the frames to choose them, and set how many are shown in a second, and whether they start over at the end.

All objects with the picture share this. Choose one of the names in their **Animation**, or [start it from a rule](code.md#change-the-animation).

You can rename pictures and animations at any time. The scene and your code follow.

## Code

![The code of a component, next to the scene](../images/code.png)

**Ctrl S** saves and builds. Mistakes are marked in the code and listed under **Problems**. Click one to jump there, and open its details for the full text of the compiler.

F12, or Ctrl and a click, jumps to where a name in your code is made. If you prefer another program for writing code, use it. The editor takes over every file you save there. If you have unsaved changes in the same file, it asks which version to keep.

## Problems

Not only the compiler reports problems here, but also the scene: components that no longer exist, values that no longer fit, a hinge that hangs on itself, a picture or an animation that does not exist. Wrong names of pictures and animations are also found in your code. Most of these come with a button that repairs them.

## If something goes wrong

The editor keeps a copy of unsaved work and offers it the next time you open the project. A game that crashes or hangs does not take the editor with it.

## All actions

### Project

| Action | Key | |
|---|---|---|
| **New project** | | Goes back to the start screen |
| **Open project** | Ctrl O | |
| **Save** | Ctrl S | Saves the scene and all code, and builds the game |
| **Export** | Ctrl E | Makes a game that runs without the editor |
| **Add pictures** | | Copies [PNG files](#pictures) into the project |
| **Show folder** | | Opens the project in your file manager |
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

### Object

| Action | Key | |
|---|---|---|
| **Add empty object** | Ctrl Shift N | It only has a place |
| **Add object inside** | | Inside of the selected one |
| **Add box** | | |
| **Add circle** | | |
| **Add text** | | |
| **Add camera** | | |
| **Rename** | F2 | |
| **Hide in the editor** | Ctrl Shift H | The game still shows it |
| **Lock against the mouse** | Ctrl L | It can no longer be clicked in the scene, for example a background |
| **Add component** | Ctrl Shift A | Finds built-in ones and yours, and makes new ones |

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
| **Show game** | F4 | |
| **Search for anything** | Ctrl P | Every action, object, component and file |
| **Snap to grid** | N | |
| **Grid** | G | |
| **Outlines of colliders** | C | Shows what can touch what |
| **Zoom to selection** | F | |
| **Zoom to everything** | H | |
| **Make your own theme** | | See [project files](files.md#themes) |

### Game

| Action | Key | |
|---|---|---|
| **Play or stop** | F5 | |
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
| **Select what is below** | | If objects cover each other. In the menu of the right mouse button. |
| **Select and move** | V | |
| **Draw a box** | B | Shift makes a square |
| **Draw a circle** | O | Shift makes it even |
| **Write text** | T | |
