# Other languages

A game can speak as many languages as you like. You write it in your own, and a page in the editor lists everything it says, with a column for each other language. Players get the language of their computer, and can choose another one.

![The page Translations with English, Dutch and French](../images/translations.png)

## Your first translation

This teaches [your first game](first-game.md) some Dutch. Take any other language that you know.

### 1. Give the game something to say

1. Press **F1** for the scene, then **T**, and click in the middle of the frame.
2. Type `Catch the stars!` and press Enter.

The score is only a number until now. Replace the content of `src/score.rs`, so that it says what it counts:

```rust
use lindworm::prelude::*;

use crate::World;

/// Counts the caught stars, and writes the number into the text of its object.
#[derive(Component)]
pub struct Score {
    pub points: i32,
}

pub fn update(world: &mut World) {
    for (id, score) in world.score.iter() {
        let words = "{points} {points|one=star|other=stars}";
        world.text[id].say_with(words, &[("points", &score.points)]);
    }
}
```

`say_with` puts the number in place of `{points}`. The second pair of braces chooses a word that fits the number: 1 star, but 2 stars.

Press **Ctrl S** to build it.

### 2. Add a language

1. Press **F10** for the page **Data**, and choose **Translations** at the top of the list.
2. Press **Add language**, type `dutch` and press Enter.

Everything that the game says is in the list now: the text of the scene, and the one from your code. A yellow dot marks what is missing.

### 3. Translate

1. Click the field next to `Catch the stars!`, type `Vang de sterren!` and press Enter. That takes you to the next text.
2. Next to the text with the points, type `{points} {points|one=ster|other=sterren}`. What is before `|` and `=` stays as it is, and the words after `=` are yours.

If something in braces does not fit, **Problems** says so.

### 4. See it

Press the button with the eye, and choose **Nederlands**. The scene shows the Dutch words now, and so does the game when you press **F5**. In the scene, the button **NL** next to the shape of the window does the same.

This is only about what you see in the editor. The files of the scene keep your own words.

### 5. Let the player choose

1. Press **F1**, then **Ctrl Shift I**, and choose **Choice**.
2. In the inspector, under **Picker**, type `Language` as the **Label**, and choose **Language** for **Sets**.
3. Drag it below the text.

It lists all languages of your game by itself, each by the name that its speakers use. Press **F5** and try it. The whole game changes at once, and an exported game remembers the choice.

Until a player chooses, the game speaks the language of their computer or browser. If it does not have that one, it speaks yours.

## What is translated

| In the list | Not in the list |
|---|---|
| The title of the game, if you chose one in the [settings](editor.md#settings) | Names of objects, scenes and rows |
| The texts in all scenes, with the labels, choices and hints of menus | The words of keys, such as `Space` |
| Columns of [tables](tables.md) with a text | Fields with [`#[name]`](code.md#components), which only rules read |
| Words in your code that a text gets: with `say`, `say_with` and `with_values`, or as its `text` or `label` | Notes for you, such as `world.log.write` |

What a player types into an [entry](interface.md#write-a-name) is never translated.

Click a text to see where it comes from, and **Show it** takes you there. If it is in several places, they all have the same translation.

A text without a translation shows your own words, so a game with half of a translation still works.

## Texts in code

A text can only be translated as a whole. So give all of it to `say` or `say_with`, with a name in braces for each value:

```rust
pub fn tell_the_wave(world: &mut World) {
    let caught: i32 = world.score.iter().map(|(_, score)| score.points).sum();
    let wave = caught / 10 + 1;
    let Some(sign) = world.objects.find("Sign") else { return };
    world.text[sign].say_with("Wave {wave}: catch {left}", &[
        ("wave", &wave),
        ("left", &(wave * 10 - caught)),
    ]);
}
```

Another language can turn the order around, as in `Nog {left} in golf {wave}`. A text that is put together with `format!` is not in the list and stays as it is, because nobody could tell its parts from its numbers.

For something that has no `say_with`, such as the label of a button, use `with_values`:

```rust
pub fn show_the_price(world: &mut World) {
    if let Some(button) = world.objects.find("Buy") {
        world.button[button].label = with_values("Buy for {price}", &[("price", &30)]);
    }
}
```

Your rules see the same text in every language: `world.text[id].text` never holds the translation. That way a run is the same in each of them, and a [saved run](playing.md) of a Dutch player also works for you. The language that is chosen is in `world.settings.language`, such as `"nl"`, and is empty as long as nobody chose. Set it there if a rule should change it.

## Words that depend on a number

`{stars|one=star|other=stars}` has a word for each kind of number. Which kinds there are depends on the language:

| Language | Forms |
|---|---|
| English, Dutch, German, Swedish and many others | `one`, `other` |
| French, Portuguese | `one`, which is also for 0, and `other` |
| Polish, Russian, Ukrainian | `one`, `few`, `many`, `other` |
| Czech, Slovak, Romanian | `one`, `few`, `other` |
| Japanese, Chinese, Korean | `other` |

`other` is always there and is for everything that has no form of its own. Point at the name of a language to see its forms. For a single number, write it down: `{stars|0=nothing|one=a star|other=some stars}`.

The same works with words in place of numbers, for example for a hero who can be somebody else: `{who|knight=He|other=She} is here`.

## Notes for whoever translates

A short word can mean two things. `{note: …}` tells them apart, and only the page **Translations** shows it: `Open{note: on a door}` and `Open{note: a shop is open}` are two texts in the list, and the game says `Open` for both.

## When you change your own words

If you change a text in a scene or a table, its translations go along. They get a yellow mark, because they may not fit any more. Look at each of them, and click the mark if it still does. **Only what is open** lists these and the missing ones.

If you change a text in the code, the old one stays at the end of the list, in gray. The three dots next to it move its translations to the new text.

## Give it to a translator

In the menu with the three dots at the top, **Copy everything for a spreadsheet** puts the list into the clipboard, with a column for each language. Paste it into any spreadsheet and send that. When it comes back, copy it with its first line and choose **Paste translations from a spreadsheet**. Empty fields change nothing, and **Undo** takes everything back.

## Before you publish

- **Look at every scene in every language.** Many languages need more space than English, German often a third more. A text with a **Width** goes on below where it is longer than that. With **Shrinks** on as well, it gets smaller instead, which is what the ready-made buttons, sliders, choices and entries do. Leave room all the same, because small letters are hard to read.
- **Look at the letters.** The fonts of the engine have Latin, Greek and Cyrillic ones. For others, such as Chinese or Japanese, put a [font](editor.md#fonts) that has them into the folder `fonts`. It steps in where the font of a text does not have a letter.
- Languages that are written from right to left, such as Arabic and Hebrew, do not work yet.

If you write your game in another language than English, choose that one under **Language** on the page **Project** of the [settings](editor.md#settings). It decides which forms your own texts have, and what the player finds in the list.

## The files

Each language is a [text file](files.md#languages) in the folder `languages`. Two people can translate at the same time, and Git can merge what they did.
