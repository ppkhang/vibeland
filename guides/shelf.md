# The shelf: dropped files, notes, screenshots

Functions without a file are in `src/main.rs`.

Without code: hide the tab in Settings > Tabs, turn copied text into notes in Settings > Shelf, or set `file manager` in `settings.txt` to open another file manager. See [without-code.md](without-code.md).

## What happens to a dropped file

| Step | Where |
|---|---|
| Windows says a file is over the island | `DropTarget` in `src/shelf.rs` |
| The paths wait in `NEW_FILES`, and `SHELF_DRAG` is posted | `src/shelf.rs` |
| The island opens on the shelf and shows the pockets | `file_dragged`, `draw_pockets` |
| The file is let go over a pocket | `file_dragged` asks `pocket_at` in `src/packer.rs` |
| Hold: the path goes on the shelf | `Shelf::add` |
| Zip: it goes on the shelf and is marked. The person can click files to mark more, then press the box | `to_zip`, `Command::Zip` |
| Shrink: a thread makes a smaller copy | `start_packing`, `packer::start`, `make` |
| The new file comes back and takes the place of the files it was made from, if they were on the shelf. Those files themselves stay where they are on the drive | `Catch::Made`, then `caught` |

The shelf only keeps paths, in `shelf.txt`. The file itself stays where it is.

A file that is already on the shelf can be dragged onto the pockets too. `drag_out` in `src/shelf.rs` starts that. Let go close to where it was picked up (`SLIP`) or in no pocket, and nothing changes. Let go outside the island, and it is taken out (`TAKEN_OUT`).

## Common changes

| To change | Where |
|---|---|
| How many caught screenshots stay on the shelf | `MOST_CAUGHT` in `src/shelf.rs` |
| How big a picture may be after Shrink | `LONGEST_SIDE` in `src/packer.rs`, in pixels |
| Which files Shrink takes | The list of endings in `shrink` in `src/packer.rs` for pictures, `VIDEOS` in `src/shrinker.rs` for videos |
| How long made files are kept | `KEPT_FOR` in `src/packer.rs`. Files on the shelf always stay |
| How many files show at once | `file_places`, with `PEOPLE_SHOWN` and `PEOPLE_GAP`. Discord uses these two as well |
| What a click on a file does | `Command::File` in `mouse_up`. It opens the file (`open_file` in `src/shelf.rs`), or marks it while the zip box is there (`pick_for_zip`) |
| Words over the pockets | `HOLDS` and `SHRINKS` in `src/bare.rs`, and the rest in `draw_shelf` |

## Add a pocket

The example is a pocket called Copy that puts a copy of each file in the folder for made files. Every place that has to change:

| Place | What |
|---|---|
| `Pocket` in `src/packer.rs` | A variant |
| `POCKETS` in `src/packer.rs` | Raise the number, add a row with place, icon and name, and make the others narrower. Together they fill 14 to 366, with 8 between them |
| `make` in `src/packer.rs` | A branch at the top. **Everything it doesn't know gets shrunk, and the compiler doesn't tell you** |
| `file_dragged` | An arm in the `match` on the pocket. The compiler finds this one |
| `start_packing` | The word while it works. It says "Shrinking" for all but Zip |
| `draw_shelf` | What it says while a file is over the pocket. The compiler finds this one too |
| The test `a_drop_outside_the_pockets_is_held` in `src/packer.rs` | It drops at fixed places, so it fails once the pockets moved |

In `src/packer.rs`:

```rust
Copy,
```

```rust
pub const POCKETS: [(Pocket, Rect, &str, &str); 4] = [
    (Pocket::Hold, Rect::new(14.0, 62.0, 118.0, 82.0), "\u{E7C3}", "Hold"),
    (Pocket::Zip, Rect::new(140.0, 62.0, 70.0, 82.0), "\u{E7B8}", "Zip"),
    (Pocket::Shrink, Rect::new(218.0, 62.0, 70.0, 82.0), "\u{E73F}", "Shrink"),
    (Pocket::Copy, Rect::new(296.0, 62.0, 70.0, 82.0), "\u{E8C8}", "Copy"),
];
```

At the top of `make`:

```rust
if pocket == Pocket::Copy {
    let mut copied = 0;
    let results = files.iter().map(|file| {
        let ending = Path::new(file).extension().and_then(|ending| ending.to_str()).unwrap_or("copy");
        let target = free_name(folder, stem(file), ending);
        match (fs::copy(file, &target), target.to_str()) {
            (Ok(_), Some(target)) => {
                copied += 1;
                target.to_string()
            }
            _ => file.clone(),
        }
    });
    let results = results.collect();
    let news = if copied == 0 { "Couldn't copy those, so I kept them as they are".into() } else { format!("Copied {}", count(copied)) };
    return (results, news);
}
```

In `src/main.rs`, in `file_dragged`, in `start_packing` and in `draw_shelf`:

```rust
Pocket::Copy => self.start_packing(Pocket::Copy, files),
```

```rust
let doing = match pocket {
    Pocket::Zip => "Zipping",
    Pocket::Copy => "Copying",
    _ => "Shrinking",
};
```

```rust
Pocket::Copy => "Let go to make a copy".into(),
```

In the test, 250 across is where Shrink is now:

```rust
assert_eq!([(20.0, 100.0), (200.0, 100.0), (250.0, 100.0), (200.0, 20.0)].map(|(x, y)| pocket_at(x, y)), [
```

- `make` runs in a thread of its own, so it may take its time. It gives back the files for the shelf and one sentence to show.
- Use `free_name`, so nothing is ever replaced.
- When a file fails, give back its own path, as the example does. `caught` takes every file off the shelf that `make` got and didn't give back.
- The example only copies files. A dropped folder just goes on the shelf.
- The original stays as it is, always. See [rules.md](rules.md#their-files-are-theirs).

## New downloads

`watch_downloads` in `src/catcher.rs` sleeps until something changes in the Downloads folder of Windows, then `finished` picks the files that are done. Only while `keep downloads` is on do they go on the shelf, in `caught`. At the start it also takes what came after the shelf last changed (`older`), so nothing is missed while the app is closed and nothing that was taken off comes back.

| To change | Constant |
|---|---|
| How long they stay on the shelf | `DOWNLOAD_STAYS` in `src/shelf.rs`. The file itself is never touched |
| Endings that mean a file isn't done | `UNFINISHED` in `src/catcher.rs` |

A download that is also put on the shelf by hand stays like any other file.

## Sticky notes and screenshots

`src/catcher.rs` hears about every copy (`clipboard_changed`).

| To change | Constant |
|---|---|
| How many notes are kept | `MOST_NOTES`. The page shows them in 2 columns (`NOTES_ACROSS`), so take an even number |
| Longest text that becomes a note | `LONGEST_NOTE` |
| How many screenshots are copied and kept | `SNIPS_KEPT` |

Notes are only in memory and are gone when the app closes. That is on purpose, since people copy private things. `is_private` skips what password managers copy. Leave both as they are, unless the person clearly asks for notes that stay, and then tell them that copied text will be readable in a file.

What to do with something caught is decided in `caught`. Never open the island from there: it may be in the middle of a game.

## Check it

`cargo test --no-default-features` runs tests for the list, the names, zip and shrink with real files in the temp folder. Dragging can only be tried by hand, by the person or with their yes: drop a file you made for it, not one of theirs.
