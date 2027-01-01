# Clips: recorder, length, editor

Functions without a file are in `src/main.rs`.

Without code: Settings > Clips turns on keeping the last 10, 20 or 30 seconds. See [without-code.md](without-code.md).

## How it works

`Recorder` in `src/recorder.rs` records the main screen and the sound in threads of its own, on the graphics chip. `App` only tells it what to do:

| Function | Does |
|---|---|
| `Recorder::keep` | Keep the last seconds, all the time |
| `Recorder::record` | Record from now until it is turned off |
| `Recorder::save` | Write the last seconds to a file |
| `Recorder::use_microphone` | With or without the microphone. `App::want_microphone` also remembers it |

It answers with `News`, which `recorder_news` turns into words and pictures. A clip is written under another name first and gets its real name when it is whole. Clips are in the Videos folder, in a folder with the name of the app (`recorder::folder`).

`update_keeping` decides whether the last seconds are kept: not with the screen off, and not while the Clips tab is hidden.

### On different PCs

Recording needs the video encoder of the graphics chip that shows the main screen. There is no fallback to the processor, it would slow down games.

- `Encoder::open` tries the encoders of that chip in turn. One that starts but never answers makes room for the next in `Encoder::work`. The one that worked is remembered in `WORKED`.
- AMD chips get `own_encoder` first, because the one Windows picks never answers on some of them.
- Without any encoder the news is `News::NoEncoder`, and nothing tries again by itself. After `News::Broken` it tries again after a minute.
- Screens wider or higher than `LONGEST_SIDE` are made smaller. Turned screens are turned back, without the pointer.
- Another main screen, or turning it, ends the file and starts a new one.

This was only ever run on AMD. If it fails on another chip, start with `a_silent_encoder_makes_room_for_the_next` below, it prints how many encoders there are.

## Common changes

| To change | Where | Mind |
|---|---|---|
| Quality of a clip | `BITRATE` in `src/recorder.rs`, in bits a second | Twice as much is twice the file, and twice the room for the last seconds |
| Pictures a second | `FRAMES` in `src/recorder.rs` | 60 costs more, right when a game needs the chip |
| Where clips are kept | `recorder::folder` | Old clips don't move along and no longer show |
| How many clips show at once | `CLIPS_SHOWN`, `CLIP_GAP`, `CLIP_ROW` | They have to fit next to each other |
| The key that saves a clip | [controls.md](controls.md#keyboard-shortcuts) | Three texts name the key |
| The words after saving | `recorder_news`, `say_clip_news` | "Saved" is also compared in `draw`, for the line over games |

`src/editor.rs` has a constant called `FRAMES` too. That one is how many small pictures its strip has.

## Another clip length

Say you want 60 seconds:

1. `Settings::read` in `src/settings.rs`, the arm for `clip seconds`: add 60 to the list. Anything that isn't in it is skipped.
2. `options_shown` in `src/options.rs`, `Topic::Clips`: add a pick to the row "Clip length", and make the picks narrower if the name of the row gets covered.

```rust
long("60 s", 60)
```

The last seconds are on a `Tape`: files in the temp folder, a new one every 5 seconds, about 1 megabyte for each second at the usual quality. Windows holds them in its own file cache and only writes them to the disk when memory gets short. Each file goes away with the last piece in it, even after a crash. Without room on the disk the pieces stay in the memory of the app. Tell the person when you go much higher.

## Making clips smaller

`src/shrinker.rs` does it, for the editor and for Shrink on the shelf.

| To change | Where |
|---|---|
| The size that fits on Discord | `DISCORD_LIMIT`, in bytes. `copied` has two texts that say 20 MB |
| Picture size and pictures a second for each quality | `STEPS`: least bits a second, height, pictures a second. The first one that fits wins, so keep the best on top |
| How often it tries again when the file came out too big | `TRIES` |

Leave CABAC on in `transcode`: without it busy clips ignore the size that was asked for, and every try only makes the picture smaller.

`plan` works out which step fits. It has tests, so run them after a change.

## The clip editor

| What | Where in `src/editor.rs` |
|---|---|
| Its buttons, and where they are | `CONTROLS` and `SPOTS`, in the same order. Raise the number of both |
| Preview, strip, size slider, copy button | `SCREEN`, `STRIP`, `SLIDER`, `PILL` |
| What can be dragged | `Grip`, `Editor::grip_at` |
| Shortest cut | `SHORTEST`, in seconds |
| All drawing | `Editor::draw` |

What the buttons do is in `mouse_up`: `Command::PlayCut`, `Command::MuteCut`, `Command::CopyCut`. `copy_cut` starts the work, `src/film.rs` plays and copies, `film_news` hears how it goes, `copied` says how it ended. After that the clip flies into the row: `src/landing.rs`, with `LANDS` for how long that takes.

## Check it

`cargo test --no-default-features` runs everything that needs neither the screen nor the graphics chip. These need one and are skipped:

| Test | What it does |
|---|---|
| `records_the_last_seconds` | Records the real screen for some seconds. Ask the person first |
| `every_picture_arrives_whole_and_in_turn`, `uneven_pictures_keep_their_time`, `colors_survive_the_way_into_a_clip`, `a_silent_encoder_makes_room_for_the_next`, `a_turned_screen_is_the_right_way_up_in_a_clip` | Use the graphics chip, show nothing |

Run one with its name:

```
cargo test --no-default-features colors_survive -- --ignored
```

After a change in `src/recorder.rs` run the five that use the chip, one after the other. For a real check let the person save one clip and play it.
