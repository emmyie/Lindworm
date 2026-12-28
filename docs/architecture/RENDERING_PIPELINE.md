# Rendering pipeline

How a tick of the rules becomes pixels, who owns each step's data, and when it is built again. [The research](../research/RENDERING_PIPELINE_RESEARCH.md) says why it is built this way, and [the benchmarks](../testing/RENDERING_BENCHMARKS.md) what it costs.

## What was wrong before

The rules and the simulation were fine to draw from. The problem was that almost nothing on the way to the screen was kept between frames:

- **A map had no lasting render data.** Every visible cell became a shape again in every frame. A zoomed-out isometric map of 4096 x 4096 cells made 1.3 million shapes in 76 ms, each frame.
- **Everything was converted and uploaded again**, because shapes were turned into pixels on the processor, so any movement of the camera changed every number.
- **The two ticks that a frame blends were matched again in every frame**, with a copy of every item.
- **The window cache of charts and the cut of large maps did work that grew with the whole map**, not with what changed.
- **Every item asked for memory of its own.** The name of a picture or a font and the corners of a shape were copied for each item that showed them, and every text was laid out again in every frame.

The sprite path (one shape per sprite per frame) was kept, because it was not one of these: its cost grows with what is on the screen, and that changes every tick anyway.

## The way of a frame

```
rules thread, once per tick                     window thread, every frame
───────────────────────────                     ──────────────────────────
World ──step──▶ World
World ──Picture::of──▶ Picture                  Scenery pair ──Blend──▶ mixed Scenery
Picture ──link::picture──▶ Scenery ──handover──▶  ──paint_kept──▶ Canvas (shapes + tiles)
                                                  Canvas ──Painter──▶ GPU
```

| Data | Owned by | Lives | Built again when |
|---|---|---|---|
| `Scenery` of a tick | `Seen` (player), two kept | until the next but one tick | every tick |
| Mixed scenery | `Blend` (player) | reused buffer | copied once per new pair of ticks; only places are written per frame |
| Matching of items between two ticks | `Blend` | the same | once per pair of ticks |
| Window of a map (`Field`: which tile is in which place) | `Fields` in `Pictures` (player) | until a frame does not use it | the map changes (only the changed chunks are written), or the camera leaves it (what both windows show is copied) |
| Looks of the tiles of a map (`Tiles::looks`) | the canvas | one frame | every frame, a few dozen shapes |
| Textures of windows and looks | `TilePainter` (renderer) | until a picture does not draw them | the field has another version; looks and placing only when they differ |
| Charts (small pictures of far maps) | `Charts` in `Pictures` | while shown, up to 16,384 | a chunk in them changes |
| Atlases of pictures and letters | `Pictures`, `Fonts` | the program | a picture changes, or a new letter is needed |
| Shapes of sprites, texts, particles | the canvas | one frame | every frame |
| Names of pictures and fonts, corners of a form | shared by the items of one picture | as long as the picture lives | once for each name, and for each form and way of mirroring |
| Layout of a text (letters in lines) | `Layouts` in `Fonts` (player) | while the text is shown, and one frame more | the text, its font or its width changes |
| Light textures for glow | `Bloom` (renderer) | while their size is used | the window or a viewport changes size |

## Maps

A map is drawn from a **window**: the rows and columns, as they lie on the screen, around what the camera sees. Rows and columns are added in blocks of 32, so a camera that moves a little sees the same window. Every kind of grid fits this, because all of them have their cells in rows on the screen (isometric diamonds too).

- The window is a `u32` texture with one number per place: which look is there, or 0.
- The looks are ordinary `Shape`s for one cell at the middle of the world, so tiles are drawn with the same fragment shader as everything else.
- `tile_vertex` in `shapes.wgsl` finds the cell of each place from whole steps (quarter cells), so a cell is at exactly the same spot whatever else is in the window, and places the look there. Six vertices per place, no vertex buffer.
- Maps whose rows stand between other things (`by_row`) draw ranges of rows of the same window between the sprites, so units still walk behind walls.
- Far out, the charts fade in and the tiles fade out, as before.

A changed map writes only the changed chunks into the window. A window that moved copies the shared part and looks up only the new strip. Chunks that are wholly inside are written from a table of offsets, without grid maths per cell.

Invalidation is by identity, not by watching edits: a `Field` has a lasting id and a version that changes with every write, and maps are compared by the chunks they share. Nothing has to remember to mark something dirty, so editing, undo, loading and rules that change tiles are all covered by the same comparison.

## Limits

- The renderer splits a window that is larger than one texture into pieces, so there is no cap on the map.
- At most 64 windows are kept at once (one per map and view).
- The work of a frame is handed to the card in pieces of at most 500 million pixels, tiles included, so that no single one runs so long that the driver gives up on the card.
- Everything on the screen except map tiles is still a shape made every frame: sprites, texts, particles and ribbons. What they name and the corners of their forms are shared between the items that show the same, and a text that does not change is not laid out again.

## Threads and waiting

The rules run a tick on their own thread while the window draws the two ticks before it (`turn.rs`, `helper.rs`, `clock.rs`). The whole running game is handed over and back, so nothing is shared and nothing is locked. In a browser there is one thread. The card works a frame or two behind the window thread; the development overlay shows its time from timestamp queries that are read later without waiting.

The development overlay (F3, only in a development export) shows frame, rules, picture, painting, drawing (conversion, upload and submission), graphics card, and how long the window waited for the rules and for the screen.

## Determinism

Nothing in this document is part of the state of a game. The rules, their hashes and the recording are unchanged. Fractions appear only after `Picture`, on the drawing side.
