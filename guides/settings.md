# Add or change a setting

All settings are lines in `settings.txt`, in `%LOCALAPPDATA%\Vibeland`. `src/settings.rs` reads and writes them. `src/options.rs` is the window. You can have a setting without a row in the window, but not a row without a setting.

- `settings::now()` gives the current ones, from anywhere, also from other threads. It is cheap.
- `settings::change(name, value)` writes one line and leaves the rest of the file alone, notes included.
- The file is read once, when the app starts. Someone who edits it by hand has to restart the app. The window changes things at once.
- `Settings::read` never fails. A line it can't use changes nothing, and what is missing keeps its default.

## Add a switch, step by step

The example is a switch that hides the dots at the bottom of the island. Its line in the file is `dots = off`.

In `src/settings.rs`:

**1.** A field in `Settings`:

```rust
pub dots: bool,
```

**2.** Its default, at the start of `Settings::read`. Choose the one that changes nothing for people who already have the app:

```rust
dots: true,
```

**3.** Its line in the file, in the `match` in `Settings::read`. The name is in lowercase here, whatever people write:

```rust
"dots" => settings.dots = is_on(settings.dots),
```

**4.** A test, at the end of `the_file_wins_and_bad_lines_change_nothing`:

```rust
assert!(Settings::read(&[""]).dots && !Settings::read(&["Dots = OFF"]).dots && Settings::read(&["dots = maybe"]).dots);
```

In `src/main.rs`:

**5.** Use it. The dots are drawn in `draw_dots` and clicked in `dot_at`, so both have to know. In `draw_dots` change the first `if`, and in `dot_at` the line with `is_near`:

```rust
if self.tab == Tab::Loft || !settings::now().dots {
```

```rust
let is_near = settings::now().dots && self.tab != Tab::Loft && place >= 0.0 && (y - DOTS_Y).abs() < 7.0;
```

In `src/options.rs`:

**6.** A variant in `Choice`, which is what a click in this window means:

```rust
Dots,
```

**7.** The row. In `options_shown`, under `Topic::Look`, make the card one row taller and add the row at the end. Rows count from 0:

```rust
items.extend([card(TOP, 3), Item::new(row(TOP, 0), "Background", Kind::Words(""), None)]);
```

```rust
items.push(switch(row(TOP, 2), "Show the dots", now.dots, Choice::Dots));
```

**8.** What the click does, in `choose`. `retarget` draws the island again:

```rust
Choice::Dots => {
    self.change("dots", on(!now.dots));
    self.retarget();
}
```

**9.** Check it: `cargo test --no-default-features`.

Hovering, the Tab key, Enter and Space work by themselves for everything that has a `Choice`.

If the setting starts or stops something (a thread, the recorder, the glass), changing the value isn't enough. Do it in `choose` as well, and only if `change` gave back `true`. `look_changed`, `agent_changed` and `toggle_tab` are examples.

## Other kinds of rows

| You want | Use | Example in `options_shown` |
|---|---|---|
| On or off | `switch(row(..), text, is_on, choice)` | "Start with Windows" |
| One of a few, next to each other | `picks`, with text, width, whether it is on, and the choice for each | "Clip length" |
| One of a list, one row each | `Kind::One` | The AIs |
| A button | `Kind::Button` in `end(row(..), wide, tall)` | "Open" for the buddy guide |
| A small link or icon | `Kind::Link`. A single letter is drawn as an icon | "Get it" |
| Plain words at the right | `Kind::Words` | "Save a clip" |
| A second, smaller line under any of them | `.about("...")` on the item | "Keep what I copy" |

Rows sit on a card: `card(top, rows)`. A second card goes 16 below the first, like in Ask. The window is 384 tall (`SIZE`) and the line of help text starts at 356. So from `TOP` there is room for 7 rows on one card. Ask is full.

## A number or a word instead of a switch

In `Settings::read`, only take values you know and keep the old one otherwise. `clip seconds` does this for numbers and `look` for words. If the value ends up in a web address or a message to another program, use `is_id`, which only lets letters and digits through.

## A text field

1. The setting, as above, as a `String`. `value.into()` is enough for `Settings::read`.
2. A variant in `Field`.
3. An arm in `Field::about`: the label, the name in the file, the saved value.
4. `Field::is_id`, if it may only be letters and digits.
5. The row in `options_shown`. Copy one from `Topic::Accounts`: the label is an item and the box is another one, with `Kind::Field` and `Choice::Fill`.
6. The gray text while it is empty, in `draw_options` under `Kind::Field`.
7. `save_field`. **Easy to miss:** the last `else` is for the Spotify fields and looks for the playlist. Give your field a branch before it, even if there is nothing to do.

`LONGEST_FIELD` limits it to 200 letters.

Never add a field for a password or a token. See [rules.md](rules.md#no-secrets-in-files).

## A new topic on the left

1. A variant in `Topic`.
2. A line in `TOPICS`: the topic, the word on the left, the heading. Raise the number in its type.
3. An arm in `options_shown`.

## Remove or rename a setting

Remove the row and the `Choice` first, then the use, then the field. The line in people's files does no harm, since unknown names are skipped.

For a new name, keep the old one working: `"new name" | "old name" => ...`. If both lines are in the file, the later one wins.
