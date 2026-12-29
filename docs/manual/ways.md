# Finding ways

Enemies that chase the player around walls, units that march to where you click, a train on its rails and pieces on a board: this page is about how things find their way.

| You want | Use |
|---|---|
| Enemies that chase, units that march, villagers that go home | The component [Pathfinder](objects.md#pathfinder) |
| Enemies that climb after the player in a platformer | A Pathfinder in a [game seen from the side](#games-seen-from-the-side) |
| Something that goes a set way, such as a train, a guard or a lift | The components [Follower](objects.md#follower) and [Track](objects.md#track) |
| A way for a rule of your own | [`world.route`](#ways-for-your-own-rules) |
| A turn-based game on a map | [`world.cell_route` and `world.cells_in_reach`](#turn-based-games-on-a-map) |

## Your first chaser

You make a circle that walks around a wall to another one. No code is needed for this.

1. Start the editor, type `Chase` as the name, and press **Create empty project**. Press **Add camera** on the right.
2. Press **B** and draw a tall, narrow box in the middle of the frame. Press **F2**, type `Wall`, and press Enter.
3. With the wall selected, press **Add** in the inspector and choose **Collider**.
4. Press **O** and draw a circle on the right of the wall. Name it `Hero`.
5. Draw a circle on the left of the wall, and name it `Chaser`.
6. With the chaser selected, add **Collider**, then **Body**, and then **Pathfinder**.
7. In the section **Body**, set **Gravity** to 0, since you look at this game from above.
8. In the section **Pathfinder**, choose `Hero` for **To**.

Press **F5**. The chaser walks around the wall to the hero, and stays with them. Press F5 again, drag the hero to another place, and try again.

Now let the hero run away. With the hero selected, press **Add**, type `Hero`, and press Enter.
The editor writes `src/hero.rs`, with a component that the arrow keys move. Press **F5** once it
has built, and walk around: the chaser follows.

## See where they walk

While the game runs, click a pathfinder in the list on the left. The editor draws the way it is
taking over the game, with a dot at each corner. Freeze the game with **F6** to look at it closely,
or click the pathfinder in the picture.

## What is in the way

- Solid tiles of a [map](editor.md#maps), except those that only stop what comes from above.
- A [Collider](objects.md#collider) that is **Solid**, has no **Body** and is not **One way**, such as the wall above. It may be of any form, and it may move now and then: ways change with it.
- A solid Collider with a **Body** that a motor holds on a [Rail](objects.md#rail) or a [Hinge](objects.md#hinge), such as a sliding gate. Once the motor has moved it out of the way, walkers go through. Without a **Motor force**, or broken off, it is a loose thing like any other.
- Only what the collider of the walker meets, by their [layers](physics.md#who-meets-whom). A ghost that does not meet walls walks through them.

Bodies and others who walk are not walls. Who walks steers around the others, or, with **Others** set otherwise, walks through them or shoves them.

Where two hold each other up, such as in a narrow door, the one that is nearer to where it goes walks on, and the other one waits or steps back. Someone who only stands there makes way, unless its **Others** is **Shoves**.

Ways go over the grid of the solid map with the smallest tiles, also a map of hexagons or diamonds. Without a map, they go over squares of half a unit. A tile that is only half solid, or a slope, counts as a whole cell.

**Maps of more than one kind in a level**, such as a world of diamonds with a mine seen from the side next to it: each kind has its own grid, and a walker finds its way on the grid of the map it is on. Whoever jumps gets squares, with or without a map. A way does not lead from one grid to another, so keep them apart.

A walker that is wider than a cell only goes where it fits. Its **Width** says how wide it is, or else its collider does. With an **Offset** of that collider, its middle is what finds the way, and what arrives.

## Send them somewhere

A rule says where to go with `go_to`, and asks with `is_there` and `is_stuck`. Here everyone with a Pathfinder goes to where the player clicks:

```rust
pub fn march(world: &mut World) {
    if world.keys.pressed("shoot") {
        let place = world.mouse();
        for (_, pathfinder) in world.pathfinder.iter_mut() {
            pathfinder.go_to(place);
        }
    }
}
```

| Code | What it does |
|---|---|
| `world.pathfinder[id].go_to(place)` | Sends it to a place. Saying the same again changes nothing. |
| `world.pathfinder[id].to = Some(other)` | It goes to that object, wherever that one goes |
| `world.pathfinder[id].rest()` | It stays where it is |
| `world.pathfinder[id].is_there()` | It has arrived, or come as near as a wall lets it |
| `world.pathfinder[id].is_stuck()` | Nothing leads there, or something is in its way |
| `world.pathfinder[id].route()` | The corners of the way that are ahead, such as to draw them |

Without a **Body**, a walker is moved directly, and nothing stops or pushes it.

To throw one back, such as after a hit, give it a **Grip** below 1 and add to the velocity of its body: `world.body[id].velocity += direction * fx!(9)`. With its **Speed** at 0 for a moment, it only slides, and then goes on. A walker that stands comes to rest again in the same way.

## Games seen from the side

Where gravity pulls on the body of a walker, as in a platformer, it walks on floors, falls from
ledges, drops through platforms and jumps. No code is needed for this either.

1. Start the editor, type `Climb` as the name, and press **Create empty project**. Press **Add camera** on the right.
2. Press **B** and draw a long, flat box along the bottom of the frame. Press **F2**, type `Floor`, and press Enter. Press **Add** in the inspector and choose **Collider**.
3. Draw a shorter box on the right, a little above the floor. Name it `Ledge`, and add **Collider**.
4. Press **O** and draw a circle on the ledge. Name it `Hero`.
5. Draw a circle on the floor, on the left. Name it `Chaser`.
6. With the chaser selected, add **Collider**, then **Body**, and then **Pathfinder**.
7. In the section **Body**, turn **Upright** on, so that the chaser does not roll.
8. In the section **Pathfinder**, set **Jump** to 3, and choose `Hero` for **To**.

Press **F5**. The chaser walks to the ledge and jumps onto it. Now select the ledge and the hero,
holding Shift for the second, drag both up, to more than 3 units above the floor, and press F5
again: the chaser stays below.

- **Jump** is how high it gets. How far it gets depends on its **Speed** and on the gravity of its body as well.
- On a ledge with **One way** on, it jumps up through it, and drops down through it.
- It only jumps where it will land, and only looks for another way while it stands.

## Follow a track

A **Track** is a line that things go along, seen from the place of its object. A **Follower** goes along it, or along a [Line](objects.md#line).

1. Add an object, name it `Rails`, and add **Track**. Set its points.
2. Add the thing that drives, add **Follower**, and choose `Rails` as its **Track**.

**End** says what happens at the end: it stops, starts over, or turns back. With `world.follower[id].is_over()` a rule asks whether it is done, and `begin_again()` starts it over. A follower with a **Body** carries what stands on it, such as a lift.

## Ways for your own rules

`world.route(from, to, width)` finds the way for something that is `width` wide, and `world.route_of(id, to)` the way for a walker from where it is. Both return a `Route`: its `points` are the corners, and its `end` says whether it gets there.

```rust
/// Writes a note when the way from the hero to the middle is closed.
pub fn check_the_way(world: &mut World) {
    let Some(hero) = world.objects.find("Hero") else { return };
    if world.tick % 60 == 0 {
        let route = world.route(world.place[hero].position, Vec2::ZERO, fx!(0.8));
        if route.end == RouteEnd::NoWay {
            world.log.write("The hero is shut in");
        }
    }
}
```

## Turn-based games on a map

For pieces that move from cell to cell, over the sides of the cells, the game says what each cell costs: `None` for a cell that cannot be entered, and at least 1 else. This works in maps of squares, hexagons and diamonds.

```rust
/// The cells that a piece can move to with 5 points, if a forest costs 2 and water is closed.
pub fn move_range(world: &World, map: EntityId, from: Cell) -> Vec<(Cell, u32)> {
    world.cells_in_reach(map, from, 5, |cell| match world.tile_kind(map, cell) {
        Some("water") => None,
        Some("forest") => Some(2),
        _ => Some(1),
    })
}
```

`world.cell_route(map, from, to, cost)` gives the cheapest way, without the first cell, or `None` if there is none. It looks among the tiles of the map, the cells it starts and ends in, and one cell around them, so paint all of the board.

## How quick it is

Ways are worked out on all cores, and are the same on every computer. The first walker makes the game look at the whole land once, as when a level starts. After that a way takes a few thousandths of a second also across a map of 4096 x 4096 cells, and a change to a wall only redoes what is near it. Many who go to the same place share one search.

In a game seen from the side, the land is looked at once for each size and strength of jumper:
under half a second for a map of 4096 x 512 cells, and a change to a wall then redoes what is
around it.

**Steps to find ways in a tick** in the [settings](editor.md#settings), or `way_steps` in [`game.settings`](files.md#gamesettings), says how much searching one tick may do. Those who find no time wait for the next tick, the one who has waited longest first. With 0, everybody gets their way at once, and a tick with many new ways takes longer.

## Limits

- Jumping and falling work on maps of squares that are not turned, and without a map, but not on hexagons or diamonds. In a level with diamonds or hexagons, put the part that is seen from the side beside them.
- In a game seen from the side, walkers do not step around each other.
- A way bends around corners of cells, and is not always the very shortest. Where walls are scattered, it may be a few percent longer.
- A way can lead through any cell that no solid tile or collider blocks, also outside the cells that a map has tiles in. To keep walkers inside a map, paint solid tiles around its edge or put colliders there. Unlike `world.cell_route` for turn-based games, the `Pathfinder` does not stop at the edge of a map.
