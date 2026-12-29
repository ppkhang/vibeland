# Set up Spotify, Discord and the AI

For the person who uses Vibeland. No code. If you are an agent helping them, go through it with them one step at a time. They make the accounts, sign in and accept terms themselves. Never ask for a password or a secret.

Everything here is optional:

| Without any setup | Needs setup |
|---|---|
| Song or video from any player: cover, play, skip, and the volume of most | The plus that puts a song in your playlist: [Spotify](#spotify) |
| Shelf, clips, notes | The Discord tab: [Discord](#discord) |
| | The Ask tab: [the AI](#the-ai-in-ask) |

Open the settings: put the mouse on the island at the top of the screen, then click the gear at the top right.

## Spotify

You make a small "app" on Spotify's site. It is only a name and an id that lets Vibeland ask for your permission. Spotify asks for Premium for this.

1. In the settings of Vibeland open **Accounts**. Click the small icon next to **Spotify id**. Spotify's developer page opens. Sign in with your usual account.
2. Click **Create app**. Any name and description will do.
3. As **Redirect URI** enter exactly this, then add it:

```text
http://127.0.0.1:8000/callback
```

4. If it asks which API you want to use, choose **Web API**. Accept the terms and save.
5. Copy the **Client ID**. Leave the client secret where it is, Vibeland doesn't need it.
6. Back in Vibeland paste it into **Spotify id** and press Enter.
7. Type the name of a playlist you already have into **Playlist name** and press Enter. It has to be one you can add songs to.
8. Play a song in Spotify, open the Music tab and click the plus. The first time your browser opens. Agree there, and it says "Signed in. You can close this tab."

After that the plus works without asking.

| It says | Do this |
|---|---|
| Something about the redirect, in the browser | The address in step 3 must be the same to the letter. `localhost` instead of the numbers doesn't work |
| "No playlist called ..." | The name is spelled differently, or the playlist belongs to another account |
| "Spotify refused (403)" | Spotify doesn't allow it. Check that the account has Premium, that it is the one that made the app, and that the playlist is yours |
| "Spotify sign-in timed out" | You have 3 minutes. Click the plus again |
| "Spotify isn't playing a song" | Start one first. Podcasts don't count |

## Discord

This shows who is in your call, and lets you mute, deafen and leave. It needs the Discord app for Windows to be open. Discord in the browser doesn't work.

1. In the settings open **Accounts** and click the small icon next to **Discord id**. Discord's developer page opens. Sign in.
2. Make a new application. Any name will do, you will see it once when you agree.
3. Open its **OAuth2** page. Add this as a redirect:

```text
http://127.0.0.1:8000/callback
```

4. On the same page turn on **Public Client**, then save. Vibeland uses no secret, and without this Discord refuses the sign-in.
5. Copy the **Client ID** (also called Application ID). Leave the client secret and the bot token alone.
6. Paste it into **Discord id** in Vibeland and press Enter. The Discord tab is there now. If not, turn it on under **Tabs**.
7. Open the Discord tab. It says "Press a button to connect". Click the microphone. A window opens in Discord: agree there.
8. If you also want to see your pings there, click "Want to see your pings? Click here" when you aren't in a call, and agree once more.

Discord only lets an application control calls for people on its own list, so use your own id and don't share it with others. Everybody makes their own. If Discord refuses you on your own application, look for its testers in the developer page and add yourself.

| It says | Do this |
|---|---|
| "Discord isn't open" | Start the Discord app. If it still says so, close Discord completely and start it normally, not as administrator |
| "Press a button to connect", again and again | The sign-in isn't kept. Check step 4 |
| "Discord refused (401)" or "(400)" | Check steps 3 and 4 |
| The tab isn't there | There is no id yet, or the tab is off under **Tabs** |

## The AI in Ask

Ask uses an AI program that is on your computer, with the account you already have. Vibeland never sees your password. Questions count towards the limits of that account.

1. In the settings open **Ask** and turn on **Show the Ask tab**. **Ready** next to a name means that its program is there.
2. If it isn't, click **Get it** and follow the page for Windows. These are programs for the terminal, so the usual desktop app of that AI may not be enough.
3. Sign in once. Open a terminal (press the Windows key, type `terminal`, press Enter), type the line from the table, press Enter and follow the browser:

| AI | Sign in with |
|---|---|
| Claude | `claude auth login` |
| Codex | `codex login` |
| Gemini, which is the Antigravity program | `agy login` |

4. Choose the AI in the settings, under **Ask**. Then open the Ask tab, click the text box, type a question and press Enter.

| It says | Do this |
|---|---|
| "... isn't installed" | Do step 2. If you just installed it, close Vibeland and start it again |
| "... is signed out" | Do step 3 again |
| "... took too long" | Try the same AI in the terminal. If it hangs there too, it isn't Vibeland |

### Another AI, or one on your own computer

Choose **Something else** and type a command. It gets the question as text and has to answer in text. With Ollama, which runs on your computer and needs no account:

1. Install Ollama from its site.
2. In a terminal get a model once. This can take a while and a few gigabytes:

```text
ollama pull llama3.2
```

3. In the settings type this next to **Something else** and press Enter:

```text
ollama run llama3.2
```

## Undo

- Empty a field under **Accounts** to turn that part off.
- To take the permission back, remove the app in your Spotify account under apps, or in Discord's settings under authorized apps.
- Sign-ins are kept by Windows, in Credential Manager, under the name Vibeland. Remove them there to sign in again.
