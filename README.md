<div align="center">

<img src="logo/vibeland.svg" width="112" alt="Vibeland's logo: a little face with an island for hair">

# Vibeland

**The top of your Windows screen was doing nothing. Now it has a job.**

Your music, your files, the last 30 seconds of your screen and your own AI,<br>in one small glass island that gets out of the way.

<img src="pictures/vibeland.gif" width="800" alt="The island opens under the mouse: a song with its cover, files on the shelf, clips of the screen, and a pixel cat that answers a question. Then it closes into a small pill with the song and the time.">

[Get it](#get-it) · [What it does](#what-it-does) · [Make it yours](#make-it-yours) · [Hand it to your AI](#hand-it-to-your-ai)

</div>

## Why it's cool

- **The whole app is 1.7 MB.** The GIF up there is bigger.
- **The glass is real glass.** It bends whatever is behind it, live, brighter on the rim and a little rainbow at the edge. The app works all of that out itself, from your actual desktop.
- **No Electron, no web page, no UI framework.** One Rust program that draws everything itself. It asks for four libraries, and all four are Microsoft's own Windows bindings.
- **It sits still when you do.** Closed and idle, it used 0.2 seconds of processor time in a whole minute.
- **It knows when to leave.** In a fullscreen video it's a thin line. In a game that takes over the screen or hides the mouse, it's gone.
- **It can have a pixel cat.** The cat is a text file. We'll get to that.

<details>
<summary>How those numbers were measured</summary>

<br>

On one laptop (Ryzen 5 4600H, Radeon graphics, Windows 10), with the release build of version 0.1.1:

| What | Result | How |
|---|---|---|
| Size of the program | 1.71 million bytes | The finished `.exe`. The GIF is 2,081,838 |
| Memory | 13 MB, or 7 MB with glass off | Private working set, the number Task Manager shows. Just started, closed, recording off |
| Processor | 0.2 seconds in 60 | Same state, for one minute, with nobody touching it. 0.22 in the first minute, with the daily look for a new version in it, and 0.17 after |
| Libraries | 4 asked for, 15 with everything they bring | `cargo tree` |

It takes more while it's open, and more while it keeps the last seconds of your screen, mostly for your graphics driver. The seconds themselves, about 1 MB each, sit in temporary files that Windows keeps in spare memory and only writes to the disk when it runs short. They delete themselves. The small numbers were read on a hidden desktop, so yours will differ a bit.

</details>

## What it does

### 🎵 Music

Whatever is playing, from most players and browsers. Cover, title, play, skip, and a bar you can drag. Closed, it's a small pill with the song and the time.

### 📎 Shelf

The place for files that are on their way somewhere. Drag them to the top of the screen, let go, and drag them out again when you're ready. It can also show what you just downloaded, for a day. That part is off until you turn it on.

<img src="pictures/shelf.png" width="640" alt="Four files waiting on the shelf">

Or drop them on **Zip** or **Shrink**. Shrink makes pictures and videos smaller. Your original is never touched.

<img src="pictures/drop.png" width="640" alt="The shelf while a file is held over it, with three places to drop it: Hold, Zip and Shrink">

### 🎬 Clips

Something great just happened and you weren't recording? Press **Alt+F10**. You were.

It can keep the last 10, 20 or 30 seconds at all times and only save them when you say so. Then cut the clip, mute it, squeeze it to the size you need and copy it, right there in the island. Keeping the last seconds is off until you turn it on, and so is your microphone.

<img src="pictures/clips.png" width="640" alt="Four clips on the clips tab, with buttons to record, save the last seconds and use the microphone">

### 💬 Ask

A quick question, a short answer, no new window. It uses the AI you already have: **Claude**, **Codex**, **Gemini**, or any command you type, such as a model running on your own computer. Vibeland never sees your password.

<img src="pictures/ask.png" width="640" alt="A pixel cat with headphones explains why cats knock things over">

Every AI brings a pixel buddy. It blinks, looks around, falls asleep, and puts headphones on when you play music. You can pick it up. The cat is Mochi, who doesn't come with the app, but [moves in with one small file](#draw-your-own-buddy).

### 🎧 Discord

Who is in your call and who is talking, with mute, deafen and leave. Scroll on a person to change how loud they are.

<br>

Music, Shelf and Clips work from the first second. Ask and Discord stay hidden until you turn them on, and need a few steps, like the button that puts a song in your Spotify playlist. [The setup guide](guides/setup.md) walks you through every one.

## Get it

You need Windows 10 or 11, 64 bit.

**The quick way.** Download `Vibeland.exe` from [Releases](../../releases/latest), put it in a folder where it can stay, and open it. No installer, and it updates itself. It isn't signed, so Windows may say it doesn't know the app. If you trust it: **More info**, then **Run anyway**.

**From the source.** Install [Rust](https://rustup.rs), then its GNU tools and MinGW:

```powershell
rustup default stable-x86_64-pc-windows-gnu
winget install BrechtSanders.WinLibs.POSIX.UCRT
```

Open a new terminal in a copy of this repo, and build:

```powershell
cargo build --release --no-default-features
```

Your island is `target\release\island.exe`. Start it and move the mouse to the top of the screen. More in [the build guide](guides/build.md).

> [!NOTE]
> It's young. Recording has only run on AMD graphics so far, and Codex and Gemini were tested with stand-ins, not the real programs. If you have NVIDIA, Intel or one of those two, [tell me how it goes](../../issues), also if it just works.

## Drive it

| Do this | And it |
|---|---|
| Move the mouse to it | Opens |
| Scroll, or click a dot | Turns to the next tab |
| Drop a file on it | Keeps, zips or shrinks it |
| Click the gear | Shows the settings |
| Right click | Goes away for a moment |
| Middle click | Stays out as the small island, over most games too |
| Ctrl + right click | Closes for real |

## Make it yours

The gear has the things you'd look for: glass, dark, light or like Windows, which tabs you want, how long a clip is, which AI answers, and starting with Windows.

<img src="pictures/settings.png" width="560" alt="The settings window with a switch for every tab">

It all ends up in one small text file, `settings.txt`. [Everything you can change without code](guides/without-code.md) is on one page.

### Draw your own buddy

A buddy is a text file. One letter is one pixel. You draw it once, and Vibeland does the blinking, the bouncing, the naps and the headphones.

<details>
<summary><b>This is all of Mochi</b></summary>

```text
name = Mochi
hello = You may ask.
thinking = Hold on, I'm napping.
talks like = a smug cat
head = 3

eyes = #2B2233
o = #F2A65A
d = #D9823B
w = #FFF3E0
p = #F28C9A

picture
.o...........o..
.oo.........oo..
.ooooodododooo..
.ooooooooooooo..
.oooEooooooEoo..
.oooEooooooEoo..
.owwwwwppwwwwo..
.oowwwwwwwwwoo..
..ooooooooooo.dd
..dowwwwwwwod..o
..oowwwwwwwoo.oo
..dowwwwwwwodoo.
..oowwwwwwwooo..
..www.....www...
```

Save it as `buddy.txt` in `%LOCALAPPDATA%\Vibeland`, open the Ask tab, and there's your cat.

</details>

`talks like` is real, by the way. It goes along with your question, so the answers come out that way too. Can't draw? [The buddy guide](src/buddies/guide.md) is written for your AI. Tell it "make me a grumpy frog" and give it the guide.

## Hand it to your AI

Vibeland was made by a vibecoder, so it's built to be vibecoded. Open this folder with Claude Code, Codex, Gemini or whatever you use, and say what you want:

> Add a tab that counts how much water I drink.

> Make the island wider and the glass darker.

> Change the clip key to Alt+F9.

It starts at [AGENTS.md](AGENTS.md), which sends it to the right one of these:

| Guide | For |
|---|---|
| [I want to...](guides/index.md) | Every wish and where to do it. Start here if you're a human |
| [Tabs](guides/tabs.md) · [Buttons and shortcuts](guides/controls.md) · [Settings](guides/settings.md) | Adding things |
| [Looks](guides/looks.md) · [Name and logo](guides/name-and-logo.md) | Colors, glass, sizes, animations, or a whole new name |
| [Shelf](guides/shelf.md) · [Clips](guides/clips.md) · [Ask](guides/ask.md) | How each one works inside |
| [Rules](guides/rules.md) | What an AI must not break, like your games and your files |
| [Code map](guides/code-map.md) · [Troubleshooting](guides/troubleshooting.md) | Finding your way, and finding out why |

The guides are tested like the code: if one names a file or function that is gone, `cargo test` fails.

## Your data stays yours

- No Vibeland account, no tracking.
- It only goes online for what you set up: Spotify, Discord, or the AI you ask. The downloaded one also asks GitHub once a day if there is a new version, and puts it in place for the next start. **Update by itself** in the settings turns that off.
- Settings, shelf and buddy are in `%LOCALAPPDATA%\Vibeland`, clips in `Videos\Vibeland`. Sign-ins are kept by Windows, in Credential Manager.
- With Claude in the Ask tab you get Clawd, who dresses for what you're doing. For that he looks at which programs are open and at the end of your latest Claude Code chats, to see if it's busy. That never leaves your PC.

To remove it, turn off **Start with Windows** in the settings, close it, then delete the exe and `%LOCALAPPDATA%\Vibeland`.

## Licence

[MIT](LICENSE). Take it, change it, call it something else.

Clawd and the Codex pet are drawn after the mascots of Anthropic and OpenAI, and belong to them. Vibeland is not made or endorsed by either, nor by Spotify, Discord or Google. The pictures here are drawn by the app itself, with made-up songs, files and answers.
