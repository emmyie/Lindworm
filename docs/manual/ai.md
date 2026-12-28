# Working with an AI

An AI can work on your game together with you. It can play the game by itself, look at every moment of a run, change the scene, and find out why something goes wrong. Your runs help it the most: play until the bug happens, then tell the AI about it.

## Connect it

The editor contains an MCP server. That is a program that gives an AI tools to use. Any AI app that supports MCP on your computer can start it. The AI works on a project that exists, so make a new one in the editor's start screen first.

Run the line for your app once in a terminal, with the path to your editor:

| App | Command |
|---|---|
| Antigravity | `agy mcp add lindworm -- /path/to/lindworm-editor mcp` |
| Claude Code | `claude mcp add --scope user lindworm -- /path/to/lindworm-editor mcp` |
| Codex | `codex mcp add lindworm -- /path/to/lindworm-editor mcp` |
| GitHub Copilot CLI | `copilot mcp add lindworm -- /path/to/lindworm-editor mcp` |
| OpenCode | `opencode mcp add --global lindworm -- /path/to/lindworm-editor mcp` |

Then start the app in the folder of your game. If you start it somewhere else, it works on the project that you opened last in the editor.

**Any other app** that supports MCP works as well. Some have a window where you enter a command and its arguments. The command is the path to `lindworm-editor`, and the arguments are `mcp` and the folder of your game. Others read a file, which mostly looks like this:

```json
{
  "mcpServers": {
    "lindworm": { "command": "/path/to/lindworm-editor", "args": ["mcp"] }
  }
}
```

The editor does not have to be open. If it is, you see what the AI does right away.

## Find a bug together

1. Play until the bug happens, and freeze or stop the game. The editor [saves the run](playing.md#runs-you-played-before).
2. Tell the AI what went wrong, for example: "In my last run I walked through the wall at the end."
3. It follows the values in your run to find the cause, changes the code or the scene, and repeats your run to check.
4. Watch its runs under **Runs**, or play again yourself.

## What it can do

| Tool | What it does |
|---|---|
| `project` | Builds the game, and lists the components, the objects of all scenes, the [tables of data](tables.md), what is missing in each [language](translations.md), code files, pictures, sounds, fonts, runs, the actions of the player and everything that is wrong |
| `edit_scene` | Adds, changes and removes objects, components, values and whole scenes, also in many scenes at once, places copies of scenes, paints [maps](editor.md#maps), finds the [outline of a picture](editor.md#free-forms) for a collider, fills [tables](tables.md), [translates](translations.md) what the game says, cuts pictures into frames and tiles, also for [isometric maps and hexagons](editor.md#isometric-maps-and-hexagons), adds [buttons, sliders and other parts of menus](interface.md#the-parts) and ready-made [effects](effects.md), takes in [maps of Tiled and LDtk](editor.md#maps-from-tiled-and-ldtk), and sets the [keys of the player](input.md) |
| `play` | Plays the game with its [actions](input.md), the keys and the mouse, much faster than you could, also as [several players](players.md) at once. It can click on a button of a [menu](interface.md) by its name, and write a text. It can start in any scene, as **Play this scene** does. It can also repeat a run and say from which tick on, and in which components or other parts of the state, it goes differently now, go on from any tick of it, or play many games in a row with a [bot](code.md#bots) and tell how chosen values ended in them. It tells when one of your [checks](code.md#checks) does not hold, and on request how long each rule took. It can try out changes to the scenes without saving them, and keep a run for a [test](code.md#repeat-a-run-in-a-test) |
| `look` | Shows one tick of a run, with all values and what is heard, or how the game starts with a scene as its level |
| `history` | Shows how values and the number of objects changed during a run, and finds the ticks where something was true, such as a health below 20. It follows a name from level to level |

The tools also know the components you write yourself.

While a game runs, several objects can have the same name, for example in two copies of a scene. The AI then tells them apart by their path, such as `levels/cave/Way out/Sign`: the level and the copy that the object came with, and its name.

To react to what happens in the game, the AI writes a [bot](code.md#bots). You can ask for one, for example: "Write a bot that plays to the end, and tell me how often it wins in 40 games." To look for mistakes, let it play with the bot `random`, which presses anything. The first games that crash or break a [check](code.md#checks) are saved, so that you can see what happened. They are made as short as they can be first.

The AI changes your code as files, which most AI apps for programming can do. An app that cannot do this can only change the scene.

## What you should know

- **Changes to the scene** appear in the open editor, and you can undo them there. If you have changes that are not saved, yours stay, and the editor asks which ones to keep when you save.
- **Code** is only safe if you can go back. Keep your project in Git, and commit before you let an AI change a lot.
- **There is no limit** on how long a game it plays, how many games or how many cells it paints at once. A long call says how far it is, and you can stop it in the AI app. A change that is stopped saves nothing.
- **Looking again is quick.** The server keeps the game of the last `look` or `history`, so that more questions about the same run do not repeat it from the start. Changed code or a changed run is noticed. The game ends after 10 minutes without a question, and takes up to a few hundred MB until then.
- **What the AI app sends away** depends on the app. The server itself does not use the internet, apart from cargo, which downloads what your game needs to build.
