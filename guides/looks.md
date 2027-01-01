# Colors, glass, sizes, fonts, icons, animations

Dark, light, glass or like Windows is a setting: Settings > Look. Come here for everything else. Constants and functions without a file are in `src/main.rs`.

Change one thing, build, look at it: [build.md](build.md#look-at-it).

## Colors

Colors are written as `0xRRGGBB`. Opacity is added with `fade`, from 0 to 1. `mix_color` goes from one color to another.

| What | Where |
|---|---|
| Text and icons | `ink`: white on dark, dark on light. Use it for everything that has to be read |
| Text over the cover of a song | `ink_at`, `two_toned`: also look at how dark the cover is there |
| Warnings, recording, delete | `RED`, `RED_TEXT` for red words |
| Good and warm marks | `GREEN`, `ORANGE` |
| The tile without a cover | `PURPLE_TILE` |
| Bars and progress of a song | `accent`, taken from the cover in `src/artwork.rs`. Without a cover it is `PURPLE` |
| Sticky notes | `STICKY` |
| People without a picture | `PEOPLE_COLORS` |
| Ground of the light look | `LIGHT` |
| Ground of the dark look | `base` in `draw`: the 0 is black |
| Settings window | `GROUND` in `src/options.rs`: dark first, then light. With the glass background it is glass too, and `SOFT` there says how blurred |

To use one fixed color instead of the one from the cover, look in `draw` for the line that starts with `let accent` and give it your color.

When the text turns dark: `look_behind` measures how bright it is behind the glass and compares it with `BRIGHT` and `DIM`. They are apart on purpose, so the text doesn't flicker between the two. Keep `BRIGHT` above `DIM`.

## Glass

All in `src/glass.rs`.

| To change | Look at |
|---|---|
| How dark or light the glass is | `live_tone`: `center`, `edge` and `floor` of a `Tone`. Lower is darker |
| How colorful | `saturation` in `live_tone` |
| How wide the bent edge is | `BAND` |
| How much it bends | `REFRACTION`, `THICKNESS` |
| How blurry | `FROST`, and `EDGE_FROST` at the edge |
| The bright line around it | `RIM` |
| Glass made of the cover | `COVER`, `LIGHT_ART` |

The test `stays_readable_under_white_and_dark_text` fails when text could no longer be read on it. Don't loosen the test, choose a weaker glass.

Glass is the most expensive thing on the screen. More blur, or a smaller `SHRINK`, costs processor time while the island is open.

## Sizes

| Size | Where |
|---|---|
| Open island | `PANEL_WIDTH`, `PANEL_HEIGHT` |
| Open, with nothing playing | `EMPTY_SIZE` |
| Closed | The other arms in `retarget`, and `COMPACT_HEIGHT` |
| Line over a fullscreen program | `STRIP_WIDTH`, `STRIP_HEIGHT` |
| Round corners | `OPEN_CORNER` |
| Curves where it meets the top of the screen | `FLARE` |
| Settings window | `BODY` in `src/options.rs`, and `SIZE` for its shadow around it. `CORNER` for the round corners |

Before you change `PANEL_WIDTH` or `PANEL_HEIGHT`: many places are fixed numbers made for 380 by 186. After a change look at every tab. These need care: `CONTROLS_Y`, `DOTS_Y`, `PROGRESS_Y`, `VOLUME_Y`, `PLAY_Y`, `COVER_SIZE`, `ASK_BOX`, `ANSWER_AREA`, `CLIP_ROW`, `POCKETS` in `src/packer.rs`, and `SCREEN`, `PILL` and `SLIDER` in `src/editor.rs`. Making only the height a little bigger is the easiest.

To make everything bigger at once, the Windows setting for scaling does it without code.

## Fonts and icons

| What | Where |
|---|---|
| Normal text | `TEXT` |
| Bold text | `BOLD` |
| Icons | `ICONS`, a font that comes with Windows |

Another font must be installed on the computer. Letters get wider or narrower, so check the long texts: titles, answers, names of files.

An icon is one character of the icon font, written like `"\u{E711}"`. Search the web for "Segoe MDL2 Assets icons" for the list, then draw it like text:

```rust
self.canvas.text("\u{E711}", ICONS, 12.0, self.ink(opacity), area, Align::Center);
```

Icons that no font has are drawn from shapes: `draw_logo` and `draw_icon` show how, with `Canvas::fill`, `Canvas::shape`, `Canvas::line` and `Canvas::arc`. Pixel art is a list of rows, drawn with `paint` in `src/pixels.rs`.

The round marks in the corner of each tab are in `draw_logo`. The icon of the program is in [name-and-logo.md](name-and-logo.md).

## Animations

Most movement is a `Spring` (`src/motion.rs`): it has a `value`, a `target`, and goes there by itself. `retarget` sets targets, `frame` moves every spring a step.

`Spring::step` takes the time, the stiffness (higher is faster) and the damping (1 stops without swinging, less than 1 swings over a little).

| Movement | Spring in `frame` | Now |
|---|---|---|
| Opening | `width`, `height`, `open` | 260, 0.74 |
| Closing | The same three | 420, 1.0 |
| Turning to another tab | `turn` | 320, 1.0 |
| New song: the cover | `arrival` | 190, 0.68 |
| New song: the title | `slide` | 150, 1.0 |
| Button under the mouse | `button_focus` | 700, 0.7 |
| A clip that was just saved | `clip_pop` | 220, 0.5 |
| Glass getting clear | `clear` | 120, 1.0 |

To add one:

1. A field of the type `Spring` in `App`, and `Spring::default()` for it in `main`.
2. In `frame`, next to the others, a line like this, or it never moves:

```rust
moving |= self.your_spring.step(step, 300.0, 1.0, self.animations);
```

3. Set its `target` where the thing happens, then call `retarget`.
4. Use its `value` in the drawing. It can go a little below 0 and above 1, so `clamp` it for an opacity.

Always pass `animations`. It is off for people who turned animations off in Windows, and then the spring jumps to the end.

For something that runs once with a fixed length, keep the time it started and work out how far it is, like `src/landing.rs` does. `frame` has to say `moving` for as long as it runs.

## The closed island

The small shape at the top, with the clock, or with the song.

| To change | Where |
|---|---|
| Its width | `retarget`: one arm for each case. 72 with only the clock, 272 while a song plays, 236 while it is paused |
| Its height | `COMPACT_HEIGHT` |
| The clock | `draw`, below `time_opacity`. The text is made in `src/media.rs` and arrives as `time` |
| Cover, title and moving bars | `draw_track`, the parts with `small` and `live` |
| Faces in a call | `draw_small_faces`, `small_faces_width` |
| A new ping, for 5 seconds | `show_ping_box`, `draw_ping_box`, `PING_BOX` |
| Red dot while recording | `draw_recording_mark` |

To show something of your own there:

1. Give it room: a wider arm in `retarget`, above the ones it should win from.
2. Draw it in `draw`, inside `if time_opacity > 0.0`, and multiply its opacity by `time_opacity`, so it fades when the island opens.
3. When what it shows changes, call `retarget`.
4. If it changes by itself over time it needs a timer: [background.md](background.md#a-timer). Once a second is plenty for something that is always there.

The closed island is black on purpose, on every background, so white text is right there. While it is a line over a fullscreen program it shows nothing but that line. Keep it so.
