# Buttons, sliders, text fields, pages, shortcuts

How a click travels, once, because every recipe here is a part of it:

1. `window_proc` gets the mouse from Windows and calls `mouse_move`, `mouse_down` or `mouse_up` on `App`.
2. `panel_point` turns the pixel into a place on the island, in units, from its left edge.
3. `control_at` turns the place into a `Command`, or `None`. **It is the only place that decides what can be clicked.**
4. While the mouse moves, that command is in `hovered`. When the button goes down it is in `pressed`.
5. `mouse_up` runs the command, but only if it is still the one that was pressed.
6. A command that `mouse_up` has no arm for falls to its last arm, which sends it to the thread that talks to the player. That ignores what it doesn't know. **So a forgotten arm is no error, the button just does nothing.**

Everything below is in `src/main.rs` unless it says otherwise.

## A button in the row at the bottom

Discord and Clips have such a row. `controls` gives the list for the tab, `control_spot` places it, and hovering and pressing are animated for you by `button_focus`. That has 5 places, so 5 buttons a tab at most.

The example adds a button to Clips that plays the newest clip.

**1.** In `src/media.rs`, add to `Command`:

```rust
NewestClip,
```

**2.** Add it to the row, and raise the number:

```rust
const CLIP_CONTROLS: [Command; 4] = [Command::Record, Command::LastSeconds, Command::Microphone, Command::NewestClip];
```

The order is the order on the screen, 50 apart. Four fit next to each other, with room to spare.

**3.** Say what it does, in the big `match command` in `mouse_up`, above the last arm. Every arm there ends with `Ok(())`:

```rust
Command::NewestClip => {
    if let Some(clip) = self.clips.first().cloned() {
        shelf::open_file(clip);
    }
    Ok(())
}
```

**4.** Draw it, in the loop over `self.controls()` at the end of `draw_clips`. Add this before `} else if self.recorder.records {`, because everything that has no branch of its own is drawn as the record button:

```rust
} else if command == Command::NewestClip {
    self.canvas.fill(circle, radius, lit(false, focus));
    self.canvas.text("\u{E768}", ICONS, 13.0, self.ink(opacity), circle, Align::Center);
```

**5.** Say what it does when the mouse is on it, in the `match self.hovered` at the top of `draw_clips`, above the first arm that starts with `_ if let Some(recording)`:

```rust
Some(Command::NewestClip) if self.clips.is_empty() => "No clips yet".into(),
Some(Command::NewestClip) => "Play the newest clip".into(),
```

**6.** Check it: `cargo test --no-default-features`. The row can't be drawn into a picture by a test, because it needs all of `App`. To see it, run the app, as in [build.md](build.md#look-at-it).

The same for the other tabs:

| Tab | The list | Drawn in |
|---|---|---|
| Music | `CONTROLS`, and `controls` picks a part of it by position, so check the numbers there | `draw_icon`. Its last arm draws the arrows |
| Discord | `VOICE_CONTROLS`, also cut by position: without a call only the first two | `draw_voice`. What has no arm looks like Leave |
| Clips | `CLIP_CONTROLS` | `draw_clips` |
| Clip editor | `CONTROLS` and `SPOTS` in `src/editor.rs`, one place for each button | `Editor::draw` |

## A button anywhere in a tab

Use one constant for the place, for both drawing and clicking, so they can't drift apart. The example goes on with the Water tab from [tabs.md](tabs.md) and adds a button that counts one up. For a tab that is there already, put the constant and the drawing next to what that tab has.

**1.** In `src/media.rs`, add to `Command`:

```rust
Drink,
```

**2.** In `src/water.rs`, add the place, and draw it at the end of `draw`. `is_lit` is new: add it to what `draw` takes, after `glasses`.

```rust
// From the left edge of the island. Drawing and clicking both use it.
pub const ADD: Rect = Rect::new(22.0, 124.0, 110.0, 30.0);
```

```rust
is_lit: bool,
```

```rust
let button = Rect { x: left + ADD.x, ..ADD };
canvas.fill(button, 15.0, ink(if is_lit { 0.24 } else { 0.14 }));
canvas.text("One more", TEXT, 13.0, ink(1.0), button, Align::Center);
```

The test in that file calls `draw` too. Give it `true` there, after the `3`.

**3.** Pass it on, in `draw_water`:

```rust
let is_lit = self.hovered == Some(Command::Drink);
water::draw(&self.canvas, left, self.glasses, is_lit, |strength| self.ink(strength * opacity));
```

**4.** Make it clickable: in `control_at`, in the last `match self.tab`, above `_ => None`:

```rust
Tab::Water if water::ADD.contains(x, y) => Some(Command::Drink),
```

**5.** Say what it does, in `mouse_up`, above the last arm:

```rust
Command::Drink => {
    self.glasses += 1;
    Ok(())
}
```

**6.** Check it: `cargo test --no-default-features`, then look at the picture the test drew.

If two things lie on top of each other, the one that comes first in `control_at` wins.

A command can carry a value, like `Command::File(usize)`. Use that for lists: one command for each place in the list. It has to stay small and copyable, so a number is fine and a `String` is not.

## A slider

`slider`, `slider_spot`, `on_slider`, `drag_to`, `set_volume` and `draw_slider` belong together, and they only know the volume of a program (`AppVolume`). For another program's volume in a tab, return it from `slider`: dragging, scrolling and drawing then work by themselves. Find it with `AppVolume::find("name.exe")` when the tab opens, like `tab_shown` does for Discord, and keep it in a field of `App`.

For any other value, build it like the progress bar of the song:

| Part | Copy from | What to write |
|---|---|---|
| Place | `PROGRESS_X`, `PROGRESS_Y`, `PROGRESS_WIDTH` | Your constants |
| Found by the mouse | `on_progress`, and `Command::Seek` in `control_at` | A function and a command |
| Dragging state | `seeking`, an `Option<f32>` from 0 to 1 | A field in `App`, and `None` in `main` |
| Start | `mouse_down`, the `Command::Seek` branch | Set the field, call `SetCapture`, so the drag goes on outside the island |
| Move | `mouse_move`, `self.seeking.is_some()` | Update the field, `retarget`, return |
| Lost button | `mouse_move`, `self.seeking.filter` | Drop the field when the button is no longer down |
| Let go | `mouse_up`, inside `if self.is_dragging()` | Use the value, set the field to `None` |
| Counts as dragging | `is_dragging` | Add your field, or the island closes while you drag |
| Drawing | `draw_bar` | Takes the area and a level from 0 to 1 |

## A text field

Only one thing on the island can have the keyboard: `Chat` with its `typing` flag. The island normally never takes the keyboard, so `start_typing` asks for it and `end_typing` gives it back to the program that had it.

There are two fields: the question in Ask, and the name of a zip on the shelf. Copy the second one. `renaming` in `App` holds what is typed, and is `None` when nobody types.

| Part | Where |
|---|---|
| Open it | `start_renaming`: fill the field, then `start_typing` |
| Letters | `type_letter` gets every key and passes it to `type_name` while `renaming` is something. Add your field there the same way |
| Backspace, paste, longest text | `edit`, already written |
| Enter and Escape | `type_name` compares with `ENTER` and `ESCAPE` |
| Save, also when the island closes | `save_name`. `end_typing` and `WM_KILLFOCUS` in `window_proc` both call it |
| A click next to it | `mouse_down` ends the typing |
| Drawing, with the cursor | `draw_draft` |

The island stays open while `typing` is on, wherever the mouse is. So make sure every way out ends in `end_typing`.

A text field in the settings window is much less work: see [settings.md](settings.md#a-text-field). Prefer that for something that is typed once.

## A page inside a tab

The shelf has pages: files, all sticky notes, one sticky note. They are in `Page`.

1. Add a variant to `Page`.
2. `title` gives its heading.
3. `draw_shelf` has a `match` on the page. Add an arm that calls your drawing. `page_cell` splits `PAGE_AREA` into equal boxes.
4. `on_page` says what can be clicked on it. What it doesn't know closes the page.
5. Open it with a command of its own that calls `show_page`.

A click on the title leads back: `is_away` is true for every page but `Page::Files`, and `go_home` goes there. Turning to another tab and closing the island go back to `Page::Files` too.

`Page` is only looked at by Shelf. For pages in another tab add a field of its own to `App` and put it in `is_away`, `go_home`, `turn_to` and `collapse`.

## Scrolling

`scroll` gets the wheel, unless the mouse is on a volume slider. It turns to the next tab at the end, so anything of yours that scrolls has to come before that and `return`. Only do so while there is something left to scroll, as the answer in Ask does. Otherwise people get stuck in the tab.

## Keyboard shortcuts

A shortcut that works everywhere takes that key away from every other program, so add as few as you can.

There is one: Alt+F10 saves a clip. `keep_last_seconds` turns it on with `RegisterHotKey` while it is needed, and off with `UnregisterHotKey`. Its number is `SAVE_KEY`.

To change that key, change `VK_F10` or `MOD_ALT` in `keep_last_seconds`, then the text in `draw_clips` and in `options_shown` in `src/options.rs`, which both say Alt+F10.

To add a second one:

1. A number of its own, next to `SAVE_KEY`: `2`.
2. Register it in the same way. `RegisterHotKey` fails if another program has the key, so keep whether it worked and don't promise the key in a text if it didn't.
3. In `window_proc` the arm for `WM_HOTKEY` runs `save_last` for every shortcut. Make it look at the number first:

```rust
WM_HOTKEY => {
    with_app(match wparam.0 as i32 {
        SAVE_KEY => App::save_last,
        _ => App::your_function,
    });
}
```

Keep `MOD_NOREPEAT`, or holding the key down runs it over and over.

Other mouse actions, all in `window_proc`: the right button calls `shrink`, the middle one `pin`, and Ctrl with the right button closes the app.
