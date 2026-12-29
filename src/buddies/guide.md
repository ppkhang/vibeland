# Changing the buddy in Vibeland

You are an AI agent and the person wants their buddy changed. The buddy is the small pixel character in the Ask tab. It is one text file, `buddy.txt`, in the same folder as this guide, usually `%LOCALAPPDATA%\Vibeland`. You don't need to build anything or change any code.

## What to do

1. Ask what they want if they haven't said. One question is enough: who or what should it be, and which colors? If they gave you a picture, look at it and keep the two or three things that make it recognisable at this size. If they can't answer right now, decide yourself and say what you decided.
2. If `buddy.txt` exists, copy it to `buddy-old.txt` first, or to `buddy-old-2.txt` and so on if that name is taken. If it doesn't exist, the app shows the usual buddy of the AI they picked (Clawd, Codey, Spark or Box), and those can't be edited. Start from the example below, which is Box, and say so if they wanted a small change to one of the others.
3. A small wish is a small change: "make it blue" only changes colors. A new character gets a new picture, new colors and its own `name` (make one up if they gave none), and `hello`, `thinking` and `asleep` in its manner. Fill in `talks like` only if they asked for a manner of speaking.
4. Go through the checks at the end, then save `buddy.txt` as UTF-8.
5. Tell them to close Vibeland and open it again on the Ask tab. The new buddy is there, no restart needed.
6. Show them the picture in the chat, as an image if you can make one, otherwise as text with a list of which letter is which color. Ask what to change. The second try is usually the good one.

To go back, put the old file back, or delete `buddy.txt` to get the usual buddy of their AI again. Without the file, Claude has Clawd, Codex has Codey, Gemini has Spark and a command of their own has Box. With it, this buddy is there for all of them.

## The file

Lines are `name = value`. Lines that start with `//` are notes. Only `eyes`, the colors and `picture` are needed, the rest can be left out.

| Line | What it does | If left out |
|---|---|---|
| `name` | Its name, up to 60 letters | Buddy |
| `hello` | What it says before the first question, up to 60 letters | Hi! Ask me something. |
| `thinking` | What it says while the answer is on its way, up to 60 letters | Hmm… |
| `asleep` | What it says when it falls asleep before the first question, up to 60 letters | Zzz… |
| `talks like` | How the answers sound, for example `a grumpy pirate`, up to 200 letters. It goes to their AI with every question, so write only a manner of speaking here | Plain and friendly |
| `floats` | `yes` keeps it in the air, moving slowly up and down. Good for ghosts and stars, paws or feet are fine too | no |
| `head` | The first row of the head itself, counted from 1, below a hat, ears or a leaf. The headphones lie right on top of that row and come down beside the eyes, one pixel outside the body, so they cross the bottom of ears or a hat. That is meant to happen | The first row with something in it |
| `eyes` | The color of the eyes | needed |
| one letter | A color, such as `g = #D9D3C4`. `g` and `G` are two different ones. Any letter from a to z or A to Z except `E` | needed for each letter used |

`picture` stands alone on its line, and the rows of the picture follow right under it:

- One letter is one pixel, `.` is empty.
- Up to 16 wide and 20 tall. Every row has the same length.
- One blank line ends a picture. Notes and blank lines don't go inside one.
- `E` is an open eye, and `eyes` gives its color. Each eye is one wide and two tall, so an `E` with another `E` right under it. Side by side they need at least two pixels between them, more is fine.
- The pixels to the left and right of an eye and the one above it must be part of the body, because eyes move one pixel when it looks around. The color on the left fills in when the eye closes.
- Draw it from the front. It is never mirrored.
- The bottom row stands on the text box. With `floats = yes` it hangs a little above it, and the app keeps that space free, so don't add empty rows.
- Nothing is see-through. For a ghost, use a pale color.

## The moods

Vibeland makes these from the one picture by moving the eyes and the whole body: awake, blinking, looking around, happy, thinking, typing, talking, asleep, and listening to music with headphones on. So one picture is enough.

To draw a mood yourself, add another picture with its name, under the same rules:

```
picture asleep
................
..gggggggggggg..
```

The names are `happy`, `thinking`, `typing`, `talking`, `asleep` and `music`. The size must be the same as the first picture: use empty rows on top for a flatter one. In a mood you draw, the eyes stay as you drew them and only the whole body moves: a small bob, a jump when it is happy, a sway to music. It may have no `E` at all: for closed eyes, use a color of your own. Headphones only go on the first picture, so a mood you draw never gets them. For that, draw `picture music`. Talking needs no mouth, the body bobs.

## Making it look good

- Start with the outline. If the shape alone doesn't say what it is, details won't help.
- Three to five body colors are enough: one main color, a darker one for the bottom, one or two for details. More are allowed.
- The eyes must stand out from the body: dark on a light one, bright on a dark one.
- Put the eyes in the upper half of the head, with about four body pixels between them. They do most of the work.
- Leave out the mouth. At this size it looks like a smudge.
- It stands on black, on white and on colored glass, so avoid a body that is nearly black or nearly white. If it must be, give it an edge in a middle tone.
- Pick one thing to exaggerate, such as big ears, a tall hat or a round belly.

## Check before you save

- Every row in a picture has the same length, 16 or less, and there are 20 rows or less.
- Every letter in the picture except `E` has a color, and every color is `#` with six digits.
- Each eye is two `E`s on top of each other, with body left, right and above. A drawn mood may have none.
- Drawn moods are as wide and as tall as the first picture.
- `head` is the first row of the head, below hat or ears.
- Spaces and punctuation count as letters in the limits.

If something is wrong, Box shows up and says which line to fix. The buddy only shows while Buddy is on in the settings, under Ask.

## Leave alone

Change only `buddy.txt`. `settings.txt` next to it belongs to the settings page, the gear in Vibeland. Never put passwords or keys in either file.

## The example, Box

```
// Box, the buddy for an AI without one of its own. BUDDY.md says what every line does.
name = Box
hello = Hi! Ask me something.
thinking = Hmm…
asleep = Zzz…
talks like =
floats = no
head = 1

eyes = #8DF0B4
g = #D9D3C4
G = #B3AB98
k = #26322E
r = #E4574C
d = #8F8877

picture
..gggggggggggg..
.gggggggggggggg.
.ggkkkkkkkkkkgg.
.ggkkkkkkkkkkgg.
.ggkkEkkkkEkkgg.
.ggkkEkkkkEkkgg.
.ggkkkkkkkkkkgg.
.ggkkkkkkkkkkgg.
.gggggggggggggg.
.GGGGGGGGGGGrGG.
..GGGGGGGGGGGG..
....dd....dd....
```
