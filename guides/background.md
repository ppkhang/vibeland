# Threads, timers, saving

Functions without a file are in `src/main.rs`.

| You want to | Use |
|---|---|
| Ask the web, start a program, read many files | A thread |
| Do something small every few seconds | A timer |
| Know a number again after a restart | A file |
| Let the person choose something | A setting: [settings.md](settings.md) |

The main thread draws and hears the mouse. If it waits for something, the island hangs. If it does something too often, the computer gets warm.

## A thread

A thread can't touch `App`. It puts its result into a `static`, then posts a message, and the main thread takes it from there. `check_playlist` and `playlist_changed` are the smallest real example.

This one counts the files in the temp folder, for the Water tab from [tabs.md](tabs.md).

**1. The work**, in the file of your tab. Take the next free number: search all files for `WM_APP +`.

```rust
use std::sync::Mutex;
use std::thread;
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::UI::WindowsAndMessaging::{PostMessageW, WM_APP};

pub const COUNTED: u32 = WM_APP + 12;
pub static COUNT: Mutex<Option<u32>> = Mutex::new(None);

pub fn count(window: HWND) {
    // A window can't move into a thread, its number can.
    let window = window.0 as isize;
    thread::spawn(move || {
        let files = std::fs::read_dir(std::env::temp_dir()).map_or(0, |files| files.count() as u32);
        *COUNT.lock().unwrap() = Some(files);
        let _ = unsafe { PostMessageW(Some(HWND(window as _)), COUNTED, WPARAM(0), LPARAM(0)) };
    });
}
```

**2. Hear the message**, in `window_proc`, next to the arm for `PLAYLIST_CHANGED`:

```rust
water::COUNTED => {
    with_app(App::water_counted);
}
```

**3. Take the result**, in `impl App`:

```rust
fn water_counted(&mut self) {
    if let Some(files) = water::COUNT.lock().unwrap().take() {
        self.glasses = files;
        self.retarget();
    }
}
```

**4. Start it** where it is needed, for example in `tab_shown` or in the arm of a command in `mouse_up`:

```rust
water::count(self.window);
```

Mistakes that are easy to make:

- Starting it from drawing, or on every mouse move. Start it once, and remember that it runs.
- Showing an old answer. If the question can change while the thread works, send the question back with the answer and compare, like `adding_title` in `playlist_changed`.
- Holding a lock during slow work. Do the work first, then lock, put it in, and let go.
- Windows functions that need COM. Call `CoInitializeEx` first in the thread, as `packer::start` does.
- A thread that runs forever and looks again and again. Let it wait for something, like `discord::run` waits for `Request`.

## A timer

If it can wait up to 10 seconds, no new timer is needed: add a line to `check_health`, which runs every 10 seconds anyway.

For one of your own:

**1.** A number of its own, next to `HEALTH_TIMER`, and how often, in milliseconds:

```rust
const WATER_TIMER: usize = 6;
const WATER_INTERVAL_MS: u32 = 60_000;
```

**2.** An arm in `window_proc`, under `WM_TIMER`, above the `_` arm. Without it your timer runs `pulse`, the one for the music:

```rust
WATER_TIMER => App::water_tick,
```

**3.** The function, in `impl App`. Do nothing while the island is hidden, and only redraw when something changed:

```rust
fn water_tick(&mut self) {
    if self.is_hidden() {
        return;
    }
    water::count(self.window);
}
```

**4.** Start and stop it in one place. `tab_shown` runs when the island opens, when it closes and when the tab changes, so it always knows:

```rust
if self.expanded && self.tab == Tab::Water {
    unsafe { SetTimer(Some(self.window), WATER_TIMER, WATER_INTERVAL_MS, None) };
} else {
    let _ = unsafe { KillTimer(Some(self.window), WATER_TIMER) };
}
```

Don't stop it in `collapse` and start it in `tab_shown`: closing calls both, and the start would come last. The first tick comes after the whole time, so if it should also happen at once, do it here too.

For smooth movement don't use a timer. Use a spring: [looks.md](looks.md#animations).

## Keep something in a file

`settings::file` gives the path of a file in the folder where Vibeland keeps its own. Read it once when the app starts, write it when it changes. This keeps the glasses of the Water tab.

**1.** In `main`, inside `APP.set(Some(App {`, read it instead of starting at 0:

```rust
glasses: settings::file("water.txt").and_then(|file| std::fs::read_to_string(file).ok()).and_then(|text| text.trim().parse().ok()).unwrap_or(0),
```

**2.** Write it where it changes:

```rust
if let Some(file) = settings::file("water.txt") {
    let _ = std::fs::write(file, self.glasses.to_string());
}
```

- A missing or broken file must give a normal start, never a crash. That is what `unwrap_or` is for.
- Write when something changed, not in the drawing and not on a timer.
- For a list, one line for each thing, as `Shelf` does with `shelf.txt`.
- For something that would hurt to lose, write a second file and rename it over the first one, as `settings::change` does.
- No passwords, tokens or keys: [rules.md](rules.md#no-secrets-in-files).

## The warning about the PC

A small plaster shows when the drive C: is nearly full or the processor is busy for long. It is in `src/health.rs`, checked by `check_health`, and told on the shelf. Nothing shows while the Shelf tab is hidden.

| To change | Constant |
|---|---|
| Warn below this many gigabytes | `FULL`, and `ROOMY`, where it stops again |
| Warn above this load, from 0 to 1 | `BUSY`, and `CALM`, where it stops again |
| For how many checks in a row | `BUSY_CHECKS`. A check is every 10 seconds |

Keep the two values of each pair apart, or the warning flickers. The words are in `Health::trouble`.
