# Rendering pipeline: research, assessment and plan

Written on 2026-12-27, before the changes, and updated after them: each technique now ends with what was **built**. [The architecture](../architecture/RENDERING_PIPELINE.md) describes the result, and [the benchmarks](../testing/RENDERING_BENCHMARKS.md) what it measures.

Sources were read on that day, many of them through summaries, so check exact wording before quoting one. "Inference" means a conclusion that no source states.

## Where the time went

The pipeline before the change:

```
World ──Picture::of──▶ Picture ──link::picture──▶ Scenery          once per tick, rules thread
Scenery pair ──between──▶ Scenery ──layers/paint──▶ Canvas         every frame, window thread
Canvas ──to_pixels──▶ Vec<Shape> ──write_buffer──▶ graphics card   every frame
```

Root causes, each measured (numbers in the benchmarks):

1. **Every tile in view was built again every frame.** A map had no render data that lasts. `paint` turned each visible cell into a `Shape` 240 times a second. On an isometric map with cells 2 to 4 pixels high, the overview picture *and* every tile were drawn: 880,000 shapes and 92 ms a frame in the test game at 2560 × 1440.
2. **The renderer converted and uploaded everything every frame.** `to_pixels` copied each shape into pixel units on the processor, so nothing could stay on the graphics card: any camera move changed every number.
3. **Matching two ticks cost a search and a copy per item and frame.** `between` looked each item up in the tick before and cloned it, with the names of pictures as new strings.
4. **Memory was asked for per item.** At 20,000 sprites: 20,000 allocations in `picture` and `link` each per tick, and 20,000 in `between` and 60,000 in `paint` per frame.
5. **Nothing tracked what changed** between the world and the picture of it, apart from the charts of maps.

## Techniques

### 1. Persistent render data that is only rebuilt when it changes

- **Problem:** building draw data again for things that did not change.
- **How others do it:** Unreal gives each drawn component a proxy on the render side and builds its draw commands when it joins the scene, then only selects them each frame; it keeps separate dirty marks for transform and for data ([mesh drawing pipeline](https://dev.epicgames.com/documentation/unreal-engine/mesh-drawing-pipeline-in-unreal-engine), [threaded rendering](https://dev.epicgames.com/documentation/unreal-engine/threaded-rendering-in-unreal-engine)). Godot keeps canvas items on its server and records their drawing again only after `queue_redraw` ([CanvasItem](https://docs.godotengine.org/en/stable/classes/class_canvasitem.html), [servers](https://docs.godotengine.org/en/stable/tutorials/performance/using_servers.html)). Bevy's render world is retained since 0.15 ([news](https://bevy.org/news/bevy-0-15/)).
- **Trade-offs:** whatever is read while building becomes a dependency that must invalidate it. Missed invalidation shows stale pictures. Lifetimes need care.
- **For Lindworm:** yes, where it pays. Maps are the case: large, mostly still, and already kept in shared chunks that are replaced when they change, which makes changes cheap to find. Moving sprites change every tick, so retaining them buys less (inference).
- **Expected:** painting an unchanged map costs per map on screen, not per cell.
- **Built:** a window of cell numbers per map in view (`Field`, in `fields.rs`) with a lasting id and a version, and a texture of it on the card (`app/tiles.rs`). Only changed chunks are written again. The card can never show old data for a version it has not seen.

### 2. Chunked tile geometry

- **Problem:** a draw call or CPU work per tile.
- **How:** Unity's tilemap renderer draws a tilemap in chunks ([manual](https://docs.unity.com/en-us/engine/current/manual/unity2d/tilemaps/reference/tilemap-renderer)). Godot groups tiles into quadrants, and by height where tiles sort with other things ([TileMapLayer](https://docs.godotengine.org/en/latest/classes/class_tilemaplayer.html)). Unreal's Paper2D builds vertex arrays per tile map component ([API](https://dev.epicgames.com/documentation/unreal-engine/API/Plugins/Paper2D/UPaperTileMapComponent)).
- **Trade-offs:** large chunks mean fewer draws and costlier edits. No source gives a best size; measure.
- **For Lindworm:** yes. Its maps already have 16 × 16 chunks for storage. Rows that stand between other things need their own pieces, or units would no longer walk behind walls.
- **Expected:** a zoomed-out map costs a few draws instead of hundreds of thousands of shapes on the processor.
- **Built differently:** not fixed chunks, but one window per map around what is seen, rounded out to blocks of 32 rows and columns. It needs one draw per map (or per run of rows between sprites), no order between chunks, and a moving camera only writes the new strip.

### 3. A tile map as one quad that reads the cells from a texture

- **Problem:** geometry grows with the visible cells.
- **How:** the fragment shader finds the cell under each pixel and reads its tile from a data texture ([WebGL2 fundamentals](https://webgl2fundamentals.org/webgl/lessons/webgl-qna-webgl-2d-tilemaps.html), [index textures](https://developer.nvidia.com/gpugems/GPUGems2/gpugems2_chapter12.html)).
- **Trade-offs:** cost per pixel and layer; mipmaps and seams need care ([texture sampling](https://solidpixel.github.io/2022/03/27/texture_sampling_tips.html)); tiles that stick out of their cells, or stand between sprites, do not fit one quad. The WebGL2 limits of wgpu allow textures of 2048 and no storage buffers ([limits](https://docs.rs/wgpu-types/latest/src/wgpu_types/limits.rs.html)).
- **For Lindworm:** not as one quad. Isometric and hexagon maps with tall tiles are common here (inference).
- **Built:** the part of it that fits: the vertex shader reads the cell of each place from a texture and draws one quad for it. So tiles may stick out of their cells, and rows can be drawn between sprites.

### 4. A lower level of detail far out

- **Problem:** millions of cells on a screen with a few million pixels.
- **How:** map views keep a small picture per chunk (a community report on [Factorio](https://forums.factorio.com/viewtopic.php?p=677373)), Unreal uses stand-ins for far cells ([HLOD](https://dev.epicgames.com/documentation/unreal-engine/world-partition-hierarchical-level-of-detail-in-unreal-engine)).
- **For Lindworm:** already there: `charts.rs` draws such pictures per block and updates only changed chunks. What was wrong is the crossfade, which drew both. With retained tiles the crossfade costs little, so it can stay and nothing looks different.
- **Built:** the charts stay. Their own work no longer grows with the size of the map: blocks outside the view are skipped early, and a changed map is compared only around the view.

### 5. Placing and blending on the graphics card

- **Problem:** rewriting every instance for every frame and camera move.
- **How:** keep instances in the units of the world and give the camera to the vertex shader; for motion, keep the earlier and the current place and blend with one number ([fix your timestep](https://gafferongames.com/post/fix_your_timestep/)). Godot keeps the earlier and current transform of 2D items on its server ([source](https://raw.githubusercontent.com/godotengine/godot/master/servers/rendering/renderer_canvas_cull.cpp), [2D interpolation](https://docs.godotengine.org/en/stable/tutorials/physics/interpolation/2d_and_3d_physics_interpolation.html)).
- **Trade-offs:** stable slots fight with drawing order, which changes as things walk behind each other.
- **For Lindworm:** the camera and placement in the shader: yes, retained tiles need it. Blending sprites in the shader: not yet. Sprites are sorted by height, and a per-frame cost that only copies plain numbers is small next to the other costs (inference).
- **Built:** for tiles, placement and camera are in the vertex shader. Sprites are still blended on the processor, which after matching once per tick costs 1.2 ms at 100,000 moving objects.

### 6. Uploading

- **Problem:** copying the same data into temporary memory and again into the buffer.
- **How:** `Queue::write_buffer` stages a copy of its own; `write_buffer_with` lets the caller write straight into that memory; a `StagingBelt` reuses it ([Queue](https://docs.rs/wgpu/latest/wgpu/struct.Queue.html), [StagingBelt](https://docs.rs/wgpu/latest/wgpu/util/struct.StagingBelt.html)).
- **For Lindworm:** `write_buffer_with` for the shapes of each frame.
- **Not built:** measured, it saves about 8 ms of 26 with a million sprites on screen, and nothing that can be seen with tens of thousands. It would need the splitting of the work for the card to be rebuilt around mapped memory.

### 7. Allocations and names

- **Problem:** an allocation and a comparison of strings for each item in each frame.
- **How:** keep buffers and clear them ([heap allocations](https://nnethercote.github.io/perf-book/heap-allocations.html)); give names a number or share them; `BTreeMap` and the default hash are slow for this ([hashing](https://nnethercote.github.io/perf-book/hashing.html), [BTreeMap](https://doc.rust-lang.org/std/collections/struct.BTreeMap.html)).
- **For Lindworm:** shared names (`Arc<str>`), reused buffers, and matching two ticks once per tick instead of once per frame.
- **Built:** matching once per tick and reused buffers. Items of a picture are much smaller, since maps, texts and particles are held behind a pointer: copying them was two thirds of the time of `Picture::of`. **Not built:** shared names. `Picture::of` and `link` still allocate per item in each tick (about 20,000 allocations each at 20,000 sprites).

### 8. Culling

- **Problem:** work for what cannot be seen.
- **How:** Unreal and UNIGINE use trees and grids of cells ([visibility](https://dev.epicgames.com/documentation/unreal-engine/visibility-and-occlusion-culling-in-unreal-engine), [UNIGINE world management](https://developer.unigine.com/en/docs/latest/principles/world_management/)); CryEngine's merged vegetation uses cells ([merged meshes](https://cryengine.com/docs/static/engines/cryengine-5/categories/23756816/pages/24285889)).
- **For Lindworm:** rectangles against chunks and blocks, which it mostly does. Trees and occlusion queries bring nothing to a flat world (inference).
- **Built:** nothing new beyond the charts above.

### 9. Measuring the graphics card

- **Problem:** processor time counted as card time, or waiting as work.
- **How:** timestamp queries around passes, read back frames later without waiting ([features](https://docs.rs/wgpu/latest/wgpu/struct.Features.html), [timestamp example](https://wgpu.rs/doc/wgpu_examples/timestamp_queries/index.html), [wgpu-profiler](https://raw.githubusercontent.com/Wumpf/wgpu-profiler/main/README.md)); Unreal reports game, render thread and card apart ([stat commands](https://dev.epicgames.com/documentation/unreal-engine/stat-commands-in-unreal-engine)).
- **For Lindworm:** the card time is measured this way already. The development overlay still needs waiting and uploading apart.
- **Built:** the overlay shows the waiting for the rules and for the screen. Uploading is still part of "drawing".

### 10. A render thread

- **Problem:** the game waits for drawing, or drawing for the game.
- **How:** game and render threads with queued commands, a frame apart ([Unreal](https://dev.epicgames.com/documentation/unreal-engine/parallel-rendering-overview-for-unreal-engine)).
- **For Lindworm:** the rules already run on a thread of their own. Another thread between painting and drawing only pays once painting is measured to be large.
- **Not built.**

## Plan, and what came of it

1. **Retained tiles**, with the camera in the vertex shader. Root causes 1 and 2. **Done.**
2. **A frame without per-item allocations:** match ticks once per tick, blend in place, keep buffers. Root causes 3 and 4. **Done for matching and blending.** Texts are still laid out in every frame, with a few allocations each.
3. **A tick's picture without per-item allocations**, and cheaper sorting. Root cause 4. **Done in part:** smaller items made it two to three times faster (27 → 9 ms at 100,000 sprites). The allocations per item remain.
4. **The physics tick**, which asks for about 100 MB of memory per tick with 100,000 bodies. **Measured and left:** the allocator hands the same pages out again (about no page faults after warming up), and the time was the same with the allocator told never to give memory back. So keeping the buffers would likely gain nothing (inference; not tried).
5. **Uploads** written once. **Measured and left**, see technique 6.
6. **The development overlay**: waiting shown apart. **Done.**
7. Measure everything again, document, run all tests, review.
