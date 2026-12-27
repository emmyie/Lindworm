# How Lindworm is tested

Lindworm promises that the same game, with the same start and the same inputs, always goes the same way. Looking back in time, repeating a run and [working with an AI](manual/ai.md) depend on that. This page says how it is checked, how the checks are checked, and what nobody has checked.

No test can show that there are no bugs. What tests can show is which kinds of bugs they notice, and that is what this page is about.

## What runs, and when

| When | What |
|---|---|
| Every pull request | All tests on Linux, the rules also as WebAssembly, the lints, also of the code for Windows, a search of the rules for what differs between computers, and an export of a game for each system |
| Every change of `main`, and so every release | All tests and an export on Windows |
| Before every release | All of that, and every [planted fault](#planted-faults) |

The [determinism rules](DETERMINISM.md#how-each-rule-is-tested) list the check for each rule. These are the main kinds:

- **Known answers.** Math and random numbers are compared with results that were worked out in another way, by hand or by another program.
- **The slow way.** Whatever is there to be fast is compared with the simple way that looks at everything, with thousands of random changes in between.
- **The same run in other ways.** A run is played again after going back, next to another run, from a state in which all shortcuts were worked out anew, and after wrong guesses about the inputs. Every tick has to be the same.
- **The same run on other systems.** Stored hashes of two whole games are compared on Linux, on Windows and as WebAssembly, for every tick. If one differs, the test names the tick and the part of the state.
- **Two to four players over a bad connection.** Messages come late, twice, in another order or not at all. All players have to end with the same state as a run without a network. Lindworm has no networking yet. This checks that the rules are ready for it.
- **Random play.** Random inputs look for a state that breaks a rule of the game.

## Planted faults

How would anybody notice if the tests themselves were bad? By breaking the engine on purpose. A program plants one fault at a time, such as a random number that is not part of the state, and runs the test that should notice. If it passes, the test is not good enough.

| What it breaks | Faults | One of them |
|---|---|---|
| [The checks themselves](../tools/faults/planted/checks.txt) | 9 | The check for shortcuts works out nothing anew |
| [Scenes, saved runs and files of older versions](../tools/faults/planted/files.txt) | 18 | Numbers are written with four decimals |
| [Particles, tweens and the change between levels](../tools/faults/planted/effects.txt) | 26 | Particles in the world fly on while the game is paused |
| [Even pictures, slow computers, and how long everything takes](../tools/faults/planted/frames.txt) | 15 | Two quick presses are one long one |
| [What the hash of the state covers](../tools/faults/planted/hashes.txt) | 24 | The hash forgets the random numbers |
| [Going back in time](../tools/faults/planted/history.txt) | 16 | The timeline shows a state of a run that was cut |
| [Keys, mouse and controllers](../tools/faults/planted/inputs.txt) | 13 | Sticks count although a key is held |
| [Menus and other interfaces](../tools/faults/planted/interface.txt) | 7 | Rules notice the keys of a player who writes a name |
| [Changing the level and starting again](../tools/faults/planted/levels.txt) | 8 | A new level keeps the touches of the old one |
| [Lifts, platforms, layers, and what is on a line](../tools/faults/planted/lifts.txt) | 14 | Whoever stands on a lift is always a tick behind |
| [What is hidden, in front, far away or moving](../tools/faults/planted/looks.txt) | 22 | A trail is gone at once with its object |
| [The index that makes `near` fast](../tools/faults/planted/near.txt) | 32 | The index does not ask for changed places |
| [Numbers, vectors and angles](../tools/faults/planted/numbers.txt) | 20 | A product is rounded down and not to the nearest |
| [What happens first](../tools/faults/planted/order.txt) | 13 | The free places for new objects are taken from the other end |
| [Pictures and sounds](../tools/faults/planted/outside.txt) | 6 | The mouse of the rules shakes with the picture |
| [How things fall, hit, rest and hang](../tools/faults/planted/physics.txt) | 24 | There is no top speed |
| [What the editor and a running game tell each other](../tools/faults/planted/pipe.txt) | 12 | A message that was cut off is read as far as it goes |
| [Differences between systems](../tools/faults/planted/platforms.txt) | 8 | The rules do something else on Windows |
| [Several people at one computer](../tools/faults/planted/players.txt) | 19 | The menu of one player also listens to the others |
| [Random numbers](../tools/faults/planted/random.txt) | 5 | A very wide range uses up two random numbers |
| [Failed runs that are made shorter](../tools/faults/planted/shorten.txt) | 4 | A shorter run that only breaks a check takes the place of a crash |
| [Pauses, timers and music](../tools/faults/planted/time.txt) | 8 | A pause begins in the middle of a tick |
| [Ways around walls, and walkers that get past each other](../tools/faults/planted/ways.txt) | 8 | A wide walker squeezes through a narrow door |
| [Ropes, and the motors, limits and breaking of hinges and rails](../tools/faults/planted/joints.txt) | 6 | The force of a motor has no limit |
| [What rests far from all players, and levels loaded in regions](../tools/faults/planted/resting.txt) | 5 | A new object rests because the one that had its place did |
| **All** | **342** | |

The tests notice all of them.

You can read [every fault with its code](../tools/faults/planted), and [plant them yourself](../tools/faults/README.md). The [Faults workflow](https://github.com/emmyie/Lindworm/actions/workflows/faults.yml) shows the results on GitHub's computers. A release is only published if all of them are noticed, and its notes say how many there were.

### What they found

The first 163 faults were planted in December 2026, against all tests that existed then. The tests on Linux noticed 137 of them. The other 26:

- One was noticed by the tests as WebAssembly, and two by other checks: Clippy refuses math with floats, and a search of the source notices rules that are built with the standard library.
- One only made something slower.
- 22 were noticed by nothing. The engine did all of these things right, but no test would have told if that had changed.

Of the 137, 40 were noticed only because a stored hash was another one. Such a test tells that something changed, but not that it was right before.

Each of the 22 has a test now, and so does the slow one. Some of them:

| Fault | Why nothing noticed |
|---|---|
| Subtracting a vector from another with `-=` adds it | Nothing used `-=` on a vector and looked at the result |
| There is no top speed | Nothing in the tests got that fast |
| A sound from the left is heard on the right | The mixer was tested, but not what is given to it |
| After a cut in the timeline, old states come back when the new run is a minute longer | The random tests never played on for so long |
| The check for hidden values plays two games one after the other, and not in turn | The planted value was noticed either way |
| A run that ends too early counts as the same | Every test compared runs of the same length |

The last two were faults in the checks themselves. The faults since then came with new parts of the engine, such as the index that makes `near` fast.

## What is not checked

- **Processors of phones and other ARM computers.** All computers that run the tests have an x86-64 processor. The web build is another kind of program, but on the same processors.
- **Rules that are wrong in the same way everywhere.** If a ball bounces too high on every computer, all hashes agree. Only the tests that know the right answer notice this, and those cover far fewer cases.
- **Faults that nobody thought of.** The planted faults were chosen by hand, for what this engine promises. All of them being noticed does not mean that every possible fault is.
- **How it looks and sounds.** Tests check numbers such as places, volumes and which side a sound comes from. Whether a picture looks right is up to someone who looks at it.
- **Real networks, because there are none in the engine yet.**
- **Real controllers and graphics cards.** The tests run without them.
- **Games for days on end.** The longest tests are minutes of game time.
- **Two different states with the same hash.** With 64 bits this is very unlikely, but possible.
