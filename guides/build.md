# Build, test, look, install, undo

All commands run in the folder with `Cargo.toml`.

## What is needed

- Windows 10 or 11, 64 bit.
- Rust, from https://rustup.rs. The project is made with the GNU tools: `rustup default stable-x86_64-pc-windows-gnu`. The Microsoft tools (msvc) have not been tried. The code should build with them too, but without the icon.
- MinGW on the path, for example from WinLibs: `winget install BrechtSanders.WinLibs.POSIX.UCRT`, then open a new terminal. Rust's GNU tools need `dlltool` from it, or nothing builds. The icon needs `windres`, which comes with it.
- A few gigabytes free. The first build downloads what it needs from the web.

Ask the person before you install any of these.

## A way back

Do this before the first change.

- If the folder is a git repository: look at `git status` first. If there are changes that aren't yours, ask. Then make a branch.
- If it isn't: copy the folder without `target` to another place.

And keep the program that works now: copy the `.exe` they use to a second file next to it, with `-old` in its name.

## Build and test

```
cargo test --no-default-features
cargo build --release --no-default-features
```

Always with `--no-default-features`, so you test and build the same version. The result is `target/release/island.exe`.

Tests open no window and use the temp folder. A few are marked as ignored because they record the screen, use the person's accounts or show something. Leave those alone unless a guide tells you to run one.

One test reads these guides and checks that every file, function and constant they name still exists (`tests/guides.rs`). If it fails after you renamed something, change the guide.

To try only one part, add a piece of the name of the test:

```
cargo test --no-default-features shelf
```

## See a drawing without starting the app

A `Canvas` can draw into a picture. So put the drawing of something new in a function that takes a `&Canvas`, and write a test that saves a PNG. Then open the PNG and look at it. The person's screen stays as it is.

```rust
#[test]
fn it_draws() {
    crate::canvas::start_graphics();
    let canvas = Canvas::new(380.0, 186.0, 2.0).unwrap();
    canvas.clear(0xFF16161A);
    draw(&canvas, 0.0);
    canvas.copy().save_png(&std::env::temp_dir().join("look.png")).unwrap();
}
```

[tabs.md](tabs.md#add-a-tab-step-by-step) has a whole example. The third number of `Canvas::new` is the scaling, so 2 gives a picture twice as big. `clear` takes the opacity in front of the color: `0xFF` is solid.

Drawing that is a function of `App` can't be tested like that, because `App` needs its window.

Check at least: a long text, a light background (dark text on `0xFFF6F6F8`), and scaling 1 and 1.5.

## Look at it

Only one copy can run at a time. A second one closes itself without a word. So to see the real thing, the one that runs has to be closed first. **Ask the person before you do that**, and don't do it while they are in a game, a call or a recording.

1. It uses their own settings, shelf and buddy, so it looks the way they know it. To keep those out of a risky try, copy `settings.txt` from `%LOCALAPPDATA%\Vibeland` into `target/release` first. Then everything it writes stays there.
2. Let them close the app: Ctrl + right click on the island.
3. Start `target/release/island.exe`.
4. Let them try it. Tell them what is new and where.
5. Close it in the same way, and start their own again.

Try every tab, not only the one you changed. Also a light window behind the island, and a fullscreen video.

## Install

With the person's yes:

1. Close the app (Ctrl + right click on the island).
2. Copy the program that is there now to a second file, if you haven't yet.
3. Copy `target/release/island.exe` over the one they use, **with the same name in the same folder**. Then Start with Windows keeps working.
4. Settings, shelf and buddy are not touched by this. If `settings.txt`, `shelf.txt` and `buddy.txt` are in that folder too, leave them as they are.
5. Start it.

If copying fails with "in use", it still runs.

There is no installer, and nothing else to change in Windows.

## Updates

The Vibeland that people download updates itself once a day, from the releases on GitHub. The one you build doesn't: `FROM` in `src/update.rs` is empty unless `VIBELAND_UPDATES` is set while building. So nothing you change gets replaced, and there is no row for it in the settings.

It also means that new versions don't come by themselves anymore. Tell the person that.

For updates from your own fork, set `VIBELAND_UPDATES` to the address of its latest release, like `https://api.github.com/repos/<owner>/<repo>/releases/latest`. It takes a file called Vibeland.exe from there when the number in the tag is higher than the version in `Cargo.toml`.

## Undo

| What | How |
|---|---|
| The program | Close it, copy the `-old` one back under the usual name, start it |
| The code | Go back to the branch from before, or to the copy of the folder |
| A setting | Change the line in `settings.txt` while the app is closed. An older version skips lines it doesn't know |
| The buddy | Put the old `buddy.txt` back, or delete it for the usual one |

`target` holds only what was built. It grows large, and `cargo clean` empties it. Copy the finished program out first.
