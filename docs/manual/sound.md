# Sound and music

Put WAV or OGG files into the folder `sounds` of your project. **Add pictures, sounds, fonts or maps** in the menu of the **+** above the files copies them there. You can also drag them from your file manager into the window.

WAV suits short sounds, because it is quick to read. OGG suits music, because the files are much smaller. The common kinds of WAV work: 8, 16, 24 and 32 bits, with one or two channels.

Click a sound in the list to hear it and to see its shape. A double click opens it in your sound program. When you save it there, the running game plays the new one from then on.

![The page of a sound](../images/sound.png)

## Without code

Drag a sound from the list into the scene. This makes an object with a [sound](objects.md#sound), and its field **Play** says how it is played:

- **Once** when the object appears. Give this to things that are made while the game runs, such as an explosion. The sound is heard to its end, even if the object is gone before.
- **Loop**, again and again for as long as the object is there, such as a fire or an engine.
- **Music**, again and again until other music starts. It goes on in the next [level](code.md#change-the-level). If that level has the same music, it does not start over.

If a rule changes the values of a loop, such as **Volume** or **Pitch**, you hear it at once.

Loops and music are never cut off, however many there are. Of the sounds that play once, the 64 newest are heard. A loop that comes from a place is only mixed while it can be heard: past its [reach](#sounds-that-come-from-a-place) it costs nothing, so a world full of humming machines is still cheap to listen to.

## From a rule

```rust
pub fn clang(world: &mut World) {
    for id in world.basket.ids() {
        if world.touches.of(id).any(|touch| touch.is_new) {
            let place = world.objects.place(&world.place, id).position;
            world.sounds.play_at("clang.wav", place);
        }
    }
    if world.keys.pressed("again") {
        world.sounds.play(Sound { volume: fx!(0.5), vary: fx!(0.1), ..Sound::of("click.wav") });
    }
}
```

| Code | What it does |
|---|---|
| `world.sounds.play("click.wav")` | Plays a sound once |
| `world.sounds.play_at("clang.wav", place)` | Plays it once, from a place in the world |
| `world.sounds.play_music("theme.ogg")` | Starts music, and fades out the music from before. If it is already playing, it goes on. |
| `world.sounds.stop_music()` | Fades the music out |
| `world.sounds.music()` | The file of the music that is playing, or `None` |
| `world.sounds.set_volume("music", fx!(0.5))` | Sets how loud a group is |
| `world.sounds.volume("music")` | How loud a group is |
| `world.sounds.set_effects("effects", effects)` | Makes a group [muffled, or gives it a hall or an echo](#muffled-hall-and-echo) |
| `world.sounds.effects("effects")` | What was set for a group |

In place of a name, each of them also takes a `Sound { … }` with the same fields as the component.

If you rename a file in the editor, your code follows. If your code or a scene wants a sound that does not exist, **Problems** says so, and the game goes on without it.

If the same sound starts several times in one tick, it is played once. Ten enemies that burst together are not ten times as loud.

## Sounds that come from a place

A sound that comes from a place is louder in the middle of the view than at its edge, and is heard on the side where it is. **Reach** says at what distance nothing is left of it. What counts is the middle of the [camera](objects.md#camera), and not the player.

`play_at` without a `reach` can be heard a little beyond the edge of the view. An object without a **Reach** sounds the same everywhere.

If you select an object with a **Reach**, the scene shows it as a circle.

## Sounds that do not get boring

A shot that sounds the same a hundred times is tiring. **Vary** makes each one a little higher or lower. 0.05 to 0.1 is enough for most.

A step or a hit is even better with several recordings. Click the **+** next to **File** and choose more of them, or write their names with commas between them in a rule. Each time, one of them is played, and never the same one twice in a row:

```rust
pub fn step(world: &mut World) {
    if world.keys.pressed("right") {
        world.sounds.play("step1.wav, step2.wav, step3.wav");
    }
}
```

Music with several files plays one of them until other music starts.

This chance has nothing to do with `world.random`, so it never changes what happens in the game.

## Muffled, hall and echo

A sound can be changed on its way to the ear:

- **Dull** muffles it, as behind a wall or under water.
- **Hall** lets it ring on, as in a large room. **Hall size** says how large.
- **Echo** lets it come back, again and again, quieter each time. **Echo after** says after how many seconds.

Each is from 0, which is off, to 1.

Try it, for a cave: add an empty object, add the component [Acoustics](objects.md#acoustics) to it, set **Hall** to 0.6 and **Hall size** to 0.8, and put the object where the cave is. Drag the corners of its frame until it is as large as the cave. Start the game, and play a sound while the camera is inside of the frame.

What counts is the middle of the [camera](objects.md#camera), as for [sounds from a place](#sounds-that-come-from-a-place). Without a **Group**, an area changes the group `effects`, so that the music stays as it is. Where areas lie over each other, the most of each effect counts.

With a **Size** of 0 by 0, an area is everywhere. That muffles the music while a [pause menu](interface.md#3-let-it-pause-the-game) is open: add the component to the outermost object of the menu, set **Size** to 0, 0, **Dull** to 0.7 and **Group** to `music`. The effect ends when the menu is closed.

From a rule, it is one call:

```rust
pub fn dive(world: &mut World) {
    if world.keys.pressed("down") {
        let under_water = Effects { dull: fx!(0.8), ..Effects::default() };
        world.sounds.set_effects("all", under_water);
    }
    if world.keys.pressed("up") {
        world.sounds.set_effects("all", Effects::default());
    }
}
```

It stays until it is set again. A change takes a moment, so that nothing clicks. These effects are only heard: they change nothing in the game, and a run is the same with them and without.

## Let the player set the volume

Every sound is in a group: `music` for music, and `effects` for the rest. With **Group** you can make your own, such as `voices`. The group `all` is every sound.

```rust
pub fn quieter(world: &mut World) {
    if world.keys.pressed("quieter") {
        let volume = world.sounds.volume("music") - fx!(0.1);
        world.sounds.set_volume("music", volume.max(fx!(0)));
    }
}
```

The volumes stay when the level changes, and after `world.restart()`, like all [settings](code.md#let-the-player-choose-settings). An exported game also remembers them until the next time. So only set them when the player asks for it: a rule that sets them at every start would undo what the player chose. To make a single sound quieter for good, change its own **Volume**.

While you play in the editor, every run starts with full volumes, unless you [keep the progress between runs](code.md#save-progress).

## In the editor

You hear the game while you play it, and while you watch a run again. When you freeze it, go back or go forward, it is silent.

The slider above the game sets how loud all of this is, together with the sounds that you try out from the list. It starts in the middle, and the editor remembers it. **Mute the game**, with the loudspeaker beside it, turns the game off until you turn it on again. Neither changes the game: others hear it as loud as you made it.

## Without loudspeakers

A game plays the same without any. On Linux it needs the library `libasound.so.2`, which almost every desktop has, and is silent without it. If other loudspeakers are chosen while it runs, it changes over by itself.

## In a browser

A browser plays nothing before the first click or key on the page. Music that was started before is heard from that moment on.
