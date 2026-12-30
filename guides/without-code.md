# What can be changed without code

Try this page first. Nothing here needs Rust, a build or this folder.

## The settings window

The gear at the top right of the open island.

| Topic | What is in it |
|---|---|
| Look | Background: Glass, Dark, Light or Like Windows. Start with Windows |
| Tabs | A switch for each tab. One always stays. Discord needs its id first |
| Ask | Show the Ask tab, off at first. Then which AI answers. Show the buddy. The guide for changing the buddy |
| Clips | Keep the last seconds, and how many: 10, 20 or 30. Alt+F10 saves them. Use my microphone: puts their voice in the clips too |
| Shelf | Keep what I copy: copied text turns into sticky notes. Show new downloads: finished files in Downloads go on the shelf for a day |
| Accounts | Name of the Spotify playlist for the plus button. Spotify id. Discord id |

For the two ids the person makes a free app of their own on the site that the button next to the field opens, with `http://127.0.0.1:8000/callback` as the redirect address. An id is not a password. Never ask for a client secret, Vibeland has no use for one. The person signs in themselves, in their own browser. [setup.md](setup.md) goes through every step.

## settings.txt

The same settings, and two more, are in `settings.txt` in `%LOCALAPPDATA%\Vibeland`. If there is one next to the program, that one counts, and the shelf and the buddy are there too. One `name = value` on a line, in capitals or not. If the file isn't there, make it.

| Line | Values | If left out |
|---|---|---|
| `glass = on` | on, off | on |
| `look = windows` | dark, light, windows. Only seen while glass is off | windows |
| `hidden tabs = Clips, Shelf` | Music, Ask, Shelf, Clips. Discord too. Nothing after the = shows them all | Ask |
| `agent = claude` | claude, codex, gemini, command | claude |
| `agent command = ollama run llama3.2` | Used while `agent` is command | none |
| `buddy = on` | on, off | on |
| `update by itself = on` | on, off. Only for the downloaded Vibeland | on |
| `clip seconds = 10` | 10, 20, 30 | 10 |
| `keep last seconds = off` | on, off | off |
| `microphone = off` | on, off. While on and the last seconds are kept, the microphone is in use all the time | off |
| `keep what I copy = off` | on, off | off |
| `keep downloads = off` | on, off | off |
| `playlist = My songs` | Name of a Spotify playlist | none |
| `Spotify id = ...` | Letters and digits | none |
| `Discord id = ...` | Digits | none |
| `file manager = C:\Tools\files.exe` | **Only here.** What the round icon on the shelf opens. `%LOCALAPPDATA%` works in it | Explorer |
| `desktop app = wallpaper.exe` | **Only here.** The program name of something that covers the whole desktop, such as an animated wallpaper, so it isn't taken for a fullscreen game | none |

Close Vibeland before you edit the file and start it again after. It reads the file only at the start, and the settings window writes to it too. A line with a mistake is skipped without a message, so check the spelling if nothing happens.

Start with Windows is not in this file. It is an entry in the Windows registry, so use the window for it.

## Another AI

Claude, Codex and Gemini are in Settings > Ask. For anything else choose "Something else" and type a command. The command gets the question as text on its input (stdin), and what it writes (stdout) is the answer. For example: ollama run llama3.2

- It runs in the Windows command prompt, in an empty folder, without a window.
- For anything longer than one short command, make a small script and type the command that runs it.
- It gets a few lines about how to answer first, then the question.
- It is stopped after 3 minutes without a word.

## The buddy

One text file, `buddy.txt`, next to `settings.txt`: the picture, the colors, the name and what it says. [src/buddies/guide.md](../src/buddies/guide.md) has everything. The person gets the same guide from Settings > Ask > Change the buddy.

## With the mouse

| Do this | To |
|---|---|
| Scroll on the open island | Turn to the next tab |
| Click a dot at the bottom | Go to that tab |
| Click the title, when it shows more than the start of a tab | Go back |
| Right click | Put it away. On the closed island: make it tiny for 10 seconds |
| Middle click | Keep the small island out, over games too |
| Ctrl + right click | Close Vibeland |
| Drop a file on it | Keep, zip or shrink it |

## When it does need code

A new tab, button or setting, other colors, sizes, fonts or sounds, another order of the tabs, another shortcut. Go to [index.md](index.md).
