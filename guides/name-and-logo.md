# Name and logo

Vibeland is made by someone who shares it. If the person passes on a changed version, a name and a logo of its own avoid mix-ups.

## The name

`NAME` in `src/bare.rs`. Think before you change it, since more hangs on it than the words:

| What | After a new name |
|---|---|
| Sign-ins to Spotify and Discord | Not found any more. Sign in again |
| Clips | A new folder under Videos. The old clips stay in the old one and no longer show. Move them by hand |
| Start with Windows | The old entry stays. Turn it off with the old version first, then on again with the new one |
| Settings, shelf, buddy | A new, empty folder under `%LOCALAPPDATA%`. Copy the files from the old one, `%LOCALAPPDATA%\Vibeland`, while the app is closed |

`INSTANCE` in `src/bare.rs` keeps a second copy from starting. With another value there, the changed app and the usual one can both run, and then they lie on top of each other at the top of the screen. Leave it, unless that is wanted.

Other names:

| What | Where |
|---|---|
| Name of the Ask tab | `ASK_TAB` in `src/bare.rs` |
| Name of an AI | `Agent::name` in `src/agent.rs` |
| Name of a buddy | `buddy.txt`, no code |
| Name of the program file | `name` in `Cargo.toml` gives the name of the file you build. You can also rename the finished file. After either, turn Start with Windows off and on |

## The icon

| File | Where it shows |
|---|---|
| `logo/vibeland.ico` | The program in Explorer, and the settings window in the taskbar |
| `logo/vibeland-plain.ico` | The title of the settings window |

To use a picture of their own, replace the two files with `.ico` files of the same names and build again. An `.ico` holds the picture in several sizes: 16, 20, 24, 32, 40, 48, 64, 128 and 256 are in there now. At 16 only a simple shape can be recognised.

`build.rs` puts the icon into the program. It needs `windres`, which comes with MinGW. If the build says that it is missing, everything works but the program has a plain icon in Explorer. See [troubleshooting.md](troubleshooting.md).

`logo/make.py` made the logo that is there now. It draws the shape as text (SVG) in the function `svg`, uses Microsoft Edge without a window to turn it into pictures, and **writes over the files in `logo`**. Copy the folder first. It needs Python and a folder for its temporary files:

```powershell
mkdir $env:TEMP\logo
python logo/make.py $env:TEMP\logo
```

Explorer remembers icons. If the old one still shows, look at the program under another name or in another folder before you think it failed.

## The round marks in the tabs

They are not files. `draw_logo` in `src/main.rs` draws one for each tab. See [looks.md](looks.md#fonts-and-icons).
