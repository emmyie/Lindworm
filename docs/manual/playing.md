# Playing and looking back

The editor records every run while you play. You can go back to any moment, look at every value, change something, and see the same moment again with the change.

## Play

**F5** starts the game, and stops it again. While it runs, it gets your keys, and the mouse too if it has a [crosshair](input.md#a-crosshair-instead-of-the-arrow). **F6** freezes it and lets it go on.

You play what is in the editor right now, even if the scene is not saved. If the code has mistakes, you play the last version without them.

## Go back

Freeze the game, and look at the **Timeline**:

![The timeline of a frozen game, with marks for each caught star and the values of the selected one](../images/timeline.png)

- **Drag** along the timeline to see any moment. The keys `,` and `.` go one tick back or forward, **Page Up** and **Page Down** ten, and **Home** and **End** to the start and the end. A second has 60 ticks.
- **Space** shows the run again from there, and stops it. **M** makes it four times slower. Slow motion also works while you play, with the button in the timeline.
- **White marks** are the lines your rules wrote with `world.log.write`. Move the mouse over one to read it, and use the buttons to jump from one to the next. The tab **Log** lists all of them, also only those with a certain word. Click a line to see its tick.
- **Select an object** to see how its values changed over time. The game shows the path it took. This works for objects that are already gone, too.
- The inspector shows all values under **Now**. Those that changed in this tick are marked, together with what they were before. If the object comes from another scene, its name is next to it. Click it to go to the values that the object starts with. This also works for objects that rules added, as long as they still have the name from their scene.
- **Play on from here**, or F6, goes on from the moment you see, as a new run.

## Runs you played before

The editor keeps your last 20 runs in the project. Click one under **Runs** to watch it again. Freeze it to look at any moment, just like after playing it. If you play on from there, you get a new run, and the old one stays. A run that cannot be read stays in the list, with the reason.

A run is repeated with the code and the engine of today. If you changed a rule since then, or use another version of Lindworm, it can go differently, and the editor says so when you open it. An AI that looks at it is told the same. Runs of Lindworm 0.1.8 and older do not say which version made them. The version is the number of a release, so a change of the engine between two releases is not noticed.

An AI that [works on your game](ai.md) finds your runs there, and its own are in the same list.

To keep a run for good, point at it and click **Keep it for a test**. It becomes a file of your project, and a [test](code.md#repeat-a-run-in-a-test) can repeat it. Click the file to watch it.

## Change something

The game does not have to stop for a change:

- **Code:** change a rule and press **Ctrl S**.
- **Scene:** move an object, or change a value in the inspector under **At the start**.

The editor then starts the game again in the background, presses the same keys at the same ticks, and shows you the same moment. For most runs, this takes a fraction of a second. For a long one, the line at the bottom shows how far it has come.

This makes it easy to get a jump right, for example. Jump once, freeze, go back to the middle of the jump, and change the gravity until the path looks right.

The result can also be a different one. If the change makes the player miss a platform, the rest of the run is about a player who fell.

## When the game stops by itself

If a rule makes a mistake that Rust notices, such as using an object that is gone, the game freezes at that tick. You see the message, the system and the line of code. Go back a few ticks to see how it came to that, correct the code, and press **Ctrl S**. The run is repeated, and goes on if the mistake is gone.

If a rule never ends, the editor stops the game after a few seconds and tells you in which tick it happened. The same goes for a game that ends by itself. What it printed stays under **Output**, and the last lines are saved with the run, so an AI can read them too.

## Why this works

A game is only allowed to change through its rules, its random numbers and your keys. A controller counts as keys too. The random numbers come from the run itself, so the same keys always give the same game. [Determinism rules](../DETERMINISM.md) lists what rules have to avoid for this, and [Architecture](../ARCHITECTURE.md) shows how it is built.

If a run ever comes out differently the second time, that is a bug in the engine or in a rule. The editor compares while it draws the graphs of an object, and tells you under **Problems** that the run does not repeat, and from about which tick on. Mostly, a rule keeps something [outside of the world](code.md#keep-every-value-in-the-world). [Please report it](https://github.com/emmyie/Lindworm/issues) if it is the engine.
