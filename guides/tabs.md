# Tabs: add, change, reorder, hide, remove

A tab is one value of `Tab` in `src/main.rs`. There is no trait and no registration: each tab is an arm in a handful of `match` blocks. The compiler finds about half of them for you. The table shows the other half, which fail silently.

Hiding a tab needs no code: Settings > Tabs, or `hidden tabs = Clips, Shelf` in `settings.txt`. See [without-code.md](without-code.md).

## Every place a tab touches

All in `src/main.rs` unless it says otherwise.

| Place | What to do for a new tab | If you forget it |
|---|---|---|
| `Tab` | Add the variant | |
| `Tab::name` | The name in the settings and in `hidden tabs` | Build error |
| `TABS` | Add it where it should be in the row, and raise the number in `[Tab; 5]` | Build error if the number is wrong. Without the entry the tab can't be reached |
| `controls` | The row of buttons, or `&[]` | Build error |
| `slider` | `None`, unless it sets the volume of a program | Build error |
| `draw_logo` | The mark in the round icon at the top right | Build error |
| `mouse_up`, in `Command::Open` | What a click on the round icon opens, or `return` | Build error |
| `title` | The heading | **Silent**: it shows the name of the AI |
| `on_logo` | `false` if the round icon opens nothing | **Silent**: the icon grows under the mouse and does nothing |
| `draw` | One more `else if` that calls your drawing | **Silent**: the tab shows the music |
| `control_at`, last `match` | Which place is which `Command` | **Silent**: clicks do nothing |
| `DOTS_X` | Keeps the dots in the middle: 5 less for each tab you add, 5 more for each you take away | **Silent**: dots off center |
| `is_away`, `go_home` | Only if the tab has pages inside it | **Silent**: the title doesn't lead back |
| `tab_shown` | Only if something has to start when the tab opens and stop when it closes | **Silent**: it never starts, or never stops |
| `turn_to`, `expand` | Only if the tab reads files when it opens, like the shelf does with `shelf_changed` | **Silent**: old contents |
| The test `scrolling_skips_the_loft_and_leaves_it_the_way_you_came` | It lists the tabs in order | The test fails |

The settings window makes its row by itself from `TABS`. There is room for 7 tabs. For an 8th, make `SIZE` in `src/options.rs` taller.

`Tab::Loft` is a leftover that never opens here. Leave its arms alone.

## Add a tab, step by step

The example is a tab called Water that counts glasses of water. Replace `Water`, `water` and `glasses` with your own names. Do the steps in this order and build at the end.

**1. Put the drawing in a file of its own**, `src/water.rs`. It only needs a `Canvas`, so a test can draw it into a picture without opening a window.

```rust
// The Water tab: how many glasses today.
use crate::canvas::{Align, Canvas, Rect};
use crate::{BOLD, TEXT};

// `left` is where the island starts on the canvas. `ink` gives the text color for a strength from 0 to 1.
pub fn draw(canvas: &Canvas, left: f32, glasses: u32, ink: impl Fn(f32) -> u32) {
    let count = Rect::new(left + 22.0, 48.0, 336.0, 44.0);
    canvas.text(&glasses.to_string(), BOLD, 34.0, ink(1.0), count, Align::Left);
    let line = Rect::new(left + 22.0, 90.0, 336.0, 20.0);
    canvas.text("glasses today", TEXT, 13.0, ink(0.78), line, Align::Left);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::canvas::{fade, start_graphics};
    use crate::{DARK, PANEL_HEIGHT, PANEL_WIDTH, WHITE};

    #[test]
    fn the_water_tab_draws() {
        start_graphics();
        let canvas = Canvas::new(PANEL_WIDTH, PANEL_HEIGHT, 2.0).unwrap();
        canvas.clear(fade(DARK, 1.0));
        draw(&canvas, 0.0, 3, |strength| fade(WHITE, strength));
        let picture = std::env::temp_dir().join("vibeland-water.png");
        canvas.copy().save_png(&picture).unwrap();
        println!("{}", picture.display());
    }
}
```

**2. Tell `src/main.rs` about the file.** Add it to the `mod` lines at the top:

```rust
mod water;
```

**3. Add the variant** to `Tab`, and its arm in `Tab::name`:

```rust
Water,
```

```rust
Tab::Water => "Water",
```

**4. Put it in the row.** In `TABS` raise the number and add the tab. In `DOTS_X` go 5 down:

```rust
const TABS: [Tab; 6] = [Tab::Music, Tab::Discord, Tab::Claude, Tab::Shelf, Tab::Clips, Tab::Water];
```

```rust
const DOTS_X: f32 = 163.0;
```

**5. Say that it has no row of buttons and no volume.** In `controls` add it to the arm that returns `&[]`, and in `slider` to the arm that gives `None`:

```rust
Tab::Claude | Tab::Shelf | Tab::Loft | Tab::Water => return &[],
```

```rust
Tab::Claude | Tab::Shelf | Tab::Loft | Tab::Clips | Tab::Water => None,
```

**6. Give it a heading.** In `title`, above the `_` arm:

```rust
(Tab::Water, _) => "Water",
```

**7. The round icon.** In `draw_logo` add an arm that draws a small mark around `x`, `y`, no more than 6 away from the middle. This one is a drop:

```rust
Tab::Water => {
    self.canvas.fill(Rect::new(x - 3.6 * size, y - 1.8 * size, 7.2 * size, 7.2 * size), 3.6 * size, dark);
    self.canvas.shape(x, y, &[(0.0, -5.0), (2.6, 0.0), (-2.6, 0.0)].map(|(across, down)| (across * size, down * size)), dark);
}
```

It opens nothing, so in `on_logo` add it to the arm that gives `false`, and in `mouse_up`, inside `Command::Open`, to the first arm that returns:

```rust
Tab::Loft | Tab::Water => false,
```

```rust
Tab::Loft | Tab::Water => return,
```

If it should open something, leave `on_logo` alone and give `Command::Open` a pair instead: the end of the program's path, to bring its window up if it runs, and a link or program to open if it doesn't. Like `("\\spotify.exe", "spotify:")`.

**8. Remember the number.** Add a field to `struct App`, and its first value in `main`, inside `APP.set(Some(App {`:

```rust
glasses: u32,
```

```rust
glasses: 0,
```

This is forgotten when the app closes. [background.md](background.md#keep-something-in-a-file) shows how to keep it.

**9. Draw it.** Add a function to `impl App`, next to `draw_clips`:

```rust
fn draw_water(&self, left: f32, opacity: f32) {
    self.draw_logo(left, opacity);
    self.draw_heading(left, opacity);
    water::draw(&self.canvas, left, self.glasses, |strength| self.ink(strength * opacity));
}
```

In `draw`, above `} else if self.tab == Tab::Clips {`:

```rust
} else if self.tab == Tab::Water && open > 0.3 {
    self.draw_water(left, details);
```

Keep `open > 0.3`. Below that the island is nearly closed and shows the song or the clock instead.

**10. Fix the test** `scrolling_skips_the_loft_and_leaves_it_the_way_you_came`. It scrolls down once for each tab, so it needs one more step and one more tab:

```rust
let down = [(); 6].map(|()| {
```

```rust
assert!(down == [Tab::Discord, Tab::Claude, Tab::Shelf, Tab::Clips, Tab::Water, Tab::Water]);
```

**11. Put the new file on the map.** Add a row to the table of files in [code-map.md](code-map.md), or the guides test fails:

```text
| `src/water.rs` | The Water tab | main |
```

**12. Check it.** Run the tests, then look at `vibeland-water.png` in the temp folder (`%TEMP%`):

```
cargo test --no-default-features
```

The picture shows what `src/water.rs` draws. The heading, the round icon and the dots are drawn by `App` and are not in it, so keep the top 36 units and the bottom 14 free.

Next: a button in the tab is in [controls.md](controls.md#a-button-anywhere-in-a-tab).

## Where things go

Sizes are in units of the open island, which is `PANEL_WIDTH` by `PANEL_HEIGHT` (380 by 186). Windows scaling is handled for you.

| Area | Taken by |
|---|---|
| Top 9 to 35, from 22 | Heading (`draw_heading`) |
| Around (355, 22) | Round icon (`LOGO`) |
| Around (329, 22) | Gear (`gear_spot`) |
| 33 to 53 | A line of small text, if you want one, like in Clips |
| Around y 153 (`CONTROLS_Y`) | Row of buttons |
| Around y 179 (`DOTS_Y`), in the middle | Dots |

Keep 22 free at the left and right. The bottom corners are round (`OPEN_CORNER`, 34).

## Change a tab

Find its drawing first. Then look for the same tab in `control_at` for the clicks.

| Tab | Name in the code | Drawn by | Clicks found by |
|---|---|---|---|
| Music | `Tab::Music` | `draw_track`, `draw_time`, `draw_controls` | `controls`, `on_progress`, `on_slider` |
| Discord | `Tab::Discord` | `draw_voice`, `draw_people` | `controls`, `person_at`, `on_ping` |
| Ask | `Tab::Claude`, whichever AI it is | `draw_chat`, `draw_talk` | `ASK_BOX` in `control_at`, `cast_spot_at` for the buddy |
| Shelf | `Tab::Shelf` | `draw_shelf`, `draw_files`, `draw_notes` | `file_at`, `on_page` |
| Clips | `Tab::Clips` | `draw_clips`, `draw_editor` | `controls`, `clip_at`, `Editor::control_at` |

If you move something, change both the drawing and the place that finds the click. Most sizes are constants at the top of `src/main.rs` that both use.

To rename a tab, change `Tab::name` and `title`. The name of Ask is `ASK_TAB` in `src/bare.rs`. People who hid the tab have the old name in their `settings.txt`, so it comes back for them.

## Reorder

Change the order in `TABS`. The first one that isn't hidden is the one the island starts on. Then put the same order in the test from step 10.

## Remove

Hiding is better: it does the same for the person and nothing can break. Discord is hidden for as long as there is no Discord id.

To take a tab out for good, remove it from `TABS`, lower the number, and set `DOTS_X` 5 higher. Leave the variant and its arms: other code still names them. Then check these, which go to a tab by themselves:

- `expand` opens Clips right after a clip was saved. It asks `is_shown` first, which only looks at the settings and not at `TABS`.
- `file_dragged` goes to Shelf when a file is dropped.
- `Command::Bandage` in `mouse_up` goes to Shelf.
- `toggle_tab` in `src/options.rs` turns Shelf and Clips back on for the settings that need them.

The simplest way to stop all of them is one line at the top of `is_shown`: return `false` for that tab.

## Common mistakes

- Drawing without adding `left`, or adding `left` when looking for clicks. Drawing is on the canvas and needs `left + x`. `control_at` already gets the place from the left edge of the island.
- Drawing at full strength. Multiply every opacity by the one you were given, or the tab won't fade when you turn to it.
- Using white for text. Use `ink`: it turns dark on a light background.
- Heavy work in the drawing. It runs for every frame while something moves. See [background.md](background.md).
