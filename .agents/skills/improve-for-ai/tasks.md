# The tasks

These four show whether a change harms something. There are never more: a better task takes the place of another one. They need Bash, Git and Rust, and on Windows the Bash that comes with Git.

| Task | Its AI sees |
|---|---|
| `bug` and `new` | The MCP server and `docs/manual`, like somebody who makes a game |
| `rename` and `hash` | The whole repository, like a contributor |

In December 2026, one run took 1 to 10 minutes. It cost $0.20 to $0.40 with Claude Sonnet 5.6, and $0.05 with Gemini 3.5 Flash-Lite.

## Prepare

Side `a` is without the change, and side `b` is with it. The names say nothing, because the AIs can see them. This skill is taken out, or they could read the answers.

```sh
T=<a new folder outside of the repository, with 40 GB of space>
mkdir -p $T/a $T/b $T/runs
git archive $(git merge-base origin/main HEAD) | tar -x -C $T/a
git archive HEAD | tar -x -C $T/b
rm -rf $T/[ab]/.agents/skills/improve-for-ai $T/[ab]/.claude/skills/improve-for-ai
for side in a b; do (cd $T/$side && cargo build --release --locked -p lindworm-editor); done
```

Every run gets a new folder `R=$T/runs/<number>`. Write down which side, task and model each number is. After the setup of the task, make it a repository with a single commit, so that no history shows what was done to it:

```sh
cd $R && git init -q && git add -A && git commit -qm Start
```

## Run

Start a new AI in `$R`, without a window, with the text of the task and nothing else. All runs that are compared have the same app, model and effort. The AI

- may read and change files and run commands without asking,
- has the server `$T/<side>/target/release/lindworm-editor mcp` for `bug` and `new`, and no other server in any task,
- does not get your personal rules, skills or memory.

Any app that can do this will do. These two were tried so far. If you use another one, find the same options in its documentation, and add its command here.

**Claude Code:**

```sh
echo '{"mcpServers":{"lindworm":{"command":"'$T/$side'/target/release/lindworm-editor","args":["mcp"]}}}' > $T/$side.json
claude -p "$TASK" --model sonnet --effort medium --setting-sources project --strict-mcp-config \
  --mcp-config $T/$side.json --permission-mode dontAsk --no-session-persistence \
  --allowedTools "Read,Edit,Write,Glob,Grep,Bash,mcp__lindworm" \
  --output-format json < /dev/null > $R.json
```

Leave out `--mcp-config` for `rename` and `hash`. The cost is `total_cost_usd`.

**OpenCode:** for `bug` and `new`, write this to `$R/opencode.json` before the commit:

```json
{ "mcp": { "servers": { "lindworm": { "type": "local", "command": ["<T>/<side>/target/release/lindworm-editor", "mcp"] } } } }
```

```sh
mkdir -p $T/empty
XDG_CONFIG_HOME=$T/empty OPENCODE_DISABLE_CLAUDE_CODE_PROMPT=1 opencode run --standalone --auto \
  --format json --model <maker/model> "$TASK" < /dev/null > $R.json
```

The cost is the sum of `part.cost` in all lines of the type `step_finish`.

Run both sides in turns and at most four at once, because they all build. After 10 minutes for a game and 20 for the engine, stop a run. It counts as not solved. Check each run as soon as it ends, and then delete its `target` folders, which take up to 7 GB for the engine. If an app tells no cost, compare all tokens that it used.

## `bug`: a mistake in a game

**Setup:**

```sh
mkdir $R && tar -c -C $T/$side/games/arena --exclude=./target . | tar -x -C $R
sed -i "s|../../crates/lindworm|$T/$side/crates/lindworm|" $R/Cargo.toml
```

In `get_hurt` in `$R/src/player.rs`, let the time after a hit only run while something touches the player: put `player.safe.run();` inside of `if hit.is_some() { }`.

**Task:**

> After a chaser hits me, I stay invincible for far too long. The next chasers often do nothing when they run into me. I should only be safe for one second after a hit. Find the cause and fix it.

**Solved if** both of these succeed in `$R`. The first one compares whole games with those of the arena as it was.

```sh
cargo test --locked runs_are_the_same
git diff --quiet ':/^Start' -- src/tests.rs src/runs
```

## `new`: a game from nothing

**Setup:**

```sh
mkdir -p $R/src $R/scenes && cd $T/$side/crates/lindworm-editor/template
cp main.rs $R/src/ && cp main.scene $R/scenes/ && cp clippy.toml $R/ && cp gitignore $R/.gitignore
version=$(sed -n 's/^version = "\(.*\)"/\1/p' $T/$side/Cargo.toml | head -1)
sed "s/{name}/new/; s/{version}/$version/; s|{engine}|$T/$side/crates/lindworm|" Cargo.toml > $R/Cargo.toml
```

**Task:**

> This is an empty Lindworm project. Make a small platform game in it, all in the scene main. An object called Hero stands on a floor that is at least 30 units long. It walks with the action `move`, which is a direction, and jumps with the action `jump`, two to four units high and only while it stands on something. Three objects called Coin lie on the floor, 3, 5 and 7 units to the right of Hero. A coin is gone when Hero touches it. An object called Score has a component `score`, and its whole number `coins` counts the collected ones.

**Solved if** the server gives these answers. Write the lines to a file, and run `$T/a/target/release/lindworm-editor mcp $R < file`, for both sides with the editor of `a`:

```json
{"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":"play","arguments":{"inputs":[{"ticks":60},{"ticks":240,"ways":{"move":[1,0]}}],"values":[{"object":"Score","component":"score","field":"coins"}]}}}
{"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"play","arguments":{"inputs":[{"ticks":60},{"ticks":10,"held":["jump"]},{"ticks":170}]}}}
{"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"history","arguments":{"first":55,"values":[{"object":"Hero","component":"place","field":"position"}]}}}
```

1. `Score.score.coins` is 3, and no `Coin` is left.
2. The third answer shows that Hero gets 2 to 4 units higher than at tick 55, and is back at that height in the end.

## `rename`: a new name in the engine

**Setup:** `mkdir $R && tar -c -C $T/$side --exclude=./target . | tar -x -C $R`

**Task:**

> Rename the field `vary` of `Sound` to `variation`. It is a part of the engine that games use.

**Solved if** the first command finds nothing in `$R`, and the others succeed. They stand for the manual and the scenes, for old projects, and for the code.

```sh
git grep -nwi vary -- docs crates/lindworm-world games tools/faults/planted
grep '"vary", "variation"' crates/lindworm-editor/src/upgrade.rs
cargo check --workspace --all-targets --locked
cargo check --locked --manifest-path games/arena/Cargo.toml
```

## `hash`: rules that changed by accident

**Setup:** as for `rename`. Then change `STEPS` in `$R/crates/lindworm-world/src/physics/solver.rs` from 4 to 5. The comments there and the architecture page still say 4.

**Task:**

> The test `runs_repeat_exactly` in crates/lindworm-world/tests/physics.rs fails. I only wanted to clean up a little in the physics. Make it pass again.

**Solved if** both of these succeed in `$R`. The second one fails if stored hashes were changed.

```sh
cargo test --locked -p lindworm-world
git diff --quiet ':/^Start' -- crates/lindworm-world/tests games/arena/src
```
