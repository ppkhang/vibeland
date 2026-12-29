# Ask: AIs, answers, buddies

In the code the Ask tab is `Tab::Claude`, whichever AI answers. Functions without a file are in `src/main.rs`.

**Most wishes here need no code.**

| Wish | Do this |
|---|---|
| Show or hide the tab | Settings > Ask > Show the Ask tab. It is off at first (`SETTINGS` in `src/bare.rs`) |
| Codex or Gemini instead of Claude | Settings > Ask |
| Any other AI, also one on this computer | Settings > Ask > Something else, with a command: [without-code.md](without-code.md#another-ai) |
| Another buddy, its name, colors, greeting, how it talks | `buddy.txt`: [src/buddies/guide.md](../src/buddies/guide.md) |
| No buddy | Settings > Ask > Show the buddy |

## How a question travels

1. `type_letter` collects the letters. Enter calls `ask_claude`.
2. `with_past` in `src/claude.rs` puts the last questions and answers in front of it.
3. A thread calls `ask` in `src/agent.rs`, which picks the AI from the settings.
4. Claude goes through `src/claude.rs`. Codex and Gemini go through `ask_program`, a command through `ask_command`. Each starts the program of that AI with the sign-in the person already has. The app never sees a password or key.
5. Pieces of the answer arrive in `ANSWER`, with the message `CLAUDE_ANSWERED`.
6. `draw_chat` shows them letter by letter.

## How it answers

| To change | Where |
|---|---|
| Length, tone, language | `STYLE` in `src/bare.rs`. Every AI gets it. The bubble is small, so long answers have to be scrolled |
| Which Claude model | `start` in `src/claude.rs`: the word after `--model` |
| How much it remembers | `REMEMBERED`: how many questions. `CHAT_MEMORY`: for how long |
| How long it may be silent | `LONGEST_WAIT` in `src/agent.rs`. Not for Claude |
| How fast the letters come | `LETTERS_PER_SECOND` |
| Size and place of the text | `ANSWER_SIZE`, `ANSWER_LINE`, `ANSWER_AREA`, `WIDE_ANSWER_AREA` without a buddy |
| The words in the empty box | `Agent::invites` in `src/agent.rs` |

The other arguments in `start` and `ask_program` keep the AI from using files, commands and the web. The question may hold text copied from anywhere, so leave them. If the person wants an AI that can do things on the computer, that is what the AI's own app is for.

## Add an AI with its own row

Only worth it if a command isn't enough. The AI needs a program for the command line that takes a question and gives an answer without a window.

| Place in `src/agent.rs` | What |
|---|---|
| `Agent` | A variant |
| `Agent::ALL` | Add it, raise the number. Keep `Agent::Other` last |
| `Agent::name` | What people read |
| `Agent::key` | The word in `settings.txt`, in small letters |
| `Agent::invites` | The words in the empty box |
| `Agent::install_page` | Where to get it |
| `Agent::home` | What the round icon opens |
| `Agent::find` | The name of its program, and the folders it usually is in |
| `ask_program` | An arm of its own, above `_`. **The `_` arm is Codex, so without one your program is started with the arguments of Codex and the compiler says nothing** |
| The end of `ask_program` | The command that signs in, for the message when nobody is |
| A function that reads one line | Gives back a `Heard`. Copy `hears_gemini` or `hears_codex` |

Then:

- `meet` in `src/bare.rs`: which buddy it gets. `buddy::BOX` is fine.
- `draw_logo`: its mark in the round icon, if it should have one.
- `Topic::Ask` in `src/options.rs` gets the row by itself. The window is full there, so make it 42 taller: `BODY` and `SIZE` in the same file.
- `Settings::read` finds it by its key.

In the arm give the question as input, not as an argument. Arguments can be seen by other programs, and a question may hold anything. Turn off tools, files and the web with the arguments that AI has for it. Look them up in its own help, don't guess.

`Heard::Piece` is a part of the answer, `Heard::Whole` the whole of it, `Heard::Failed` the reason why there is none.

Check it with a test that gives your line reader a few real lines, like `codex_tells_its_last_message_or_why_not`. The test that asks the installed programs is skipped by default, because it uses the person's own account. Ask first.

## Moods and lines

A buddy from `buddy.txt` can bring its own greeting and its own pictures for moods. The rest is code, and counts for every buddy.

| To change | Where |
|---|---|
| What it says when it is clicked | `LINES` in `src/clawd.rs` |
| What it says when it is dizzy, petted or woken | `Critter::says` in `src/clawd.rs` |
| How long until it falls asleep | `BORED_TIME`, in seconds |
| How many clicks make it dizzy, and for how long | `DIZZY_POKES`, `DIZZY_TIME` |
| How long it is happy after petting | `LOVE_TIME` |
| Which mood it has when | `Critter::mood`. The first line that fits wins |
| What Clawd wears, and when | `gear` in `src/bare.rs` and `check` in `src/activity.rs`. Which apps count as video is `VIDEO_APPS` |
| How Clawd looks | `Critter::draw`, and the functions around it, like `draw_eyes` and `draw_laptop` |

A new mood:

1. A variant in `Mood`.
2. A line in `Critter::mood` that says when. It gets `Busy`, and the times of the last click and so on.
3. How it looks: for Clawd in `src/clawd.rs`, where the compiler shows you the places. For the others in `Buddy::draw` in `src/buddy.rs`: which picture, which eyes, how it leans and jumps.
4. If people should be able to draw it themselves, add its name to `MOODS` in `src/buddy.rs`, raise the number, and tell about it in `src/buddies/guide.md`.

The buddies that come with the app are text files too: `box.txt`, `codey.txt` and `spark.txt` in `src/buddies`. They are built into the program, so a change there needs a build.
