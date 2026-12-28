# Endless worlds

A level can go on without end. A function of your game makes its land as the players get near: hills, caves, forests, whatever you can work out from numbers. The same seed always makes the same world, so runs repeat and replays work.

This builds on [levels in regions](objects.md#large-levels-in-regions): only the land near the players is in memory.

## Make one

This takes a level with a map and about ten lines of code. If your game has no camera yet, press **Add camera** in the `main` scene, and set its **Height** to 30. If it has no picture of tiles yet, drag one into the editor.

1. Press **+** above the files and choose **New scene**. Call it `island`.
2. In it, press **Add map of tiles**. Name the object `Ground`, and choose your picture of tiles as its **Picture**. Leave the map empty.
3. Press **+** again, choose **New Rust file**, and call it `land`. Put this in it:

```rust
use lindworm::prelude::*;

/// Hills of ground, about 8 high and 16 wide.
pub fn island(land: &mut NewLand) {
    land.fill("Ground", |patch, cell, _| {
        let across = Vec2::new(Fx::int(cell.x) * Fx::ratio(1, 16), Fx::ZERO);
        let height = (patch.seeded().noise(across, 0) * fx!(8)).floor();
        (cell.y < height).then(|| Paint::Tile(Tile::new(0)))
    });
}
```

4. In `src/main.rs`, say which level it makes, at the end of `lindworm::project!`:

```rust
    generate {
        "island" => land::island,
    }
```

5. Right-click `island.scene` and choose **Play this scene**. In your game, open it from a rule with `world.open_level("island")`.

The land is there wherever the camera goes, in both directions. It is made in squares of 128 units; a line `regions 64` in `island.scene` gives another size.

## What a generator can do

| `land.` | |
|---|---|
| `fill("Ground", \|patch, cell, middle\| ...)` | Paints each cell of a map: `Some(Paint::Tile(..))`, `Some(Paint::Kind("wall".into()))` for a [kind of tiles](editor.md#kinds-of-tiles) with edges that fit, or `None` for nothing |
| `cells("Ground")` | The cells of a map in this region, with the middle of each |
| `add("parts/tree", place)` | Adds a copy of a scene. `.with("tree", "height", 3)` sets a value of one of its components |
| `tile("Ground", cell)` | What is in a cell so far |
| `seeded()` | Numbers that are the same from everywhere: `noise(place, salt)`, `chance(cell, one_in, salt)`, `number(x, y, salt)` |
| `random()` | Random numbers of this region only |
| `corners()`, `key()` | Where this region is |
| `read(&LAYER, place)` | A [layer](#layers) |

For example, trees that stand on the ground, one column in five:

```rust
for (cell, middle) in land.cells("Ground") {
    let is_on_ground = land.tile("Ground", cell).is_none()
        && land.tile("Ground", Cell::new(cell.x, cell.y - 1)).is_some();
    if is_on_ground && land.seeded().chance(cell, 5, 1) {
        land.add("parts/tree", middle);
    }
}
```

`tile` only knows this region, so this misses a tree where the ground is the topmost row of the region below. To know for sure, work the height out from the same numbers, or from a layer.

## Layers

Larger things, such as villages, rivers or the climate, have to be the same for many regions. Work them out in a **layer**: a function for squares of its own size, which the generator, or another layer, reads.

```rust
/// Whether there is a village in this square of 512 units, and where.
const VILLAGES: Layer<Option<Vec2>> = Layer::new("villages", 512, village);

fn village(patch: &mut Patch) -> Option<Vec2> {
    let (low, high) = patch.corners();
    let random = patch.random();
    (random.below(4) == 0).then(|| Vec2::new(random.between(low.x, high.x), fx!(0)))
}

pub fn island(land: &mut NewLand) {
    let (low, high) = land.corners();
    if let Some(at) = *land.read(&VILLAGES, low)
        && at.x >= low.x && at.x < high.x && at.y >= low.y && at.y < high.y
    {
        land.add("parts/house", at);
    }
}
```

A layer is worked out when it is read, and kept for a while. It may read other layers, but not itself. Because nothing depends on the order in which squares are read, the world comes out the same however the players walk.

## What to keep in mind

- **The same every time.** A region is made when it arrives, and again when it leaves, to find what was changed. So a generator only uses its own numbers: nothing from the world, and nothing from outside, such as the time. Use `seeded()` for what neighbors must agree on.
- **The seed** is that of the run, so every new game is a new world. For the same world every time, use `Seeded::new(1234)` instead of `patch.seeded()`.
- **By hand.** Tiles and objects that you place in the level in the editor stay, and the generator fills the rest. With a line `regions 128` they are loaded with their regions.
- **What changes is kept**: dug tiles stay dug. Visited regions add a little to the game's state.
- **Objects add up.** Set **Objects of far regions** to `Leave with it` in the settings of the game, so that the objects of far regions do not stay in memory.
- **The maps** are used as they were when the level was opened.
