# Vibeland

A small island at the top of your Windows screen. It shows what's playing, holds files for you, and saves what just happened on your screen as a clip. Move the mouse to it and it opens.

![The open island on the music tab](pictures/music.png)

## Get it

1. Download `Vibeland.exe` from [Releases](../../releases).
2. Put it in a folder where it can stay, and open it. There is nothing to install.

It needs Windows 10 or 11, 64 bit. The file isn't signed, so Windows may say it doesn't know the app. If you trust it: **More info**, then **Run anyway**.

This is an early test version. Recording has only run on AMD graphics so far. If you have NVIDIA or Intel, please [tell me](../../issues) how it goes, also if it just works.

## What it does

**Music.** Songs and videos from most players and browsers, with cover, play, skip and progress.

**Shelf.** Drop files on the island and they wait there until you drag them out again. It can zip them, or make pictures and videos smaller.

![Files waiting on the shelf](pictures/shelf.png)

**Clips.** Record the screen, or press Alt+F10 to save the last 10, 20 or 30 seconds. Then cut a clip or make it smaller, right there. Keeping the last seconds is off until you turn it on.

![Four clips on the clips tab](pictures/clips.png)

**Ask.** Quick questions to Claude, Codex, Gemini or a model on your own computer, with a buddy you can redraw. It's off at first, and needs that AI's own program.

![A question and its answer on the ask tab](pictures/ask.png)

**Discord.** Who is in your call, plus mute, deafen and leave. It's hidden until you add an id of your own.

The last two, and the button that puts a song in your Spotify playlist, need a few steps. The [setup guide](guides/setup.md) goes through all of them.

In fullscreen it shrinks to a thin line at the top, so it stays out of your games.

## Using it

| Do this | To |
|---|---|
| Move the mouse to it | Open it |
| Scroll, or click a dot | Change tabs |
| Click the gear | Open the settings: looks, tabs, clip length, start with Windows |
| Right click | Put it away for a moment |
| Middle click | Keep the small island out, over games too |
| Ctrl + right click | Close Vibeland |

![The settings window](pictures/settings.png)

## Your data

- There is no Vibeland account and no tracking.
- It only goes online for what you set up: Spotify, Discord, or the AI you ask.
- Settings and the shelf are in `%LOCALAPPDATA%\Vibeland`, clips in `Videos\Vibeland`. Sign-ins are in the Windows Credential Manager.

To remove it, turn off **Start with Windows** in the settings, close it, then delete the exe and `%LOCALAPPDATA%\Vibeland`.

## Make it yours

It's one Rust program that draws everything itself. The guides are written so that you can open this folder with your own AI and say what you want changed. It starts at [AGENTS.md](AGENTS.md), you can start at [guides/index.md](guides/index.md).

To build it yourself, see [guides/build.md](guides/build.md).

## Licence

[MIT](LICENSE). Clawd and the Codex pet are drawn after the mascots of Anthropic and OpenAI, and belong to them. Vibeland is not made or endorsed by either, nor by Spotify, Discord or Google.
