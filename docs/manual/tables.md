# Tables of data

A table holds many things of one kind: all weapons with their damage and price, the enemies, the waves of a level, or what a shop sells. Each thing is a row, and you change its values in the editor instead of searching for numbers in the code.

![The page Data with a table of prizes](../images/tables.png)

## Your first table

This makes [your first game](first-game.md) richer: different things fall from the sky, and a table says what each of them is worth.

### 1. Make the table

1. Press **F10** for the page **Data**, and then **New table**.
2. Name it `Prizes`, and press Enter.

The editor writes the file `src/prizes.rs`. It has a struct called `Prize`, because the table is about many prizes and each row is one of them.

### 2. Choose the columns

Each field of the struct is a column. Press **Columns** to open the code. Replace the content of `src/prizes.rs`:

```rust
use lindworm::prelude::*;

/// Everything that can fall from the sky.
#[derive(Row)]
pub struct Prize {
    /// What it is worth. Less than 0 takes points away.
    #[default(1)]
    pub points: i32,
    /// How hard it is pulled down.
    #[default(5)]
    #[range(0..=20)]
    pub gravity: Fx,
    #[default(Color::hex(0xFFD766))]
    pub color: Color,
}
```

Press **Ctrl S**, and **F10** to go back. The table has three columns now.

### 3. Fill the rows

1. Press **Add row**, type `star` and press Enter. A star is worth 1 point, as the code says, so there is nothing to change.
2. Press **Add row** again and type `comet`. Set **Points** to 3 and **Gravity** to 12, and choose a red **Color**.
3. Add a third row, `stone`. Set its **Points** to -2, and choose a gray color.

A blue dot marks each value that a row has itself. Everything else is the default of the code. Point at the dot, and it becomes an arrow that brings the default back.

### 4. Let the rules read it

A star has to know which row it is. Replace the content of `src/star.rs`:

```rust
use lindworm::prelude::*;

use crate::World;
use crate::prizes::Prize;

/// Gives its points if the basket catches it. If something good falls past, the game
/// starts again.
#[derive(Component)]
pub struct Star {
    pub prize: RowOf<Prize>,
}

pub fn update(world: &mut World) {
    for id in world.star.ids() {
        let points = world.prizes[&world.star[id].prize].points;
        let is_caught = world.touches.of(id).any(|touch| world.basket.has(touch.other));
        let is_lost = world.place[id].position.y < fx!(-6);
        if is_caught {
            for (_, score) in world.score.iter_mut() {
                score.points += points;
            }
        }
        if is_caught || is_lost {
            world.objects.remove(id);
        }
        if is_lost && points > 0 {
            world.restart();
        }
    }
}
```

`world.prizes` is the table. `RowOf<Prize>` is the name of one of its rows, so `world.prizes[&star.prize]` is that row.

Then open `rain.rs`, and change the function `drop_a_star`. It takes any row of the table, and gives the star what stands there:

```rust
fn drop_a_star(world: &mut World) {
    let Some((name, prize)) = world.prizes.random(&mut world.random) else { return };
    let (prize, gravity, color) = (RowOf::from(name), prize.gravity, prize.color);
    let x = world.random.between(fx!(-7), fx!(7));
    let form = Form::Round;
    let size = vec2!(0.6, 0.6);

    let star = world.objects.add("Star");
    world.star.set(star, Star { prize });
    world.place.set(star, Place::at(Vec2::new(x, fx!(5.5))));
    world.shape.set(star, Shape { form, size, color, ..Shape::default() });
    // The basket should notice the star, and not be hit by it.
    world.collider.set(star, Collider { form, size, solid: false, ..Collider::default() });
    world.body.set(star, Body { gravity, ..Body::default() });
}
```

Press **Ctrl S** and **F5**. From now on, a new thing that falls is only a new row, without any code.

Is the comet too fast? Freeze the game with **F6** while one falls, press **F10** and change its **Gravity**. The editor repeats your run with the new value and shows the same moment.

## Read a table in a rule

A table never changes while the game runs. What does change, such as how many arrows somebody has left, belongs in a [component](code.md#components).

| Code | What it is |
|---|---|
| `world.prizes["star"]` | The row with this name. It stops the game if there is none. **Problems** finds such a name in your code. |
| `world.prizes[&star.prize]` | The row that a field of the type `RowOf<Prize>` names |
| `world.prizes.get("star")`, `.of(&star.prize)` | The same, or `None` |
| `world.prizes.at(0)`, `.name_at(0)` | A row and its name by number, counted from 0. This suits waves and levels, which follow each other. |
| `world.prizes.random(&mut world.random)` | Any row with its name, or `None` if the table is empty |
| `world.prizes.iter()` | All rows with their names, in the order of the table |
| `world.prizes.len()` | How many there are |

`world.prizes` stays borrowed as long as you hold a row. If Rust complains about that, copy the values that you need first, as `drop_a_star` does. Or write `let prizes = world.prizes.clone();`, which costs almost nothing, however large the table is.

## What a column can be

Everything that a [field of a component](code.md#components) can be, apart from an object of a scene. Two types are of use in tables above all, and components can have them too:

| Type | In the editor |
|---|---|
| `RowOf<Prize>` | A row of a table, picked from a list. It can be the same table, for example to say what a weapon becomes. |
| `Vec<…>`, such as `Vec<Fx>` or `Vec<RowOf<Prize>>` | Several values with commas between them. For rows and for the names of an enum, click the field to choose them from a list. |

In a list of texts, a text with a comma in it is in quotes, such as `"Hello, you", Bye`.

## Rows that build on others

Many things are almost the same: a long bow is a bow that hits harder. Click the three dots next to a row, or right-click it, and choose **Add one that builds on it**. The new row has all values of the other one until you give it its own. If you change the bow later, the long bow follows, apart from the values that have a dot.

The column **Builds on** shows the other row, and is there as soon as one row builds on another. A row can build on one that builds on a third.

## Change many rows

- **Find a row** looks at the names and at all values.
- **Shift** and the wheel of the mouse move the columns, and so does the bar below them. The names stay where they are.
- **Copy all rows for a spreadsheet**, in the menu with the three dots at the top, puts the whole table into the clipboard. Paste it into any spreadsheet and change it there. Then copy it with its first line, and choose **Paste rows from a spreadsheet**. Rows with a name that exists are changed, and the others are added. Nothing is removed. If a value does not fit, the editor says which one and changes nothing at all.

## Names

If you rename a row, the new name reaches all scenes, all tables and your code, where it says `world.prizes["star"]`. If you rename `prizes.rs` in the list of files, the table goes along.

If a rule or an object asks for a row that does not exist, **Problems** says so. It also lists values that do not fit their column. If you rename a field in the code, it offers to move the values of all rows to the new name.

**Undo** takes back every change of a table. **Ctrl P** finds rows by their names.

## The file

Each table is a [text file](files.md#tables) in the folder `tables`, so you can read and compare it in Git.
