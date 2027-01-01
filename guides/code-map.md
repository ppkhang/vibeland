# Code map

One window, one big struct (`App` in `src/main.rs`), and a few threads that send it messages. Everything on the screen is drawn by hand on a `Canvas`.

## Files

| File | Job | Used by |
|---|---|---|
| `src/main.rs` | The window, `App`, tabs, mouse, keyboard, sizes, nearly all drawing. The constants for places and colors are at the top | |
| `src/options.rs` | The settings window: `Topic`, `Choice`, `Field`, and more functions of `App` | main |
| `src/settings.rs` | Reads and writes `settings.txt`. `settings::file` gives a path in the folder for its own files | everyone |
| `src/bare.rs` | Name, icons, texts, the buddy in Ask, and hooks that do nothing here. Inside the code this module is called `cast` | main, options |
| `src/canvas.rs` | Drawing: shapes, text, pictures. `Rect`, `fade`, `mix_color` | everything that draws |
| `src/glass.rs` | The glass: looks at what is behind the island, blurs and bends it | main, options, artwork |
| `src/motion.rs` | `Spring` and `mix`, for everything that moves | main |
| `src/emoji.rs` | Text with emojis in color | canvas |
| `src/pixels.rs` | Small pixel art: `paint`, the zip box, the plaster | main, buddy |
| `src/screen.rs` | What is in front: a game, a browser, the desktop. Decides `Presence` | main, activity |
| `src/media.rs` | `Command`, and the song that plays: reads it from Windows and controls it. `pick` says which player, `PLAYER` in `src/bare.rs` can keep it to one | main, volume |
| `src/artwork.rs` | The cover, its colors and its glass | main |
| `src/update.rs` | Swaps in newer releases. Does nothing in a version you build yourself | main |
| `src/volume.rs` | Volume of one program (`AppVolume`) | main |
| `src/playlist.rs` | Adds the song to a Spotify playlist, through the web | main |
| `src/discord.rs` | Calls, people, pings, through Discord's own pipe | main |
| `src/account.rs` | Signing in to Spotify and Discord, and simple web requests | playlist, discord |
| `src/agent.rs` | Which AI answers in Ask, and how each is asked | main, options, bare |
| `src/claude.rs` | Asking Claude. Also reads text from the clipboard (`pasted`) | agent, main |
| `src/clawd.rs` | Clawd, the buddy for Claude, and the moods of every buddy (`Critter`, `Mood`) | bare, buddy |
| `src/buddy.rs` | Reads and draws a buddy from a text file | bare |
| `src/activity.rs` | Whether a video, a game or Claude Code is running, for what Clawd wears | bare |
| `src/shelf.rs` | The shelf: its list, dragging in and out, icons, opening, Recycle Bin | main |
| `src/packer.rs` | Zip and shrink (`Pocket`) | main |
| `src/shrinker.rs` | Makes videos smaller | packer, film |
| `src/catcher.rs` | Copied text and screenshots | main |
| `src/recorder.rs` | Records the screen and the sound into clips | main |
| `src/film.rs` | Plays a clip in the editor and copies the cut | main, editor |
| `src/editor.rs` | The clip editor | main |
| `src/landing.rs` | The copied clip flying from the editor into the row | main |
| `src/health.rs` | Warns about a full disk or a busy processor | main |
| `build.rs` | Puts the icon into the program | |

Tests are at the end of each file. `tests/guides.rs` checks these guides.

## Start and end

`main` stops if a copy is already running (`INSTANCE`), makes the window, fills `App`, starts the threads and calls `run`. `run` waits for messages. While `moving` is true it calls `frame` for every picture the screen shows.

Ctrl + right click closes the window. Then `main` stops the recorder and the AI and ends the program.

## Threads

The main thread owns `App` and does all drawing. Nobody else may touch `App`. A thread puts its result in a `static` with a lock and posts a message. The window takes it from there.

| Thread | Started in | Lives | Gives back |
|---|---|---|---|
| `media::watch` | `main` | Always | `CURRENT`, then `MEDIA_CHANGED` |
| `discord::run` | `main` | Always, asleep without an id | `VOICE`, then `VOICE_CHANGED` |
| Playlist | `check_playlist`, `add_to_playlist` | One question | `FOUND` or `RESULT`, then `PLAYLIST_CHANGED` |
| Faces in a call | `load_faces` | Until loaded | `NEW_FACES`, then `FACES_CHANGED` |
| Ask | `ask_claude` | One answer | `ANSWER`, then `CLAUDE_ANSWERED` |
| Icons on the shelf | `shelf_changed` | Until loaded | `NEW_ICONS`, then `SHELF_CHANGED` |
| Zip and shrink | `packer::start` | One job | `CATCHES`, then `CAUGHT` |
| Clipboard | `clipboard_changed` | One copy | `CATCHES`, then `CAUGHT` |
| Recorder | `Recorder::tell` | While it records | `recorder::NEWS`, then `RECORDER_NEWS` |
| Clip editor | `film::open`, `film::copy` | One clip | `film::NEWS`, then `FILM_NEWS` |
| Wheel over a browser | `WheelCatcher::start` | While open over a browser | Mouse messages |

The other way round, `App` talks to two threads through channels: `commands` goes to `media::watch`, `requests` to `discord::run`.

## Messages

`window_proc` has an arm for each. The own ones count up from `WM_APP`.

| Number | Name | File |
|---|---|---|
| 0 | `MEDIA_CHANGED` | `src/main.rs` |
| 1, 2 | `FRONT_CHANGED`, `FRONT_MOVED` | `src/screen.rs` |
| 3 | `PLAYLIST_CHANGED` | `src/main.rs` |
| 4 | `VOICE_CHANGED` | `src/main.rs` |
| 5 | `FACES_CHANGED` | `src/main.rs` |
| 6 | `CLAUDE_ANSWERED` | `src/main.rs` |
| 7, 8 | `SHELF_DRAG`, `SHELF_CHANGED` | `src/shelf.rs` |
| 9 | `CAUGHT` | `src/catcher.rs` |
| 10 | `RECORDER_NEWS` | `src/recorder.rs` |
| 11 | `FILM_NEWS` | `src/film.rs` |

The next free number is 12. Search for `WM_APP +` to be sure.

## Timers

| Number | Name | Runs | How often |
|---|---|---|---|
| 1 | `PLAYING_TIMER` | `pulse`: the bars and the time of the song | 50 ms closed, 250 ms open, 1 s without animations. Only while music plays and shows |
| 2 | `GUARD_TIMER` | `guard`: games, browsers, the mouse near the top | 100 ms, or 15 ms near the island. Off when nothing changes |
| 3 | `GLASS_TIMER` | `glass_tick`: looks behind the glass | 33 ms while open |
| 4 | `LIVELY_TIMER` | `tick`: the buddy, an answer being typed out, recording time | 33 ms while there is one |
| 5 | `HEALTH_TIMER` | `check_health` | 10 s, always |
| 6 | `PING_TIMER` | `end_ping_box` | Once, 5 s after a ping |

The next free number is 7.

## From a click to an action

| Step | Function |
|---|---|
| Windows sends the mouse | `window_proc` |
| Pixel to place on the island | `panel_point` |
| Place to `Command` | `control_at` |
| Mouse moves: remember it in `hovered` | `mouse_move` |
| Button down: remember it in `pressed`, or start a drag | `mouse_down` |
| Button up: run it, if it is still the same | `mouse_up` |
| Music commands go on to the player | `commands`, then `media::send` |
| The wheel | `scroll`, then `turn_to` |

Details and recipes are in [controls.md](controls.md).

Over a maximized browser the island only catches the mouse on its buttons (`catch_only_buttons`). It asks `control_at` for that, so a button that `control_at` knows works there too.

## How a tab is shown

- `tab` holds the one that is open. `TABS` is the order, `is_shown` says which are not hidden.
- `turn_to` changes it: ends typing, resets the page, starts the fade (`turn`), then calls `tab_shown` and `retarget`.
- `tab_shown` starts and stops what a tab needs: Discord's volume, a waiting Claude, the clip player. `expand` and `collapse` call it too.
- `draw` picks the function that draws it.

The recipe for a new one is in [tabs.md](tabs.md).

## Sizes and drawing

`retarget` decides how big the island should be and where every spring should go, and sets `moving`. `frame` moves the springs a step and calls `draw`. So after a change:

- Something changed size, or a spring got a new target: call `retarget`.
- Only the contents changed: call `draw`, or set `moving` to true.
- After a click there is nothing to do, `mouse_up` ends with `retarget`.

`draw` goes from back to front:

1. `Canvas::begin`: shadow, shape, glass or plain color, covers of the song
2. Dots
3. The tab
4. The gear
5. Closed island: faces in a call, clock, recording mark
6. The strip over games
7. The plaster, when something is wrong with the PC
8. `Canvas::present` puts it on the screen

Everything is in units, not pixels. `Canvas` multiplies by the Windows scaling. The canvas is wider than the island (`CANVAS_WIDTH`), so drawing starts at `left`, while clicks count from the island's own left edge.

## Settings

`settings::now` gives a shared copy. The first call reads `settings.txt`. `settings::change` writes one line, then replaces the copy. `App` reads settings when it needs them, so most changes show with the next picture. The rest is started in `choose` in `src/options.rs`. See [settings.md](settings.md).

## Files it writes

All in `%LOCALAPPDATA%\Vibeland`, unless it says otherwise. If there is a `settings.txt` next to the program, all of it is there instead.

| File | Written by | What |
|---|---|---|
| `settings.txt` | `settings::change` | Settings |
| `shelf.txt` | `Shelf` | Paths on the shelf, and since when |
| Folder made | `make` in `src/packer.rs` | Zips and smaller copies. After 7 days they go, unless they are on the shelf |
| Folder snips | `src/catcher.rs` | Copies of the newest 20 screenshots |
| `BUDDY.md` | `write_guide` in `src/bare.rs` | The buddy guide, when the person asks for it |
| Videos\Vibeland | `src/recorder.rs`, `film::copy` | Clips, and cuts of them |
| Windows Credential Manager | `src/account.rs` | Sign-ins |
| Next to the program, `.exe.old` | `swap` in `src/update.rs` | The version before an update. It goes once the new one has run for a minute |
| Registry, Run | `start_with_windows` in `src/options.rs` | Start with Windows |
