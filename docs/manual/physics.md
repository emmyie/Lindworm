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
| A door, a wheel or a seesaw | Shape, Collider, Body, Hinge |

An object without a body never moves by itself, and nothing can push it.

## Weight and falling over

- What matters is the difference in **Weight**. A heavy box pushes a light one away and hardly slows down.
- A box falls over once its middle is no longer supported.
- **Friction** decides whether things slide or grip. Between two objects, both count, and if one has 0 they slide.
- **Bounce** at 1 keeps all speed, and at 0 the object stays where it lands.

## Forms

A collider can have any of the [forms of a shape](objects.md#shape). **Capsule** suits people, **Ramp** a slope, and **Free** goes around corners that [you draw](editor.md#free-forms).

- Free forms are filled. A ball can lie in a dent, but not inside of the form.
- They can have a body too, and fall, roll and tip over like everything else. The weight is spread evenly over the inside.
- Make a whole hill or valley one free form. Things roll over its corners without getting caught, which can happen where separate boxes meet.
- Few corners are quick. A landscape of 64 is no problem, but 100 loose stones should have 5 or 6 each. Forms without dents are quicker than those with many.

## Several colliders

Put objects with colliders inside of an object with a body, and they all move as one, such as a car of a box and two circles. An inner object with a body of its own moves by itself.

## Maps

[Solid tiles](editor.md#solid-tiles) next to each other act like one large piece. Nothing gets caught where two of them meet, and what slides or rolls over them does not jump.

For a touch, the whole map is the other object. [Rules can find out](code.md#maps) which tile it was.

## Hinges

A hinge holds one point of its object. **At** is that point, seen from the middle of the object, so a door of width 2 hangs at `-1, 0`. **To** is what it hangs on, and the two do not stop each other.

A seesaw is a long box with Body, Collider and Hinge, and nothing in **To**. Put a heavy ball on one side, and it tips over. With some **Spring**, it swings back.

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

Hundreds of calls in a tick are fine, also in a game with thousands of colliders. A rule that asks often only looks at what is close, and at everything that changed since the rule began. Three things take longer:

- The first tick in which a rule asks often. It looks at every collider in each call.
- `world.place.iter_mut()` and `world.collider.iter_mut()` before a call in the same rule, because then everything may have changed. Change single objects with `world.place[id]` instead.
- Thousands of objects that all ask and move in the same rule. Let some of them ask in one tick and the others in the next.

## Moving bodies with rules

Change `world.body[id].velocity`, and let the physics do the rest. If you change `world.place[id].position` instead, the object jumps there, and may end up inside of something.

## Limits

- A touch with a collider that has **Solid** off is only noticed while the two overlap in a tick. Something fast and small can therefore pass a thin coin or goal without touching it: from about the size of both together in one tick, which is 1/60 of a second. Make the collider larger. Solid things do not have this problem, because the physics looks ahead for them.
- A platform that is moved by a rule does not carry what stands on it.
- A round collider is always a circle, even if the shape is a pill. **Capsule** is the form for that, and a new collider takes it by itself.
