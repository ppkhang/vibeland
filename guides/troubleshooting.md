# Troubleshooting

## It doesn't build

| Message | What it means |
|---|---|
| `non-exhaustive patterns: Tab::... not covered` | A new variant needs an arm there. This helps you: go through all of them. Same for `Command`, `Pocket`, `Agent`, `Mood` |
| `expected an array with a size of 5, found one with a size of 6` | Raise the number in the type of the list, like `[Tab; 6]` |
| `missing field ... in initializer of App` | A new field in `struct App` needs its first value in `main`. Same for `Settings`, whose first values are at the start of `Settings::read` |
| `cannot borrow self as mutable because it is also borrowed` | Copy what you need into a `let` first, then change `self` |
| `HWND cannot be sent between threads safely` | Give the thread the number of the window: [background.md](background.md#a-thread) |
| `cannot find function ... in windows::...` | The part of Windows it belongs to is a feature in `Cargo.toml`. The page of that function in the docs of the `windows` crate names it |
| `file not found for module cast` | Build with `--no-default-features` |
| `linker link.exe not found` | Rust uses the Microsoft tools and they aren't installed. Switch to GNU: [build.md](build.md#what-is-needed) |
| `error calling dlltool: program not found` | MinGW is missing or not on the path: [build.md](build.md#what-is-needed). Open a new terminal after installing it |
| `windres is missing, so the app gets no icon` | Only a warning. It comes with MinGW too |
| `failed to remove file ... island.exe`, access denied | It is running. Close it: Ctrl + right click on the island |
| `no space left`, or strange linker errors | The drive is full. `cargo clean` frees `target` |
| Warnings about code that is never used | If it is yours, you forgot to call it. These warnings are turned off for the usual build, so a missing call can go unnoticed |

## The guides test fails

It says which guide names something that isn't in the code. Either you renamed it, then change the guide. Or you removed it, then take it out of the guide.

A new file in `src` has to be named in [code-map.md](code-map.md). The test asks for that too.

## It builds, but

| What happens | Look at |
|---|---|
| Nothing starts | One is already running. Only one can. Or the island is hidden behind a fullscreen game |
| It starts, but shows the old version | Another copy started, for example with Windows. Look in Task Manager where it is: right click, Open file location |
| A new version doesn't come | Only the downloaded one updates itself, after a minute and then once a day, and never during a game. It is used from the next start |
| Ask isn't there | It is off at first. Settings > Ask |
| The new tab isn't there | Is it in `TABS`? Is it under `hidden tabs` in `settings.txt`? Discord only shows with an id |
| The button shows, but does nothing | `control_at` doesn't find it, or `mouse_up` sends it to the player with its last arm. Mind that clicks are without `left`, drawing is with it |
| The button works beside where it is drawn | Two different places. Use one constant for both |
| It is in the wrong place at another scaling | A number in pixels got mixed with units. Everything on `Canvas` is in units |
| It only changes after moving the mouse | Call `retarget` or `draw` after the change |
| An animation doesn't run | The line in `frame` is missing, or animations are off in Windows |
| Text can't be read on a light window | White was used instead of `ink` |
| It shows through while turning tabs | An opacity isn't multiplied by the one you were given |
| The setting is forgotten | Is it in `Settings::read`, spelled the same as in `settings::change`? Can the app write into its folder? |
| It hangs for a moment | Something slow runs on the main thread: [background.md](background.md#a-thread) |
| A function of `App` does nothing at all | `with_app` was already busy: [rules.md](rules.md#one-app-at-a-time) |
| My message or timer does something else | Its number is taken, or the arm in `window_proc` is missing. Timers without an arm run `pulse` |
| It uses the processor while nobody touches it | A timer that is never stopped, or a `moving` that never becomes false |
| It lies over a game | [rules.md](rules.md#never-take-over-a-game). Undo it before anything else |
| Ask says that something isn't installed, but it is | It only looks on the path and in the usual folders (`Agent::find`). Restart the app after installing |
| The buddy didn't change | Close the Ask tab and open it again. If there is a mistake in `buddy.txt`, the buddy says what it is |

## Find out what happens inside

- The app has no console, so `println!` shows nothing. In a test it does, with `cargo test --no-default-features your_test -- --nocapture`.
- For a look inside the running app, write a line to a file in the temp folder. Take it out again before you finish, and never write what people type or copy.
- Reading the tests at the end of a file is the quickest way to learn how its functions are meant to be used.
- If the code stops with a panic, the finished program just disappears. Try the same thing in a test, there you see the message.

## Before you ask for help

Say what you changed, the whole first error (the ones after it are often only a result of it), and whether `cargo test --no-default-features` passed before your change.
