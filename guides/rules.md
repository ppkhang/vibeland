# Rules that keep it working

Functions without a file are in `src/main.rs`.

## Never take over a game

The island lies on top of every window, so mistakes here hurt the most.

- `wanted_presence` in `src/screen.rs` decides how much of it may be there: `Presence::Normal`, `Presence::Tucked` over a maximized browser, `Presence::Strip` over a fullscreen program, `Presence::Hidden` over a game that owns the screen. Don't go around it.
- As a strip it lets clicks through (`let_clicks_through`). Hidden, it draws nothing. Every new way to open, draw or move has to check `is_hidden` and `is_strip`.
- Never bring the island to the front yourself. `stay_on_top` does it when it is safe.
- Never take the keyboard, except when the person clicked a text field (`start_typing`). A window that takes it can throw a game out of fullscreen.
- Nothing opens the island by itself. Show news the next time it is open. `caught` is the example. The closed island may show a ping for a moment (`show_ping_box`), but never over a fullscreen program.

## Stay light

It runs all day.

- When nothing moves and nothing plays, nothing should run. `run` sleeps until a message comes. Start a timer when you need it and stop it after.
- Nothing slow on the main thread: no web, no other programs, no big files, no waiting. The drawing happens there too, so everything would freeze. Use a thread: [background.md](background.md).
- Give back what only the open island needs, when it closes. `collapse` and `stop_glass` are the places.
- Respect `animations`. It is off for people who turned animations off in Windows. Springs do this by themselves if you pass it on.
- No new crate for something small.
- After adding a timer, a thread or a cache, compare memory and processor use in Task Manager with the version before, open and closed.

## Whole pixels

Pixel art has to stay on whole pixels, or its edges shimmer when it moves. Draw it with `paint` in `src/pixels.rs`, round the place of the picture, and move it in steps of its own pixel size, as `Buddy::draw` does. `Canvas::fill` with radius 0 is also much faster when all edges are on whole pixels. Text, glass and round shapes may move smoothly.

## No secrets in files

- Never write a password, token or key into `settings.txt`, the code, a log or a test. Sign-ins go through `Account` in `src/account.rs`, which gives them to Windows to keep (Credential Manager).
- The ids for Spotify and Discord are not secret. A client secret is, and it isn't needed.
- Copied text is only kept in memory (`notes`), and what a password manager marks as private is skipped (`is_private` in `src/catcher.rs`). Keep both.
- Text from outside never becomes part of a command or a script. Pass it as input or in a variable, as `ask_shell` in `src/agent.rs` and `zip` in `src/packer.rs` do.

## Their files are theirs

- The shelf only remembers where a file is. Zip and shrink write a new file into a folder called made, next to `settings.txt`, and never touch the original.
- When a file is dropped on the island, the answer to the other program must never be "moved", or that program deletes the original. That is `DropTarget::answer` in `src/shelf.rs`.
- Clips are deleted to the Recycle Bin (`recycle`), never for good.
- `settings.txt`, `shelf.txt` and `buddy.txt` in `%LOCALAPPDATA%\Vibeland` belong to the person. Don't replace or delete them.

## One `App` at a time

`with_app` lends out `App`. While it is lent out, a second call does nothing and gives no error. This happens when something inside handles messages of its own, like dragging a file out, a menu or a message box. Do it like `WM_MOUSEMOVE` in `window_proc`: take out what you need, let go of `App`, run the drag, then call `with_app` again.

## Leave these alone

| What | Why |
|---|---|
| Functions in `src/bare.rs` that do nothing | `src/main.rs` calls them. Removing them breaks the build and gains nothing |
| `Tab::Loft`, and code marked with the feature `cast` | Not used in this version. The compiler still wants the arms |
| `INSTANCE` in `src/bare.rs` | It keeps a second copy from starting |
| The arguments in `ask_program` in `src/agent.rs` and `start` in `src/claude.rs` | They keep the AI from reading files, running commands and going online |
| The flow in `src/recorder.rs`, `src/glass.rs` and `Canvas::begin` | Tuned for speed. Change the constants, not the flow, unless that is the task |

## Good manners

- Ask before you close the running app, install a build or delete anything.
- Keep each change small and build in between.
- Text in the app is short and in plain words, like the rest of it.
- If you rename something that a guide names, change the guide too. The test in `tests/guides.rs` tells you where.
