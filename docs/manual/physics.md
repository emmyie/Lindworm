# Physics

`lindworm::physics` is a system like any other. It moves everything with a **Body**, keeps solid things apart, and finds out what touches what. [Objects and components](objects.md#body) lists all fields.

## Which parts do I need?

| To get | Give it |
|---|---|
| A wall or a floor | Shape, Collider |
| Many walls and floors, or a whole level | [Tiles](objects.md#tiles) with solid tiles in their picture |
| Something that falls and can be pushed | Shape, Collider, Body |
| Something seen from above | The same, with **Gravity** 0. Some **Drag** makes it stop by itself. |
| A person | The same, with **Upright** on |
| A coin, a goal or a trap | Shape, Collider with **Solid** off |
| A lift, or a wall that moves | Shape, Collider, and a [Tween](effects.md#move-turn-and-fade) that moves it |
| A platform that can be jumped through | Shape, Collider with **One way** on |
| A door, a wheel or a seesaw | Shape, Collider, Body, Hinge |
| A drawer, a piston or a lift that a motor pushes | Shape, Collider, Body, Rail |
| A swinging lamp, a tether or a banner | Rope |

Nothing can push an object without a body. It only moves if a tween or a rule moves it.

## Weight and falling over

- What matters is the difference in **Weight**. A heavy box pushes a light one away and hardly slows down.
- A box falls over once its middle is no longer supported.
- **Friction** decides whether things slide or grip. Between two objects, both count, and if one has 0 they slide.
- **Bounce** at 1 keeps all speed, and at 0 the object stays where it lands.

## What lies still sleeps

A body that has been lying still for half a second falls asleep. It stays where it is, still touches what it touched, and costs hardly any time. So a level can be full of boxes: 100,000 of them that lie in stacks take about 1 ms in each tick on a fast computer, and most of that is for the few that move.

You do not have to do anything for it. Bodies that lie on each other sleep together, and all of them wake in the same tick in which

- something solid moves against one of them,
- a rule changes something about one of them, such as its speed, its place or its weight,
- what they lie on or hang on moves, changes or goes away, also if it is a single tile of a map.

Try it: put a box with a **Body** on another one, and wait a second. Then take the lower one away in the running game. The upper one falls at once.

`world.touches.is_asleep(id)` tells whether a body sleeps. Turn **Sleeps** off for one that must never stop, however slowly it moves. A body that touches nothing and drifts goes on by itself, so clouds and planets do not need this. What stands on a moving lift never sleeps either. **Bodies that lie still sleep** in the settings of the project turns it off for the whole game.

## Forms

A collider can have any of the [forms of a shape](objects.md#shape). **Capsule** suits people, **Ramp** a slope, and **Free** goes around corners that [you draw](editor.md#free-forms).

It lies around the middle of its object, and **Offset** moves it from there, such as to the foot of a tree or a house whose picture stands on the ground. A box, round or capsule with an offset is much quicker than a free form made for the same place. A body still turns around the middle of its object, so for something that tumbles, move the picture instead.

- Free forms are filled. A ball can lie in a dent, but not inside of the form.
- They can have a body too, and fall, roll and tip over like everything else. The weight is spread evenly over the inside.
- Make a whole hill or valley one free form. Things roll over its corners without getting caught, which can happen where separate boxes meet.
- Few corners are quick. A landscape of 64 is no problem, but 100 loose stones should have 5 or 6 each. Forms without dents are quicker than those with many.

## Several colliders

Put objects with colliders inside of an object with a body, and they all move as one, such as a car of a box and two circles. An inner object with a body of its own moves by itself.

## Maps

[Solid tiles](editor.md#solid-tiles) next to each other act like one large piece. Nothing gets caught where two of them meet, and what slides or rolls over them does not jump.

For a touch, the whole map is the other object. [Rules can find out](code.md#maps) which tile it was.

## Lifts and other things that move

Whatever a [tween](effects.md#move-turn-and-fade) moves or turns carries what stands on it, and pushes away what is in its way. It needs a **Collider** or solid tiles, and no **Body**.

Try it: give a box a **Collider** and a **Tween** with **Plays** on `BackAndForth` and **Move by** on `4, 0`. Put another box with a **Body** on top, and start the game.

- A rule can move it too, by changing `world.place[id].position` a little in every tick. That rule belongs before `lindworm::physics`.
- If it gets further than 1 unit in a single tick, or turns by more than 45 degrees, the engine takes it for a jump to another place. Then it carries and pushes nothing.
- What stands on it is held by **Friction**. If a lift brakes hard, things slide.
- `world.velocity_of(id)` tells how fast it is, in units per second. A player who jumps off a lift can keep that speed.

## Platforms to jump through

A **Collider** with **One way** on only stops what comes from above. Everything else passes through it, and does not even touch it. For maps, there are [forms of tiles](editor.md#solid-tiles) that do the same.

- What was above it when the tick began lands on it. So nothing gets caught in the middle of a jump, and something that is too low falls back.
- If the object is turned, above turns with it. It can stand at most 60 degrees steep.
- It can move, like a lift.
- To let somebody get down through it, turn on **Falls through** of their body for as long as they want to:

```rust
world.body[id].falls_through = world.keys.held("down");
```

## Who meets whom

Every collider can say what it is, with **Layers**, and what it touches, with **Meets**. Both are lists of names with commas between them, and you make the names up: `player`, `enemy, flying`.

| Object | Layers | Meets |
|---|---|---|
| Player | `player` | |
| Enemy | `enemy` | |
| A shot of the player | `shot` | `enemy, wall` |
| A ghost | `enemy` | `player` |

- With nothing in **Meets**, it touches everything.
- **Both have to want it.** The shot passes through the player, although the player touches everything.
- Things that do not meet pass through each other, and there is no touch.
- [Tiles](objects.md#tiles) have the same two lists.
- The arrow next to a field lists all layers of the game. A click puts one in, or takes it out.
- **Problems** tells about a name in **Meets** that nothing has as a layer, which often is a typing mistake.
- `world.is_in_layer(id, "enemy")` asks in a rule. It saves a component that is only there to tell things apart.

## Hinges

A hinge holds one point of its object. **At** is that point, seen from the middle of the object, so a door of width 2 hangs at `-1, 0`. **To** is what it hangs on, and the two do not stop each other, unless **Collides** is on. In the scene, drag the ring to move the point.

A seesaw is a long box with Body, Collider and Hinge, and nothing in **To**. Put a heavy ball on one side, and it tips over. With some **Spring**, it swings back.

**A motor.** With a **Motor force** above 0, the hinge turns by itself at **Motor speed** degrees per second. Try it: give a long box a Body, a Collider and a Hinge, set **Motor speed** to 90 and **Motor force** to 20, and start the game. It turns like a mill, and pushes away what is in its way.

A motor is only as strong as you make it. With a force of 1, it just lifts a weight of 1 that sits one unit from the point, so what is heavier or further out stops it or turns it back. With a speed of 0, the motor holds the object still as well as it can, such as a door that does not swing by itself. A motor that has a speed never [sleeps](#what-lies-still-sleeps).

**Limits.** Turn on **Limited**, and the hinge only turns between **Lowest** and **Highest**, counted from the angle that it had at the start. The scene shows them as an arc around the point. A flipper has limits of -30 and 30, and a motor whose speed a rule changes:

`world.hinge[id].motor_speed = fx!(-360);`

**Breaking.** With a number in **Breaks at**, the hinge comes off once it has to hold more than that weight, and stays off. A sudden jerk counts too, so a sign of weight 1 that something heavy drops onto breaks at 3, although it hangs there forever by itself. Rules find out with `world.hinge.get(id).is_some_and(|hinge| hinge.is_broken())`.

## Rails

A rail holds its object on a straight line. The object slides along it, and never turns. **Direction** is the way the line goes, and **At** is the point of the object that is on the line. **To** is what the line belongs to: with nothing, the line stays where it is, and with another object, it moves and turns with that one, such as a drawer in a cart.

Try it, for a lift: give a flat box a Body, a Collider and a Rail. Set **Direction** to 90, **Limited** on, **Highest** to 4, **Motor speed** to 1 and **Motor force** to 20. Put a box with a Body on top, and start the game. The lift goes up with the box, and stops after 4 units. A box of more weight than the motor can lift stays down.

The motor, **Limited**, **Spring** and **Breaks at** work as for a hinge, along the line instead of around the point. A rail without a motor and without a spring lets the object slide freely, so gravity pulls it to the lower end. What breaks a rail is what pushes it sideways, off the line.

A lift that a [tween](#lifts-and-other-things-that-move) moves goes where it goes, however much is on it. One on a rail is a thing with weight of its own, which can be stopped, loaded and broken.

## Ropes

A rope goes from a point of its object to a point of another one, or of the background. It pulls, and never pushes: it sags, swings, and catches what falls to its end. Both ends pull what they are tied to, so that two boxes on one rope drag each other along.

Try it, for a swinging lamp: add an object with a Shape, a Collider, a Body and a Rope. The rope's far end is 3 units above the object. Set the **Velocity** of the Body to `4, 0`, and start the game. The lamp swings from that point.

In the scene, drag the two rings to move the ends. Pick an object in **To** to tie the far end to it. The end then goes to the middle of that object. An end on an object without a Body stays with it, so that a tween can move the point that something hangs from. With **Loose**, the far end hangs free.

A rope is as long as the way between its ends at the start. Give **Length** a number to make it longer, so that it sags, or shorter, so that it yanks its ends together. It is made of pieces of at most a quarter of a unit, each of which is a little weight of its own.

**A winch.** A rule changes the length, and the rope takes up or gives out at the end on the object:

`world.rope[id].length = (world.rope[id].length - STEP).max(fx!(1));`

This needs a **Length** to start from, not 0.

**Tearing.** With a number in **Breaks at**, the rope tears at the piece that has to hold more than that weight, and both halves fall. A sudden jerk counts too. A rope tears only once, and what is then tied to nothing is gone, such as the far part of a rope with a loose end. A rule can cut a rope at a place, and can find out whether it is torn:

| Code | What it does |
|---|---|
| `world.cut_rope(id, place)` | Tears the rope at the piece closest to the place |
| `world.rope.get(id).is_some_and(Rope::is_torn)` | Whether it is torn |
| `world.rope_points(id)` | Where its points are, from the object to the far end, such as to hang a lantern on the middle one |

Setting `world.rope[id].torn = false` puts a torn rope back as it was at the start.

**Solid.** Without it, nothing is in the way of a rope: it goes through walls and floors. Turn **Solid** on, and it lies on floors, bends around corners and can carry somebody.

Try it, for a rope bridge: add a floor on each side of a gap, add an empty object with a Rope at the edge of the left one, set **There** to the way to the right edge, such as `10, 0`, set **Length** to a bit more than that, such as `10.5`, and turn **Solid** on. Put a box with a Body above the middle, and start the game. The bridge sags under the box and carries it.

- What stands on a solid rope touches it, so that `world.ground_under` finds it and a player can jump off.
- It carries things that are far heavier than itself. More **Weight** makes it swing more slowly, not stronger.
- A solid rope goes through other ropes, and through the object in **To**.
- It takes about five times as much time as one that is not solid, and is computed even while it lies still. A bridge of 10 units is about half a millisecond in each tick.

## Touches

`world.touches` holds what touched during the last physics. Both objects need a collider.

| Code | What it gives |
|---|---|
| `world.touches.of(id)` | Everything that touches this object |
| `world.touches.iter()` | Every touch, one for each of the two objects of a pair |
| `world.touches.between(a, b)` | The touch of these two, or `None` |
| `touch.other` | The other object |
| `touch.away` | The direction away from the other one, with length 1. It points up if this object stands on the other. |
| `touch.is_new` | Whether they did not touch in the tick before |
| `world.ground_under(id)` | The touch with what this object stands on, or `None` in the air. Only solid things count, and nothing that is steeper than 60 degrees. |

## What is near

`world.near(position, radius)` gives every object with a collider that reaches into a circle, the closest first. It needs no body and no touch, so it also works for things that have not met yet. A blast that hits everything within 3 units:

```rust
for id in world.near(position, fx!(3)) {
    if let Some(mob) = world.mob.get_mut(id) {
        mob.health -= 1;
    }
}
```

The nearest enemy is the first one that is an enemy: `world.near(position, fx!(10)).into_iter().find(|id| world.mob.has(*id))`.

The distance counts from the edge of a collider, whether it is solid or not. An object that asks about its own place finds itself too. [Maps](code.md#maps) are not included, but you can look at their cells.

`near` does not look at layers. Leave out what does not count with `is_in_layer`.

Thousands of calls in a tick are fine, also in a level with a hundred thousand colliders. Each one only looks at what is close, and it does not matter whether objects move in between. Two things take longer:

- `world.place.iter_mut()` and `world.collider.iter_mut()` between two calls, because then everything may have changed. Change single objects with `world.place[id]` instead.
- A rule that adds many thousands of new objects and asks after each of them. Add them all first, and ask in the next rule.

## What is on a line

`world.on_line(from, to)` gives everything with a collider or solid tiles on the way from one place to another, the closest first. Can an enemy see the player?

```rust
let hits = world.on_line(eyes, player);
let sees = !hits.iter().any(|hit| world.is_in_layer(hit.object, "wall"));
```

| Code | What it gives |
|---|---|
| `hit.object` | What it is |
| `hit.at` | Where the line gets into it |
| `hit.away` | The direction that its surface points there. `0, 0` if the line begins inside. |
| `hit.distance` | How far this is from the start of the line |
| `hit.is_solid` | Whether it stops bodies |
| `hit.cell` | [The tile](code.md#maps), if it is a map. A map is there once, with its first tile. |

Platforms that can be jumped through are only found from above.

## Moving bodies with rules

Change `world.body[id].velocity`, and let the physics do the rest. If you change `world.place[id].position` instead, the object jumps there, and may end up inside of something.

## Limits

- A touch with a collider that has **Solid** off is only noticed while the two overlap in a tick. Something fast and small can therefore pass a thin coin or goal without touching it: from about the size of both together in one tick, which is 1/60 of a second. Make the collider larger. Solid things do not have this problem, because the physics looks ahead for them.
- Something between a lift and a wall is not crushed. It is pushed out to one side, or stays stuck until there is room. To let that hurt, look in a rule for touches from two opposite sides.
- A round collider is always a circle, even if the shape is a pill. **Capsule** is the form for that, and a new collider takes it by itself.
