# I want to...

Vibeland is a small bar at the top of the Windows screen that opens when the mouse touches it. It is one Rust program that draws everything itself. There is no web page, no HTML and no UI framework.

How to work with these guides:

1. Look in the first table. Many wishes are a setting or a text file, and need no code.
2. For the rest, find the task below, open its guide, and search the code for the names in the last column. The guides never use line numbers.
3. Read [rules.md](rules.md) before the first edit. It is short, and breaking a rule can take over someone's game or lose their files.
4. Save a way back: [build.md](build.md#a-way-back).
5. Make the change, then run `cargo test --no-default-features`. It also checks that the guides still match the code.
6. Tell the person what changed, how to see it and how to go back. Ask before you close the app they are using or put a new one in its place.

`App` is in `src/main.rs`, and so is every function named here without a file.

## Without code

| I want to... | Where |
|---|---|
| Hide or show a tab, also Ask | Settings > Tabs, [without-code.md](without-code.md) |
| Make it dark, light or glass | Settings > Look, [without-code.md](without-code.md) |
| Start it with Windows | Settings > Look, [without-code.md](without-code.md) |
| Use Codex, Gemini or a local model in Ask | Settings > Ask, [without-code.md](without-code.md#another-ai) |
| Change or draw a buddy | [src/buddies/guide.md](../src/buddies/guide.md) |
| Change how long a clip is | Settings > Clips |
| Set up Spotify, Discord or the AI in Ask, step by step | [setup.md](setup.md) |
| Open another file manager from the shelf | `file manager` in `settings.txt`, [without-code.md](without-code.md#settingstxt) |

## Tabs

| I want to... | Guide | Look at |
|---|---|---|
| Add a tab | [tabs.md](tabs.md#add-a-tab-step-by-step) | `Tab`, `TABS`, `draw`, `control_at` |
| Change what a tab shows | [tabs.md](tabs.md#change-a-tab) | `draw_voice`, `draw_chat`, `draw_shelf`, `draw_clips`, `draw_track` |
| Rename a tab | [tabs.md](tabs.md#change-a-tab) | `Tab::name`, `title` |
| Change the order, or the first tab | [tabs.md](tabs.md#reorder) | `TABS` |
| Take a tab out for good | [tabs.md](tabs.md#remove) | `TABS`, `is_shown` |
| Add a page inside a tab | [controls.md](controls.md#a-page-inside-a-tab) | `Page`, `on_page`, `go_home` |

## Things to click and type

| I want to... | Guide | Look at |
|---|---|---|
| Add a button | [controls.md](controls.md#a-button-in-the-row-at-the-bottom) | `Command`, `controls`, `control_at`, `mouse_up` |
| Change what a button does | [controls.md](controls.md) | Its `Command` in `mouse_up` |
| Add a slider | [controls.md](controls.md#a-slider) | `slider`, `seeking`, `is_dragging` |
| Add a text field | [controls.md](controls.md#a-text-field) | `renaming`, `type_letter`, `save_name` |
| Change what the wheel does | [controls.md](controls.md#scrolling) | `scroll` |
| Change or add a shortcut | [controls.md](controls.md#keyboard-shortcuts) | `keep_last_seconds`, `SAVE_KEY` |
| Change right, middle or Ctrl click | [controls.md](controls.md#keyboard-shortcuts) | `window_proc`, `shrink`, `pin` |

## Settings

| I want to... | Guide | Look at |
|---|---|---|
| Add a switch | [settings.md](settings.md#add-a-switch-step-by-step) | `Settings::read`, `options_shown`, `choose` |
| Add a choice, a number or a text | [settings.md](settings.md#other-kinds-of-rows) | `picks`, `Field` |
| Add a topic on the left | [settings.md](settings.md#a-new-topic-on-the-left) | `TOPICS`, `Topic` |
| Change a default | [settings.md](settings.md) | The start of `Settings::read` |

## Looks

| I want to... | Guide | Look at |
|---|---|---|
| Change a color | [looks.md](looks.md#colors) | `ink`, `PURPLE`, `RED` |
| Change the glass | [looks.md](looks.md#glass) | `live_tone`, `BAND`, `REFRACTION` |
| Make it bigger or smaller | [looks.md](looks.md#sizes) | `PANEL_WIDTH`, `PANEL_HEIGHT` |
| Change a font or an icon | [looks.md](looks.md#fonts-and-icons) | `TEXT`, `BOLD`, `ICONS` |
| Change an animation | [looks.md](looks.md#animations) | `Spring`, `frame` |
| Change the closed island | [looks.md](looks.md#the-closed-island) | `retarget`, `draw`, `COMPACT_HEIGHT` |

## What it does

| I want to... | Guide | Look at |
|---|---|---|
| Run something in the background | [background.md](background.md#a-thread) | `check_playlist` |
| Do something every few seconds | [background.md](background.md#a-timer) | `HEALTH_TIMER`, `check_health` |
| Keep something after a restart | [background.md](background.md#keep-something-in-a-file) | `settings::file` |
| Change when it warns about the PC | [background.md](background.md#the-warning-about-the-pc) | `src/health.rs` |
| Do something else with dropped files | [shelf.md](shelf.md#add-a-pocket) | `POCKETS`, `make` |
| Change sticky notes or caught screenshots | [shelf.md](shelf.md#sticky-notes-and-screenshots) | `src/catcher.rs` |
| Change the recording | [clips.md](clips.md) | `src/recorder.rs` |
| Change how small a clip is for Discord | [clips.md](clips.md#making-clips-smaller) | `DISCORD_LIMIT`, `STEPS` |
| Add an AI with its own row | [ask.md](ask.md#add-an-ai-with-its-own-row) | `Agent`, `ask_program` |
| Change how the AI answers | [ask.md](ask.md#how-it-answers) | `STYLE` in `src/bare.rs` |
| Change what the buddy does or says | [ask.md](ask.md#moods-and-lines) | `Mood`, `LINES` |
| Change the name or the icon | [name-and-logo.md](name-and-logo.md) | `NAME`, `src/bare.rs` |

## Build, fix, understand

| I want to... | Guide |
|---|---|
| Build it, test it, install it | [build.md](build.md) |
| See a change without disturbing the person | [build.md](build.md#see-a-drawing-without-starting-the-app) |
| Go back | [build.md](build.md#a-way-back) |
| Understand an error | [troubleshooting.md](troubleshooting.md) |
| Understand how it all fits together | [code-map.md](code-map.md) |
