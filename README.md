# Launchtype

*[Leer en español](README.es.md)*

I wrote this app to quickly launch commands (applications) with or without command line arguments.

I have an app on my mac called [Launchbar](https://www.obdev.at/products/launchbar/index.html) which does this very efficiently, letting me run apps or websites by the use of small commands or abreviations.

I don't like having a cluttered desktop on Windows, and sometimes I have a lot of different websites to run with complicated URLs and I have to find the text file where I have them stored, copy the address to the browser, etc. this is now over.

This is a launcher that can be used with the press of ctrl+alt+space, or ctrl+cmd+space on the Mac (maybe I will make it configurable later).

You can add commands via the UI, for example add chrome.exe using a URL as arguments to run a website, or add your favorite game as the path to directly run that game using a comand.

From the UI you can also copy existing commands, edit them, and delete.

The commands are stored in a commands.json file (or any other file you specify in the command line). which is modifiable via any text editor that supports JSON formatting to make it readable.

> This used to be a Python app. It is now written in Rust (wxWidgets UI through [wxDragon](https://crates.io/crates/wxdragon)), which means a single native executable, no interpreter, no virtualenv and no dependency install on the machine you run it on. It runs on Windows and macOS.

## Installing

Grab the folder produced by a build (see below) and drop it wherever you like — Launchtype is portable. On Windows that folder holds `launchtype.exe`, `prism.dll`, `sounds/` and `locale/`. On macOS it is `Launchtype.app`.

All your data files live **next to the executable** (next to the `.app` bundle on macOS), so the whole thing can sit on a USB stick or in your Dropbox:

`commands.json`, `settings.json`, `timers.json`, `alarms.json`, `clipboard_history.json`, `realtime_history.json`, `snippets/`, `screenshots/`.

Nothing is written to the registry, `AppData` or `~/Library`.

## Building from source

You need:

1. **Rust stable** (1.92 or newer). Install it with [rustup](https://rustup.rs); the pinned toolchain is in `rust-toolchain.toml`.
2. **A C++ toolchain** for wxWidgets: on Windows, the Visual Studio Build Tools with the "Desktop development with C++" workload; on macOS, the Xcode command line tools (`xcode-select --install`).
The Prism speech SDK, used for screen reader output, needs no setup: the Windows and macOS slices the build links are committed under `vendor/prism-sdk/` (~6 MB) and `crates/prism-sys/build.rs` defaults to them. Set `PRISM_SDK_DIR` to a full `prism-sdk-vX.Y.Z` only to build against a different version or a Linux target.

Then:

```bash
cargo build --release -p launchtype
```

The binary lands in `target/release/launchtype` (`.exe` on Windows). During development `cargo run -p launchtype` works too — on Windows the build script copies the Prism DLLs next to the binary so it just runs.

Run the tests with `cargo test`.

### Windows: build, deploy and relaunch

```powershell
pwsh ./scripts/deploy.ps1
```

This builds in release mode, assembles `dist/` (exe + Prism DLLs + `sounds/` + `locale/`), stops the running instance, copies everything to `%USERPROFILE%\stuff\software\launchtype` and relaunches it. Your data files in the target folder are never touched.

### macOS: build the .app bundle

```bash
./scripts/bundle-mac.sh
```

This produces `dist/Launchtype.app`, ad-hoc signed, with `LSUIElement` set so it lives in the background and is summoned by the hotkey rather than showing a Dock icon. The first screenshot will ask for the Screen Recording permission.

The bundle is built for the host architecture only. `libprism.a` is universal, so a universal app is possible by building both `aarch64-apple-darwin` and `x86_64-apple-darwin` and `lipo`-ing the two binaries together; the script does not do this today.

### Layout of the code

| Crate | What lives there |
|-------|------------------|
| `crates/launchtype-core` | Data model, storage, search, settings, i18n, realtime data sources — no UI, fully unit tested |
| `crates/launchtype-services` | Side effects: running commands, sounds, clipboard, screenshots, Steam and installed-app scanning, AI vision, schedulers |
| `crates/launchtype-app` | The wxDragon UI, dialogs, global hotkey, speech |
| `crates/prism`, `crates/prism-sys` | Safe wrapper and bindings for the Prism speech SDK |

Translations are gettext catalogs in `assets/locale/<lang>/LC_MESSAGES/`. `scripts/compile_catalog.py` compiles a `.po` into a `.mo`, and `scripts/check_msgids.py` checks that every translatable string in the code has an entry. `scripts/check_mnemonics.py` checks that no window uses the same Alt key twice, in either language.

## Usage

The app includes several command line parameters:

- `-m, --start-minimized`: Start the application minimized
- `-s, --snippets-on-invoke`: Start in snippets mode instead of commands mode
- `-q, --quiet`: Disable all sounds for this run
- `-c, --commands [file]`: Specify a custom commands file (default: commands.json)
- `-l, --steam-library [path]`: Specify a custom Steam library path (default: C:\Program Files (x86)\Steam\steamapps)

Once you add a command using the Add button in the UI, in order to use it you can either:

1. Select it from the list
2. Type its shortcut (if any) in the input field of the UI.
3. Type enough letters in the command's display name for it to show up in the list and the screen reader to speak it.

In commands mode a "Sort commands by" combo box lets you order the list by last modified (the default) or by number of uses. The choice is remembered.

## Portable paths (variables)

Launchtype is meant to travel: copy the folder to another machine — or to a Mac — and keep working. Two things normally break that, and both are solved by variables you can put in a command's path or arguments.

A variable is written `{{name}}` and every machine resolves it for itself. The double braces are deliberate: `%name%` would be ambiguous with percent-encoded URLs (`?sex%5B%5D=female`), which are common in real command arguments.

### Folder variables

| Variable | Windows | macOS |
| --- | --- | --- |
| `{{home}}` | `C:\Users\you` | `/Users/you` |
| `{{desktop}}`, `{{documents}}`, `{{downloads}}` | your Desktop / Documents / Downloads | the same folders |
| `{{music}}`, `{{pictures}}`, `{{videos}}` | your Music / Pictures / Videos | the same folders |
| `{{onedrive}}` | your OneDrive folder | your OneDrive folder |
| `{{appdata}}` | `%APPDATA%` (Roaming) | `~/Library/Application Support` |
| `{{localappdata}}` | `%LOCALAPPDATA%` | `~/Library/Application Support` |
| `{{programfiles}}` | `C:\Program Files` | `/Applications` |
| `{{programfiles86}}` | `C:\Program Files (x86)` | `/Applications` |
| `{{programdata}}` | `C:\ProgramData` | `/Library/Application Support` |
| `{{temp}}` | the temp folder | the temp folder |
| `{{launchtype}}` | the folder Launchtype runs from | the same |
| `{{username}}` | your login name on its own, for arguments | the same |

Windows-style backslashes are translated automatically, so `{{home}}\stuff\notes.txt` written on Windows opens `/Users/you/stuff/notes.txt` on a Mac.

### Browser variables

`{{browser}}` is whatever your operating system uses to open a link, so a command with `{{browser}}` as its path and a URL as its argument works everywhere.

`{{chrome}}`, `{{firefox}}`, `{{edge}}`, `{{brave}}`, `{{vivaldi}}`, `{{opera}}` and `{{safari}}` name a specific browser, so you can keep some links in one browser and some in another. Each is looked up in the usual install locations for the current platform, and **falls back to `{{browser}}` when that browser is not installed** — a `{{chrome}}` command still opens on a Mac that only has Safari, rather than failing.

### The query variable

`{{query}}` is the one variable no machine can answer: Launchtype asks *you* for it, every time the command runs. It turns a command into a template, so one saved command covers everything you might ever want to look up instead of one command per search.

```
Path:      {{browser}}
Arguments: https://www.google.com/search?q={{query}}
Name:      google
```

Run that and the window stays up: the input field is now asking for the search words rather than searching your commands, and your screen reader says "Query parameter 1" over its own sound. Type what you are looking for, press Enter, and the browser opens on the results. Nothing filters while you type — the text is the answer, not a search — so a query may start with `?`, `@` or any other mode character without switching modes, and a distinct typing sound plays on each keystroke so you can hear which of the two the input field is doing.

A command may hold as many as it likes, in the path as well as in the arguments. They are asked for in the order they appear, path first, announced as "Query parameter 1", "Query parameter 2" and so on, and the command launches once the last one is in. Escape backs out without running anything.

Answers landing inside a URL are percent-encoded, so spaces, accents, ampersands and commas all survive: searching for `cats, dogs` opens one search for `cats, dogs` rather than two arguments. Anywhere else the answer is passed through exactly as typed, because a `{{query}}` standing in for a file name has to stay a file name:

```
Path:      {{home}}\bin\rg.exe
Arguments: -i, {{query}}, {{documents}}
Name:      search my documents
```

Wikipedia works the same way, with the answer in the path of the URL rather than in a query string: `https://en.wikipedia.org/wiki/{{query}}`.

### The date and the time

Four variables are answered from the clock rather than from the machine:

- `{{date}}` — today, month/day/year (`08/25/2026`)
- `{{fecha}}` — today, day/month/year (`25/08/2026`)
- `{{time}}` — the time now, 12-hour (`3:07 PM`)
- `{{hora}}` — the time now, 24-hour (`15:07`)

The name picks the convention, not the language Launchtype is running in. A snippet is written in the language it will be *read* in, so a Spanish speaker writing to a client in the States wants `{{date}}` in that one line and `{{fecha}}` in the rest.

They are never asked for. If you want to be *asked* for a date — the day a report was requested, say — name the variable something else: `{{fecha de solicitud}}` is a question, `{{fecha}}` is today.

### Variables of your own

`{{hi}}`, `{{sig}}`, `{{disclaimer}}` — a name and the text you keep typing. Write the name once, use it in as many snippets and commands as you like, and change the text in one place when it changes.

They are kept in `snippets/placeholders.json`, a plain JSON object you can open and edit by hand:

```json
{
  "hi": "Hola, ¿qué tal?",
  "sig": "Un saludo,\nOscar"
}
```

A variable may be written in terms of the others, including the clock ones and the questions:

```json
{
  "header": "Madrid, {{fecha}}",
  "close": "{{header}}\n{{sig}}"
}
```

A name that reaches itself — directly, or the long way round through two others — stops there and is left on screen as `{{name}}`, rather than looping.

The built-ins win. A variable of your own called `home`, `query` or `fecha` is refused when you write it, because those already mean something everywhere else.

They have a mode of their own, `_` (underscore). It lists everything in the file, searchable by name or by what it says, and the ordinary buttons do the ordinary things: **Add** writes a new one, **Edit** changes the one you are on, **Delete** removes it. Enter edits too — there is nothing to launch here, and a variable is used by *naming* it from a snippet or a command rather than from this list.

### Adding them

In the Add and Edit Command dialogs, the "Path variable..." and "Argument variable..." buttons open a menu of every variable with its description and what it resolves to on this machine. `{{query}}` leads the menu — it is the one with nothing to resolve — and your own variables come after the built-ins, each shown with the text it stands for. Choosing one inserts it where the cursor is and leaves you in the field, so you can carry on typing.

The Snippet dialog has the same menu under "Insert variable...", offering the clock and your own — a snippet holding `{{programfiles}}` is nobody's idea of a signature, though it still works if you type it. So does the Add/Edit Variable dialog, which is how a variable gets written out of the others.

The Browse button also does this for you: pick a file inside your user folder and it is stored as `{{home}}\...` rather than with your user name baked in.

### The startup check

When Launchtype finds paths that only work on this machine it offers to replace them. It looks the first time each commands file is used after Launchtype starts, whether that is at startup or on switching to it. The list is grouped by rule rather than by command — one line reading `C:\Program Files\Google\Chrome\Application\chrome.exe becomes {{chrome}} (189 used)` rather than 189 separate rows — and everything is ticked by default. "Fix selected" rewrites them, "Not now" asks again the next time Launchtype runs, and "Never ask again" turns the check off (you can turn it back on in Settings).

The same dialog also lists paths that no variable can rescue — a drive letter or a network share that only exists on the machine the command was added on. Those are shown for information only; edit or delete those commands yourself. They never open the dialog on their own, so a few dead drive letters will not nag you at every start.

## Path mode

Press `/` (slash) in the input field and Launchtype looks at what you have copied. Files copied in Explorer or Finder, a path from "Copy as path", several paths pasted out of a terminal, a `file://` URL from a browser — all of them arrive the same way. The results list then becomes the things worth doing to those files, and each row says which files it will do it to, so what you hear before pressing Enter is exactly what will happen: "Convert recording.wav to FLAC", "Summarize 3 files with Claude", "Open a terminal at music".

Entering the mode announces what it found — the name when there is one file, the count when there are several, "nothing on the clipboard" when there is nothing. Copy something new and pick "Read the clipboard again" rather than leaving and coming back.

Only rows that apply are listed. A clipboard of MP3s offers no "convert to MP3"; a text file offers no media conversions at all; a video is the only thing that offers "extract the audio track". A folder is the one exception: nothing looks inside one until you press Enter, so every conversion is offered for it.

### Converting audio

`ffmpeg` does the work, so it has to be installed — on `PATH`, in one of the usual install folders, or named in Settings. MP3, FLAC, WAV, M4A and OGG are the targets, and a video converts just as readily as a sound file: point it at an MKV and ask for MP3 and you get the soundtrack.

**Every conversion is checked before it is believed.** `ffprobe` reads the file that came out and it only counts as converted if it really has audio in it and lasts about as long as the original. ffmpeg exits successfully on plenty of files it only half wrote, and this is the difference between noticing that and not.

Once a conversion has passed that check the original is deleted, which is the point of the mode — you converted it because you wanted the other format. Untick "Delete the original file after a verified conversion" in Settings to keep both. A conversion that fails the check deletes *the output* instead and leaves your file exactly where it was; you are told which file and why.

Nothing is ever overwritten. If `song.flac` already exists you get `song (2).flac`.

**A folder converts everything inside it.** Copy a folder — or several, or a folder and some files together — and the conversion rows take it on: "Convert everything in music to MP3", "Convert song.wav and everything in music to MP3". Subfolders are included, so a whole library or a season of episodes goes in one press.

Nothing looks inside the folder until you press Enter. That is deliberate — building the list never touches the disk, which is what keeps a folder on a sleeping network share from stalling the mode — so the row cannot say how many files it will convert and promises the folder instead. On Enter every file whose *name* says it is audio or video is handed to ffmpeg, with no probing first: a name that lies about its contents fails like any other, one line in the report, and the rest of the batch carries on. Files already in the format you asked for are skipped, so "convert everything in music to MP3" on a folder of MP3s converts nothing rather than rewriting every one of them.

Everything else about a conversion is unchanged, **including the deletion**: each file is verified with ffprobe and then its original is deleted, which for a folder means the originals throughout it. Untick "Delete the original file after a verified conversion" in Settings first if that is not what you want. Each output lands beside its own source, in the subfolder it came from, and the mode then lists everything it wrote.

A folder that cannot be read, or that holds nothing worth converting, says so by name. Conversions are the rows a folder takes part in: transcription, media information and the Claude rows still work on the files you copied yourself.

**"Extract the audio track"** is a different thing from converting, and only shows up for a video you copied yourself, never for a folder: the audio is copied out of the container without being re-encoded, so nothing is lost and a two-hour film takes a second. It lands in whatever container that codec belongs in — AAC into `.m4a`, Vorbis into `.ogg` — and the video is left alone. A codec with no container of its own says so rather than quietly re-encoding.

### Transcribing

**Claude cannot listen to audio.** The API takes text, images and PDFs and nothing else, so transcription is done on your own machine by Whisper, which you install separately: whisper.cpp's `whisper-cli`, the OpenAI `whisper` command, `whisper-ctranslate2` or any of their work-alikes. Launchtype finds it on `PATH` or you name it in Settings, alongside the model to use — a name like `base` or `small` for the OpenAI-style commands, the path of a `ggml-*.bin` file for whisper.cpp.

Whatever the recording is, ffmpeg decodes it first, so any format ffmpeg reads can be transcribed. The transcript goes on the clipboard *and* is saved as a `.txt` beside the recording, so a long transcription never has to be run twice — and the mode then lists that transcript, ready to be summarized or proofread.

### Asking Claude

These use the Claude Code subscription you are already logged in to, the same one the screenshot descriptions use, with the model you picked in Settings. They work on text files and PDFs; point one at a recording and it is transcribed first and the transcript is what Claude reads.

- **Summarize** — what the files are and what is in them, read out and copied.
- **Ask Claude about...** — you type a question, Claude answers it from the files. Read out and copied.
- **Proofread** — spelling, grammar and punctuation, with the corrected text copied ready to paste. Text files only: it gives you back what you wrote, corrected.
- **Translate...** — you type a language, the translation is copied with the layout of the original kept.

Nothing is ever silently shortened. Too much text to send in one request, or a PDF too large, is reported as exactly that — a summary of the first fifth of a document, presented as a summary of the document, would be worse than no summary at all.

### The rest

- **Media information** reads out how long a file is, its codec, sample rate, channels, bitrate, size and video size if it has one, and copies the same line so you can paste it.
- **Text information** is the same for a text file: lines, words, characters and kilobytes.
- **Copy the contents** puts a text file on the clipboard; several files are joined under their names.
- **Open in Visual Studio Code** opens everything in one window.
- **Open a terminal** opens a folder — for a file that means the folder it sits in, and the row says which folder that is. Duplicates are collapsed, so five files from the same folder open one terminal.

Conversions and transcriptions run in the background and the window stays usable while they do; a second Enter while one is running is refused rather than starting the same work twice.

## Settings

The Settings button in the UI opens a dialog where you can persist the following preferences to `settings.json`:

- Enable sounds
- Start minimized
- Start in snippets mode when invoked
- Check commands files for machine-specific paths (see [Portable paths](#portable-paths-variables))
- Steam library path
- Steam Web API key and Steam account, for [not installed Steam games](#steam-games-not-installed)
- AI model used for screenshot descriptions (Claude Opus, Sonnet or Haiku)
- Interface language (same as the system, English or Spanish) — applied the next time the app starts
- Date format: the order typed dates are read in, year first either way — year, month, day (US, `20251001`) or year, day, month (European, `20150110`). Used by [Google Calendar mode](#google-calendar)
- Commands file — a dropdown of every commands-shaped `.json` sitting next to the app, so you can keep separate sets (work, home, a game) and switch between them without restarting. You can also type a new name to start a fresh one. [`>` mode](#switching-commands-files) switches faster.
- SSH server, port, user name, private key file and password, used by SSH mode
- Vault lock timeout in idle minutes, and how many seconds a copied vault secret may sit on the clipboard (see [Encrypted vault](#encrypted-vault))
- ffmpeg program or folder, whether a verified conversion deletes the original, and the Whisper transcriber and model, all used by [path mode](#path-mode). Leave the two program boxes empty to look for them on `PATH`.

Command line flags override these persisted settings for the current run (for example, passing `-q` disables sounds even if the setting is enabled, and passing `-m` starts minimized even if the setting is off).

Every field has an Alt key of its own. OK, Cancel and the Browse buttons have none: Enter saves, Escape cancels, and each Browse button comes right after its field.

## Switching commands files

Type `>` (greater than) to switch between the commands files next to the app, such as one for home and one for work. Launchtype says which one is in use and which one Enter will switch to. The one in use is last in the list, so with two files `>` and then Enter always swaps them. With more, arrow to the one you want or type part of its name.

After a switch you are back in commands mode with the new file, ready to run something from it. The choice is remembered for the next start, unless this run was started with `-c`.

## Merging another commands file

The "Merge in..." button brings commands over from a second `commands.json` — the one from your other machine, a set a friend sent you, or the work file you keep alongside the home one. Browse to it and, if it really is a commands file, a dialog lists what it holds.

**Only commands you do not already have are listed.** A command counts as one you already have when it shares an id with one of yours, or when it points at the same path with the same arguments under the same display name (letter case and `\` versus `/` do not count as a difference). The dialog says how many were left out for that reason.

Merging is purely additive, and that is the whole design:

- nothing already in your list is edited, re-pointed, renamed or deleted;
- you are never asked whether to replace a command you already have — those are not on the list to begin with;
- the worst a careless merge can do is add rows, which you can then delete.

Everything on the list is ticked to begin with; "Select all" and "Select none" are there for when you only want a few out of a long file. Each row reads as the command's name, its path, and anything the checks turned up about it:

- **its shortcut is already taken** — by one of your commands, or by an earlier command in the same file. Only the first command matching a shortcut ever runs, so the imported copy comes in without one rather than arriving dead; give it a new shortcut from the Edit dialog.
- **an unresolved variable** — a `{{typo}}`, or a variable from a newer version, in the path or the arguments. It would be launched literally.
- **a path that does not exist here** — a program that machine had and this one does not. It is only a warning: import it anyway if you are about to install it.

None of those block an import; they are there so nothing arrives as a surprise. Imported commands start with a run count of zero, since the runs happened on the other machine.

## Snippets

Snippets are pieces of text that, when their filename is typed to the input field of the UI, the content of the file is put in the clipboard.

In order to use snippets, you need to create .txt files in the snippets folder of the app. In snippets mode the Add button makes one for you, Edit changes the one you are on and Delete removes it; "Open Snippets folder" opens that folder in your file manager.

The name of the file is its shortcut, without the txt extension, and the content is what gets coppied.

For example, if you have a file called email.txt in the snippets folder which contains the text my_email@gmail.com, whenever you type "email" in the input field of the app and select it from the list by pressing enter, your email will be in the clipboard, my_email@gmail.com.

In order to access snippets you need to be in snippets mode, you can do this by typing a dash character (-) in the input field. This will cause all the commands to be removed form the list and the snippets will show up.

To go back to commands mode, you can press the period key (.). anyway, each time the app is opened by using the launcher hotkey, it is by default in commands mode so nothing needs to be done.

### Snippets that ask

A snippet copies as it stands, which covers a signature. It does not cover the mail you send twice a week with two words changed — one snippet per report, if the text has to be literal.

Write those two words as `{{a name}}` and the snippet becomes a template. Press Enter on it and, instead of copying, the window stays up and asks you for each one in turn, exactly as a command's `{{query}}` does: the same sounds, the same numbering, Escape to back out, and the filled-in text on the clipboard once the last answer is in.

```
snippets/informe.txt:

Hola, te envío el informe de {{informe}}, solicitado el {{fecha de solicitud}}.
Un saludo.
```

That asks two questions — "informe, query parameter 1", "fecha de solicitud, query parameter 2" — and the name is announced first, because the name is the part that says what to type.

One rule decides what is asked and what is not: **a name Launchtype knows is filled in, a name it does not know is asked for.** What it knows is [everything above](#portable-paths-variables) — this machine's folders and browsers, the clock's `{{date}}`/`{{fecha}}`/`{{time}}`/`{{hora}}`, and the variables of your own. So `{{fecha}}` is today without asking, `{{sig}}` is your signature without asking, and `{{informe}}` — which is nobody's name for anything — is a question.

A name is asked **once** however often it appears, and filled in everywhere. That is the point of naming it: `{{nombre}}` three times in a letter is one thing said three times, not three things to type. Case and spacing do not matter — `{{Informe}}`, `{{ informe }}` and `{{INFORME}}` are one question, put in the first spelling you used.

`{{query}}` is the exception, and keeps the meaning it has in a command: one question each, in reading order, however many you write.

Questions are found through your own variables as well, so a variable holding `{{nombre}}` makes every snippet that uses it ask for the name.

Nothing is encoded or rewritten on the way to the clipboard — a snippet is prose, and it arrives as you typed it.

The Add and Edit Snippet dialogs say all this in one line above the Contents box, and have an "Insert variable..." button offering the clock, your own variables, and a way to write a new one.

## Clipboard History

Clipboard history can be accessed by pressing ? (question mark) in the input field. It will show up to 50 text items that you coppied to your clipboard, and it persists across restarts.

It will only work with textual items, not file paths or stuff like that.

## Steam Games Launcher

Steam games launcher mode can be accessed by pressing , (comma) in the input field. This mode scans your Steam library for installed games and lets you launch them directly.

The scanner looks for installed games in your Steam library folder (default: C:\Program Files (x86)\Steam\steamapps) by parsing the appmanifest files. You can specify a custom Steam library path using the `-l` command line option or in the Settings dialog.

Once in Steam mode, you can search for games by name using fuzzy matching, just like with commands. Selecting a game will launch it through Steam.

Games can carry shortcuts, the same way apps do in `@` mode: select a game and press Edit (Alt+E), type the shortcut, and press OK. Typing that shortcut exactly in `,` mode then leaves that game as the only result, and the list shows it after the name. Clearing the field takes the shortcut away, and so does Delete on the game — which removes the shortcut only, never the game. A shortcut belongs to one game at a time. They are kept in `steam_shortcuts.json` beside `commands.json`, filed under the game's appid rather than its name, so they survive rescans and renamed games.

### Steam games not installed

Typing `;` (semicolon) lists the games your Steam account owns that are not installed, alphabetically, and Enter on one opens Steam's own install dialog for it (`steam://install/<appid>`), where you choose the drive and start the download. Search works as in `,` mode.

Launchtype asks Steam which games the account owns, which takes a Steam Web API key. The first time you enter `;` it asks for one; the dialog has a button that opens [steamcommunity.com/dev/apikey](https://steamcommunity.com/dev/apikey), where Steam gives you a key once you are signed in (it asks for a domain name; any will do). The key is kept in `settings.json`, and the Settings dialog is where to change it. A key Steam turns down is forgotten, so the next visit asks again.

The account is the one that last signed in to the Steam your library belongs to, read from Steam's `config/loginusers.vdf`. When that cannot be read — the library is on another drive, say — the dialog asks for the account too: a SteamID64, a profile URL, or a custom URL name. Settings has the same field, to point the mode at another account.

A game counts as installed when its appmanifest is in the configured library or in any other library Steam's `libraryfolders.vdf` lists, so games on a second drive are not offered again. Steam only shares the list of an account whose game details are public, or with that account's own key.

### Uninstall Steam games

Typing `)` (closing parenthesis) lists the Steam games installed in any of Steam's libraries, largest first, each with the space it takes (`Portal 2, 12.5 GB`). The size is the one Steam records in the game's appmanifest, so nothing is measured on disk and the list appears at once. Enter on a game opens Steam's own uninstall confirmation for it (`steam://uninstall/<appid>`); nothing is deleted until you confirm there. Typing searches the game names.

To go back to commands mode, press the period key (.).

## Applications

Applications mode can be accessed by pressing @ (at sign) in the input field. It lists every program installed on this machine — no adding, no configuring — and launching one works exactly like launching a command: type enough of its name for it to show up, arrow to it, press Enter.

Where the list comes from depends on the platform:

- **Windows**: the shell's Applications folder, the same virtual folder `shell:AppsFolder` opens and the Start Menu searches. That means desktop programs (everything with a Start Menu entry), Microsoft Store and other packaged apps, and the control-panel entries Windows synthesises — Task Manager, Print Management, the Visual Studio command prompts. Each one is started through the shell that listed it, so a Store app comes up the same way it does from the Start Menu, and a program launched this way is never elevated just because Launchtype is.
- **macOS**: every application bundle in the Spotlight index, plus a walk of `/Applications`, `/System/Applications` and `~/Applications` (one level into their subfolders) for machines with indexing turned off. Bundles are started with `open`, which is the only supported way to launch one.

Nothing is filtered out for being uninteresting. If the Start Menu or Launchpad can reach it, `@` can reach it, help files and uninstallers included.

Steam games are the one exception: they have `,` mode of their own. Windows puts a Start Menu shortcut next to every installed game — 78 of 433 rows on the machine this was written against — so without this `@` would read the whole library out a second time. Anything launching through a `steam://` URL is left to `,`; Steam itself is a program like any other and stays.

Searching folds accents off both what you type and what the list holds, because these names arrive in whatever language the OS is running: on a Spanish Windows, `administracion` finds "Administración de equipos" without reaching for the accent keys. The list is sorted the same way, so accented names sit next to their neighbours instead of after "z".

With hundreds of programs installed, a short search can still leave a dozen rows above the one you want. Give that app a shortcut: select it and press Edit (Alt+E), type the shortcut, and press OK. From then on typing the shortcut exactly in `@` mode leaves that app as the only result, the same way a command's shortcut does in commands mode, and the list shows it after the name. Clearing the field in the same dialog takes the shortcut away, and so does Delete on the app — which removes the shortcut only, never the app. A shortcut belongs to one app at a time. They are kept in `app_shortcuts.json` beside `commands.json`, filed under the app's identity rather than its name, so they survive rescans and renamed Start Menu entries.

The list is read once in the background when Launchtype starts, and shown straight away from then on. Each time you enter the mode it is checked again in the background, which takes a few hundred milliseconds, so a program installed this morning is there without restarting Launchtype: if anything was installed or removed since your last visit, the list is updated, along with the results of whatever you have typed by then. It is not touched while you are arrowing through it; the change shows up the next time you type something or enter the mode.

The Copy button becomes "Copy path" here, and copies the path to the selected app's executable, not to its shortcut; so does the Copy Args button, which becomes "Copy program file (Alt+O)". It is handy for turning something you found with `@` into a saved command. On Windows the path is whatever the Applications folder records the entry as pointing at, so it works for programs whose identity gives nothing away: Firefox is listed under the opaque id `308046B0AF4A39CB` and still yields `C:\Program Files\Mozilla Firefox\firefox.exe`. Store and other packaged apps have no such path — Windows starts them by identity, and their files live in a locked-down `WindowsApps` folder under a name that changes with every update — so those say "This app has no program file to copy" instead. On macOS the path is the `.app` bundle, which is what a Mac means by the application.

To go back to commands mode, press the period key (.).

## Uninstall apps

Typing `(` (opening parenthesis) lists every program installed on this machine, largest first, each with the space it takes (`Visual Studio Community 2026, 8.3 GB`), and Enter on one starts its removal. Typing searches the program names.

Nothing is read at startup, or until you enter the mode. The list is loaded in the background then, with a "Finding the installed apps" row standing in for it meanwhile (about a second), and the number of apps is announced once it is there. It is kept for later visits, and loaded again after an uninstall has run, or when you press Enter on "Reload the list of installed apps" at the end of it.

Where the list comes from:

- **Windows**: the programs Settings lists under Installed apps. That is the uninstall entries in the registry (for every user, 64- and 32-bit, and for you alone), plus the Microsoft Store apps installed for you. Updates, hidden system components and parts of Windows are left out, and so are Steam games, which `)` handles. The size is the one the program recorded when it was installed; for a program that recorded none, its install folder is measured instead.
- **macOS**: the application bundles in `/Applications` and `~/Applications` (one level into their subfolders), each measured on disk.

What Enter does:

- A desktop program's own uninstaller is started, the same one Settings starts, and it asks before removing anything. A Windows Installer (MSI) program goes straight to the "Are you sure you want to uninstall this product?" question rather than the change/repair wizard. The window hides, and an uninstaller that needs administrator rights brings up the UAC prompt.
- A Store app, or a Mac application, is removed by the system without a question, so Launchtype asks first. Yes removes it (on a Mac, moves it to the Trash, where it can be put back from) and says when it is done.

The "Sort apps by" dropdown after the list, shown only in this mode like the sort in commands mode, orders the list by size (largest first, the default), name, install date (newest first) or publisher. Sorted by install date or publisher, each row also says its date or publisher, so you hear why it is where it is. The choice is remembered.

To go back to commands mode, press the period key (.).

## Task manager

Typing `<` (less than) lists the programs that are running, and Enter on one ends it. A program running several times over is one row that says how many instances it has (`chrome, 1.5 GB, 12 instances`), and ending it ends all of them. Typing searches the program names.

The window stays open and says how it went. The input field is then empty and has the focus again, so pressing Enter twice never ends a second task: with nothing typed, Enter in the input field ends nothing until you have arrowed to a task.

**Ending is immediate, and unsaved work in that program is lost.** On Windows the program is terminated, as Task Manager's "End task" does. On macOS it is asked to quit first, and forced to if it is still there three seconds later.

Launchtype tries with your own rights first. If the program will not end that way, because it belongs to another user or runs as administrator, Launchtype asks for administrator rights: the UAC prompt on Windows, the password dialog on macOS. Turn it down and the program is left running. A few security programs protect themselves even from an administrator, and those are reported as not ended.

The "Sort tasks by" dropdown after the list orders it by memory (the default), CPU, name or number of instances. Sorted by CPU, each row says its share of the whole computer instead of its memory. The choice is remembered. CPU use is measured for a fifth of a second as you enter the mode, so it is what each program was using at that moment.

The list does not change while you are reading it. It is read again when a task has been ended, and when you type `<` again.

Programs the computer cannot run without are left out, because ending one crashes the machine or signs you out: on Windows `csrss`, `lsass`, `services`, `smss`, `svchost`, `wininit`, `winlogon` and the system's own processes; on macOS `kernel_task`, `launchd`, `loginwindow` and `WindowServer`. So is Launchtype itself, which has an Exit button.

To go back to commands mode, press the period key (.).

## Chrome profiles

Type `&` (ampersand) to list the profiles Google Chrome has on this computer, each with the account signed in to it. Press Enter on one to switch to it. Chrome does not open then: it opens in that profile the next time a command opens it, and you are back in commands mode, ready to run one.

The profile in use is marked "current", and it stays in use until you pick another. The last row, "The profile Chrome used last", goes back to letting Chrome decide.

The choice applies to commands that run `{{chrome}}`, or the installed Chrome by its full path. A command that already has `--profile-directory` among its arguments keeps its own profile. It does not apply to `{{browser}}`, because the system opens those links and cannot be told a profile, or to Chrome opened from outside Launchtype.

To leave without switching, press the period key (.).

## Screenshots

Screenshot mode can be accessed by pressing ' (apostrophe) in the input field. The window hides itself before capturing, so Launchtype never appears in the shot. Eight actions are available, each with a number as its shortcut:

1. capture the active window to the clipboard.
2. capture the entire screen to the clipboard.
3. describe the active window.
4. describe the entire screen.
5. explore the regions of the active window.
6. explore the regions of the entire screen.
7. grab a specific region of the active window.
8. grab a specific region of the entire screen.

The first two just copy the resulting JPEG file to your clipboard so you can paste it into any app that accepts image files.

**Describe** sends the capture to an AI and speaks back a description written for someone who cannot see the screen.

**Explore regions** asks the AI for up to 8 interesting areas of the capture (dialogs, toolbars, text areas, button groups...) and puts them in a list. Selecting one crops the image to that region and copies the crop to your clipboard.

**Grab specific region** asks what to look for in a dialog with a single field — type something like `the ok button` and press OK, or press Cancel to call the whole thing off. If the AI finds it, the crop lands on your clipboard; if not, it says why.

The AI features use **your existing Claude or ChatGPT login**, not an API key: the Claude Code OAuth token from `~/.claude/.credentials.json` first, falling back to the Codex CLI token in `~/.codex/auth.json`. If neither is present, the app tells you so. The model used for Claude is chosen in the Settings dialog.

Nothing here fails quietly. Whenever a capture, a save or an AI call goes wrong — no login, an expired session, no network, a full disk, an element the AI could not find — the reason is spoken *and* shown in an error dialog, which brings the window back up so the message cannot be missed.

To go back to commands mode, press the period key (.).

## Timers

Timer mode can be accessed by pressing `[` (left bracket) in the input field. It holds two types of timer, picked from the **Type** dropdown in the dialog:

- A **timer** counts down for a number of minutes and then notifies you.
- A **stopwatch** has no end: once started it plays its sound every so many seconds, minutes or hours until you stop it. Several can run at once — for a talk, say, one sounding every minute and another, with a different sound, every five.

Add a timer with the Add button, or change one with the Edit button. The dialog lets you set:

- A **title** and **description** (announced via your screen reader when a timer fires; a stopwatch announces only its title and the time).
- The **type**: timer or stopwatch. The fields of the other type are disabled.
- For a timer, the number of **minutes** to count down and a **repeating** checkbox.
- For a stopwatch, how often it sounds: a number and a unit (**seconds**, **minutes** or **hours**).
- A **sound**, picked from the tones bundled in `sounds/timers/` for timers or `sounds/stopwatch/` for stopwatches (short ticks and markers, so one can sound every second). Choose "Custom file..." to use any .wav on your system via Browse, or "No sound" for the system beep. Each pick plays as you land on it, so you can arrow through the list to audition the tones.

When a timer fires it speaks its title and description and plays its sound — or beeps — once. A stopwatch plays its sound each time and speaks its title and how long it has been running ("talk: 5 minutes"). Pressing Ctrl+Alt+Space (Ctrl+Cmd+Space on Mac) while a timer's or an alarm's sound is playing just stops the sound; the window does not come up. When two stopwatches sound on the same second, the one with the longer interval is the one heard, in sound and in speech.

Editing a timer that is counting down restarts the countdown against the new number of minutes. Editing a running stopwatch keeps it running with the new interval.

Timers display in the list with their current state:

- **Non-repeating timers** show as `stopped` until started. Running them (Enter or Alt+R) starts the countdown; running them again while they are already counting down **resets** the timer. They fire once and then stop.
- **Repeating timers** fire every X minutes until manually disabled. They default to **on**, and running them (Enter or Alt+R) **toggles** them on/off.
- **Stopwatches** show as `stopped` until started, also after Launchtype restarts. Running them (Enter or Alt+R) **toggles** them on/off; while running they show how long they have been going. The time keeps moving while focus is in the input field; while focus is in the list the rows hold still, so the screen reader is not disturbed.

Timers made before stopwatches existed load unchanged, and `timers.json` keeps them in the same format; a stopwatch is saved as an entry of its own, with `"type": "stopwatch"`.

To go back to commands mode, press the period key (.).

## Alarms

Alarm mode can be accessed by pressing `]` (right bracket) in the input field. Alarms fire once per day at a specific time of day in 24-hour format.

Add an alarm with the Add button, or change one with the Edit button. The dialog lets you set:

- A **title** and **description** (announced via your screen reader when the alarm fires).
- The **hour** (0-23) and **minute** (0-59).
- A **sound**, picked from the tones bundled in `sounds/alarms/`. Choose "Custom file..." to use any .wav on your system via Browse, or "No sound" for the system beep. Each pick plays as you land on it, so you can arrow through the list to audition the tones.

A firing alarm speaks its title and description and then keeps playing its sound — or beeping — until you press Ctrl+Alt+Space (Ctrl+Cmd+Space on Mac). Alarms are the only alerts that repeat: one that goes off while you are away from the keyboard is still sounding when you get back. While it sounds, the hotkey only silences it, even if a dialog is open; press it again to bring the window up.

Editing an alarm keeps it on or off as it was.

Alarms display in the list showing the time and whether they are `on` or `off`. Run an alarm (Enter or Alt+R) to toggle its activation state.

To go back to commands mode, press the period key (.).

## Notebrook notes

Notebrook mode can be accessed by pressing `#` (hash) in the input field. It lets you fire off a quick note to your [Notebrook](https://notebrook.com) account without leaving the launcher.

Type your note and press Enter (or Alt+R). The note is posted to a channel called **feeds**, which is created automatically the first time if it doesn't exist. Whitespace is trimmed, and nothing is sent if the field is empty.

The first time you send a note you'll be asked for your **server URL** and **token** in a two-field dialog. These are stored locally in `settings.json` (which is git-ignored, so they are never committed) and reused afterwards. If the token is ever rejected, the stored credentials are cleared so you'll be asked again on the next attempt.

After sending, the app announces whether the note was sent or, if something went wrong, the reason (network error, bad URL, unauthorized token, etc.).

To go back to commands mode, press the period key (.).

## Google Calendar

Press `%` (percent) to see what is on your Google Calendar from today to 30 days ahead, soonest first, and to add to it. Type to search the events; Enter on one reads it out again.

To add an event, press the Add button (Alt+A). The input field asks for the title, then the day. The year always comes first, and the order of the month and day follows the **Date format** setting:

| You type | US order (the default) | European order |
| --- | --- | --- |
| `25` | the 25th of this month | the 25th of this month |
| `0925` / `2509` (or `925` / `509`) | 25 September of this year | 25 September of this year |
| `20260925` / `20262509` | a full date | a full date |

Every event goes in at 8:00 for 30 minutes, so the reminder your calendar is set to give is what notifies you. A day the calendar does not have is refused and left in the field to fix. A day that has already passed (typing `5` on the 14th means the 5th of this month) gets a warning, because the calendar will never remind you of it: choose **Continue** to add it anyway or **Re-enter date** to type another. Escape abandons the event.

To change an event, select it and press the Edit button (Alt+E). The same two questions come back, each already holding what the event has now, selected so that typing replaces it and Enter alone keeps it. A new day moves the event there at the same time of day and for the same length; an all-day event stays all-day.

### Setting it up

Launchtype does not use a Google Cloud project or a login. It talks to a small Google Apps Script that you deploy under your own account, which can read and write only your calendar. The first time you press `%`, the script is copied to the clipboard and a dialog walks you through it:

1. Open Apps Script (the dialog has a button for it) while signed in to Google. A new project opens.
2. Select everything in the editor, paste the script over it, and save.
3. Choose **Deploy**, **New deployment**, type **Web app**. Execute as: **Me**. Who has access: **Anyone**. Deploy.
4. Authorize it. Google warns that the app is not verified, because it is your own script: choose **Advanced**, then go to the project.
5. Copy the web app URL and paste it into the dialog.

"Anyone" only means the URL answers without a Google sign-in. Every request must also carry a secret that Launchtype generates and writes into the script. The URL and the secret are stored in `settings.json`, which is never committed. The script is also in [`crates/launchtype-core/data/google-calendar.gs`](crates/launchtype-core/data/google-calendar.gs). It uses your default calendar.

## Realtime data

Realtime data mode can be accessed by pressing `+` (plus) in the input field. It offers live values fetched from free public APIs at the moment you select them:

- `btc`: bitcoin price in euros (CoinGecko)
- `eth`: ethereum price in euros (CoinGecko)
- `usd`: what 1000 euros are worth in US dollars (European Central Bank rates)
- `oil`: brent crude oil price per barrel (Yahoo Finance)
- `gold`: gold price per ounce (Yahoo Finance)
- `ibex`: IBEX 35 stock index (Yahoo Finance)
- `w`: current weather at your location (geolocated by IP, data from Open-Meteo)
- `news`: top headlines from El País
- `cat`: Catalunya headlines from La Vanguardia
- `vila`: headlines in Catalan from VilaWeb
- `bbc`: top world headlines from the BBC
- `cc`: your Claude subscription usage (session and weekly limits, read via Claude Code's local login — no API key needed)
- `ca`: your Claude API key's spend and rate limits (see [Claude API usage](#claude-api-usage) below)
- `co`: your OpenAI Codex usage limits (read via the Codex CLI's local login — no API key needed)
- `11`: the credits left in your ElevenLabs account (see [ElevenLabs credits](#elevenlabs-credits) below)
- `t`: your computer's temperatures, fan speeds and GPU (see [Computer temperatures](#computer-temperatures) below)

Press Enter (or Alt+R) on an item: the app announces "Fetching..." and then speaks the live value through your screen reader as soon as it arrives. The window stays open so you can query several values in a row. If a lookup fails (no network, service down), the reason is announced instead.

All the online sources are free and require no API key or account, except `ca` and `11`, which report on an account of yours and ask for its API key.

To go back to commands mode, press the period key (.).

### Claude API usage

The `ca` item is for people who pay for the Claude API by the token rather than (or as well as) through a subscription. The first time you use it, a dialog asks for a Claude API key from console.anthropic.com; it is stored locally in `settings.json`, like the other tokens, and can be changed later in Settings. What gets spoken depends on the kind of key:

- A regular key (`sk-ant-api03-...`) can only see its own rate limits, so the app sends the smallest possible request (one output token from Haiku, about a millionth of a dollar) and reads the limit headers off the reply: *"Claude API: 9999 of 10000 requests per minute left, 12000000 of 12000000 tokens per minute left, limits reset in less than a minute"*.
- An Admin key (`sk-ant-admin...`, created by an organization admin in the Console) can read the organization's cost report instead, so you hear this month's spend and today's share: *"Claude API: 12.85 dollars spent this month, 0.5 today"*. Admin keys cannot send messages, so there are no rate limits to report.

The remaining prepaid credit balance is not exposed by the API at all; the Console's billing page is the only place to see it. A key rejected by both endpoints is forgotten, so the next query asks for a new one.

### ElevenLabs credits

The `11` item tells you how many credits your ElevenLabs account has left, when they are renewed and which plan you are on: *"ElevenLabs: 82108 of 121000 credits left, credits reset in 17 days 3 hours, creator plan"*. Checking uses no credits.

The first time you use it, a dialog asks for an ElevenLabs API key from elevenlabs.io; it is stored locally in `settings.json` and can be changed later in Settings. If the key is restricted, it needs access to "User"; without it, Launchtype says so and keeps the key, so you only have to edit the key on elevenlabs.io and try again. A key that ElevenLabs rejects is forgotten, so the next query asks for a new one.

### Computer temperatures

The `t` item reads your hardware sensors locally (nothing is sent over the network) and speaks a single sentence with your CPU/system temperature, GPU temperature, fan speeds and GPU load — for example: *"Temperatures: CPU 42 degrees. GPU NVIDIA GeForce RTX 5070 at 48 degrees, fan 30 percent, load 5 percent. CPU fan 1200 rpm."*

It gathers whatever your machine exposes, from several sources, and reports only what succeeds:

- **NVIDIA GPU** — read via `nvidia-smi`, which ships with the NVIDIA driver. Gives GPU name, temperature, fan percentage and load. This works out of the box on any machine with an NVIDIA card; no extra software needed.
- **Any GPU** — if no NVIDIA driver is present, the adapter name is read from Windows so you still get "GPU &lt;name&gt;".
- **CPU temperature and fan RPM** — Windows does **not** expose these to normal programs. To read them you need to install and run **LibreHardwareMonitor** with its web server turned on (see below). When it is running, Launchtype automatically picks up its readings; when it is not, the temperature sentence simply omits those parts.

#### Installing LibreHardwareMonitor (optional, for CPU temperature and fan speeds)

LibreHardwareMonitor is a free, open-source hardware monitor. Launchtype does not bundle or require it — install it only if you want CPU temperature and fan RPM in the `t` item.

1. **Install it.** The easiest way is [winget](https://learn.microsoft.com/windows/package-manager/) from a terminal:

   ```powershell
   winget install --id LibreHardwareMonitor.LibreHardwareMonitor -e
   ```

   Or download the ZIP manually from the [LibreHardwareMonitor releases page](https://github.com/LibreHardwareMonitor/LibreHardwareMonitor/releases) and extract it anywhere.

2. **Run it as administrator.** Right-click `LibreHardwareMonitor.exe` → *Run as administrator*. Administrator rights are required for it to load its kernel driver and read CPU temperatures and fan speeds.

3. **Turn on its web server.** In the *Options* menu, open *Remote Web Server* and click *Run* (the default port is 8085). LibreHardwareMonitor then serves every sensor as JSON at `http://localhost:8085/data.json`, which is what Launchtype reads locally — nothing leaves your machine. The setting is remembered, so the server comes back up automatically next time it starts.

4. **Keep it running in the background.** The readings are only available while LibreHardwareMonitor is running. In its *Options* menu you can also enable, so it is always ready after you log in:
   - *Run On Windows Startup*
   - *Start Minimized*
   - *Minimize To Tray* (and *Minimize On Close*)

OpenHardwareMonitor (the older project it was forked from) also works — turn on its *Remote Web Server* (same default port 8085) and Launchtype will read it too.

## SSH mode

Type `$` in the input field to open a remote shell on the server configured in Settings. Launchtype connects once and keeps the connection alive, so only the first command pays for the handshake.

Authentication prefers the private key file when one is set — any format OpenSSH accepts, including `-----BEGIN OPENSSH PRIVATE KEY-----` and older RSA PEM keys. If the key is passphrase-protected, the password field is tried as its passphrase. With no key file, the password is used for password authentication.

Type a command and press Enter. Standard output comes back as one list item per line, which you can arrow through; pressing Enter on a line with an empty input field copies that line to the clipboard. Anything the command wrote to standard error is shown in an alert with an OK button.

All commands run in a single persistent login shell, so `cd`, exported variables and anything your login scripts set up carry over between commands. On connect Launchtype also sources `~/.zshrc` or `~/.bashrc` (with alias expansion enabled), so aliases and PATH additions from your interactive setup work too; anything those scripts write to standard error is shown once as an alert. One exception: a `.bashrc` that begins with an interactivity guard (`case $- in *i*) ;; *) return;; esac`, common on Debian and Ubuntu) still skips itself — put the aliases you want in Launchtype above that guard. There is still no terminal attached — programs that prompt for input or draw full screens (vim, top) will not work.

## Usage stats

Stats mode can be accessed by pressing `!` (exclamation mark) in the input field. It is a read-only list showing how many commands you have run in total, your 10 most used commands and your 10 least used ones.

To go back to commands mode, press the period key (.).

## Emoji mode

Press `:` (colon) in the input field, then type what the emoji *is*. Names are the ones your screen reader uses, so "grinning face" finds 😀 and "red heart" finds ❤️.

You do not have to know the official name. Each emoji also carries its CLDR keywords, so "laugh" reaches "face with tears of joy", "coffee" reaches "hot beverage" and "tada" reaches "party popper". Type a couple of words and the closest match is first; press Enter to copy the emoji to the clipboard, then paste it wherever you were.

Names and keywords follow the app language — in Spanish you search "fuego", "cohete" or "corazón" — and accents are optional, so "corazon" works just as well. The list shows the name only, never the emoji character next to it, because a screen reader would otherwise read the same thing twice on every arrow press.

The whole table is compiled into the app: nothing is downloaded, and Windows and macOS give identical results. There are close to two thousand emoji and the list shows the best 200 matches at a time, so add a word if what you want is not there yet. Skin-tone variants are left out.

## Unit conversion mode

Press `=` (equals) in the input field and type a number. The list becomes that number converted every way there is — `100` gives "100 degrees Celsius = 212 degrees Fahrenheit", then "100 feet = 3048 centimeters", "100 kilograms = 220.4623 pounds" and on down, everyday conversions first. Press Enter on the one you want and the number alone goes to the clipboard, ready to paste. The window stays open, because one conversion is usually followed by another.

The number is not a search: it is what gets converted. Words typed after it are the search. `100 ft cm` goes straight to "100 feet = 3048 centimeters" and `70 kg lb` to "70 kilograms = 154.3236 pounds". The first unit you name is the one you are converting from, so `100 cm ft` is the other direction. Joining words are optional and understood either way — `100 cm to inches` and `100 cm in inches` both work, and so does `5 in cm`, where "in" is inches. Name a single unit, as in `2 kg`, and the list converts it into everything else first, then everything else into it.

Units answer to their symbol as readily as to their name, and every row tells you what that symbol is by putting it in brackets: "100 centimeters (cm) = 39.3701 inches (in)", "10 miles per hour (mph) = 16.0934 kilometers per hour (km/h)". So you learn what to type by arrowing through the list rather than by reading this page. A symbol with a slash works typed either way, `km/h` or `kmh`. The brackets are left off where the name already says it — "1 psi", "42 men's EU shoe size" — since repeating it would only be read out twice.

Longer words match in the middle too, so `gallon` reaches both the US and the imperial one, while a one- or two-letter symbol only matches where a word begins: typing `l` finds liters and pounds (through "lb") without dragging in every calorie and kelvin that happens to contain an l.

A comma is a decimal point (`1,5 kg lb`), the number can be negative (`-40 c f`, which is the one temperature both scales agree on), and the space after it is optional (`100ft cm`).

What is in there: length, mass, temperature, volume (metric, US and imperial, down to teaspoons and cups), area, speed, pressure, energy, power, data — both the gigabyte a disk is sold by and the gibibyte your operating system reports it as — time, angles, torque, and fuel economy, the one that runs backwards, where more miles per gallon is fewer liters per 100 km. A month is the average Gregorian one and a year is 365.2425 days, so "how many hours in a month" has an answer too.

Shoe sizes are in there as well, for men and for women, between EU, UK, US, Japan, China, Korea, Mexico, Brazil, Russia, Australia and India. `42 eu us shoe men` reads across the chart and gives "42 men's EU shoe size = 8.5 men's US shoe size"; sizes that fall between two printed rows are interpolated, so half sizes have an answer. These come from published conversion tables and are as approximate as those tables are — several countries genuinely sell in another country's sizes (Australia and India in UK sizes, China and Korea in Mondopoint millimeters), which is why those rows agree.

Every conversion is a formula compiled into the app, so the mode needs no network and gives the same answer forever. That is also why there are no currencies: an exchange rate is news rather than arithmetic, and `+` mode already fetches the ones worth having.

Names and search words follow the app language, so in Spanish you type `100 pies cm` or `70 kg libras`. The list shows the best 300 rows at a time — with only a number typed those are the everyday conversions first — so add a word if what you want is not among them yet.

## Encrypted vault

Press `*` (asterisk) in the input field for the vault: passwords, recovery codes, licence keys and anything else that should not be sitting in a snippet. It works like snippets mode — type, arrow to the entry, press Enter and it is on the clipboard — except that nothing is readable until you have given it the master password, and nothing is ever written to disk in the clear.

The first time you press `*` it asks you to choose a master password. That password is not stored anywhere, cannot be recovered and cannot be reset: if you lose it, the vault is lost with it. Everything lives in a `vault` folder next to the app, alongside `snippets` and the rest, so it travels with a portable install — but back the folder up as a whole, because `vault.meta` and the entries are useless without each other.

Add, Edit and Delete work the way they do everywhere else in the app. Each entry has a name, an optional shortcut (an exact shortcut match jumps straight to it, as in the other modes) and the secret itself, which can run to several lines for a recovery-code block or a key. Deleting asks first, since there is no undo and no second copy.

Once open, the vault relocks by itself after five idle minutes and the key is wiped from memory — not merely ignored — by a background timer, so walking away from the machine closes it. Set the timeout to 0 in Settings and it will ask for the master password on every single copy. "Lock the vault now" and "Change the master password" sit at the bottom of the list; changing the password is instant, because the entries are not encrypted with the password itself (see below).

### On two computers

The vault can live in a folder that a sync tool keeps the same on two computers. Three things to know:

- **Let the first sync finish before you press `*` on the second computer.** With no `vault.meta` there yet, Launchtype offers to set up a new vault, and says to cancel if you already have one elsewhere. A new vault has a key of its own, and if its `vault.meta` syncs back over the original, nothing opens the old entries any more. A `vault.meta` that is already in the folder is never written over when setting up.
- **If you change the same entry on both computers before they sync**, most tools keep both versions. The second one is listed as "name (conflict copy)". Delete the version you do not want, and the one that is left becomes the entry.
- **Files that do not open are counted**, when you unlock and in a row at the end of the list. Usually they are still on their way: lock the vault and unlock it again once the sync has finished. A list that is already open does not notice files that arrive later, either.

### Files and folders

The vault can also keep documents next to the passwords: scanned IDs, a printer manual, a folder of tax returns. Press Add and choose "A file" or "A folder" under "This entry holds" (the secret field is then switched off), type a name and an optional shortcut, and press OK. You are then asked which file or folder. If you leave the name empty, the entry takes the file's own name. A copy is encrypted in; the original is left where it was, so delete it yourself if it should not stay on disk unencrypted. A folder is stored with everything inside it, including empty subfolders; links inside it are not followed. Each file or folder can be up to 200 MB.

These entries show in the list as "name, file" or "name, folder". Enter on one never opens it. It asks where to save a copy:

- for a file, a Save dialog with the original file name filled in (it asks before replacing an existing file);
- for a folder, a folder picker. The folder is recreated inside the one you picked, under its original name, or "name (2)" if that is taken: an existing folder is never merged into or overwritten.

Nothing is decrypted into a temporary folder or opened by another program, so the only unencrypted copy is the one you chose to make. Edit changes the name and shortcut, and Delete removes the contents along with the entry.

Older versions of Launchtype do not know about these entries. They leave them out of the list and keep working with the rest of the vault.

### Importing from Bitwarden

"Import a Bitwarden export file" at the bottom of the list reads a file made by Bitwarden's "Export vault": the `.json` export, the `.csv` export, or a password-protected `.json` export (you are asked for the export password; both PBKDF2 and Argon2id are supported). An "account restricted" export can only be opened by Bitwarden itself, and the `.zip` export with attachments is not read either; for those, export again.

Each thing worth copying becomes an entry of its own, named after the item:

- a login's password as "GitHub (you)", and its authenticator seed as "GitHub (you) (code)", which copies the current code rather than the seed, Steam Guard codes included;
- a card's number, security code, expiry and cardholder;
- each filled-in identity field, with the address as one entry;
- a secure note's text, an SSH key's private and public halves, and any item's notes and text or hidden custom fields.

Nothing already in the vault is changed: an entry whose name is taken is skipped, so importing the same file twice adds nothing. You are told what was found before anything is written. An unencrypted export is your whole password list in the clear, so delete the file once the import is done.

### Copying, and the clipboard

Handing a password over means putting it on the clipboard, and that is a genuinely exposed place to leave one. Three things happen around each copy:

- **It never reaches clipboard history.** The history poller is told to refuse that exact value before the clipboard is written, so `?` mode never lists it and it never lands in `clipboard_history.json`. Without this, every password you looked up would end up in a plain JSON file next to the app.
- **It is marked as a secret.** That keeps it out of Windows' own clipboard history (Win+V) and synced clipboard, and tells other clipboard managers to leave it alone. `?` mode follows the same mark, so passwords copied from a password manager that sets it are not recorded either.
- **It comes back off the clipboard.** Thirty seconds later (configurable in Settings, 0 to switch it off), or when you exit Launchtype if that comes first, the clipboard is cleared — but only if the secret is still what is on it, so anything you copied in the meantime is left alone.

### How it is encrypted

Worth stating plainly, since "encrypted" on its own means very little:

- The master password is stretched with **Argon2id** at 256 MiB and four passes — about half a second per unlock on a normal machine, and the reason guessing it is expensive on the hardware someone would bring to the job. Each vault records the cost it was made with, so raising it later does not orphan an existing vault.
- That gives a master key which does nothing but unwrap a random 32-byte **vault key**; the entries are sealed with that one. This is why changing the master password rewrites one small file instead of re-encrypting everything. It also means the old password still opens an old copy of the vault, such as a backup or a version kept by a sync service: if somebody may know it, delete those copies and change the passwords stored in the vault.
- Each entry is a separate file sealed with **AES-256-GCM** under a fresh random nonce, so tampering with one is detected rather than trusted.
- **Entry names are inside the ciphertext too.** Files are named after a random uuid, not after the entry, because a folder listing full of `amazon.enc` and `work-vpn.enc` gives away most of what a password list is worth. Someone who gets the folder learns how many entries there are, roughly how long each one is and when it last changed — nothing else. The uuid is authenticated alongside the contents, so entry files cannot be swapped around either.
- **The dates are real.** Each file's modified date is when that entry was last changed, and nothing else in Launchtype touches it: unlocking the vault or copying a secret leaves every modified date alone. Sync tools depend on that to carry the vault between two computers. It does mean someone who gets the folder can see when each entry last changed, though not which entry it is.
- Decrypted text exists only in memory, in buffers that wipe themselves when dropped, and only one secret is decrypted at a time — unlocking reads the names, not the secrets.
- A file or folder goes in a `<uuid>.blob` file next to its entry, sealed with AES-256-GCM in 64 KiB chunks under a random key made for that file alone. That key is stored only inside the entry's own encrypted payload, so a blob opens only through its entry. Each chunk's nonce carries its position and whether it is the last one, so reordering, swapping or cutting off chunks is detected. A folder is zipped straight into the encryption; the zip is never on disk unencrypted. Someone with the vault folder learns roughly how big each document is, but not its name or type.

## Audio device modes

Press `{` (open brace) to list the devices that can record, or `}` (close brace) for the ones that can play: speakers, headphones, AirPods, USB interfaces, virtual devices. The one the system uses right now is marked "current". Type to narrow the list by name, and press Enter on a device to make it the system default. The window stays open and says what it switched to, so you can switch the other direction straight after.

In `}` mode every output plays a short beep (a tenth of a second of A440) the moment it is selected, whether you got there by arrowing or by typing. The beep goes through that device only and leaves the default alone, so you can find out which of three similarly named headsets is the one on your head before committing to it.

On Windows the switch covers all three roles the Sound control panel sets (console, multimedia and communications), so calls follow it too.

## Does it work?

Press `"` (double quote: Shift+2 on a Spanish keyboard, Shift+' on a US one), paste a link, an email address or a file path into the input field, and press Enter. The window stays up and the answer is announced when it arrives, over the match sound if it works and the error sound if it does not. Anything that cannot be confirmed counts as not working, and so does anything that cannot be checked at all, such as text that is none of the three; that stays in the field to be corrected.

Answers also go at the top of the list, until Launchtype closes. Enter with the field empty checks the selected row again.

- **Links** are requested the way a browser would, following redirects, and only the headers are read, so a link to a large file downloads nothing. The address can be written without `https://`. A link that ends up somewhere else says where: a private document that sends you to a login page still "works", but you will hear about it. Sites often turn automated requests away, so a 403 or a 429 is reported as "could not confirm" rather than as broken. A site that shows a "not found" page with a success status cannot be told from a working one.
- **Email addresses** are checked as far as can be done: whether the domain exists and has a mail server, which catches `oscar@gmial.con` but not a typo before the `@`. There is no reliable way to ask whether a mailbox exists. The question goes to Cloudflare's public DNS over HTTPS, and only the domain is sent.
- **File paths** must be full paths on this computer; quotes and `file://` are fine. Network shares (`\\host\share`) are refused without being touched: asking Windows about one logs in to that machine with your account, and pasted text can come from anywhere.

To go back to commands mode, press the period key (.).

## Run as administrator

When adding or editing a command you can tick the "Run as administrator" checkbox. The command will be launched with elevated privileges (a UAC prompt will appear on launch).

## Copying command arguments

Select a command in the list and press `Alt+O` (or use the Copy Args button) to copy that command's arguments to the clipboard. Useful for commands that store URLs or long argument strings you want to grab quickly.

## Mode Switching Summary

The app has several modes, each accessed by typing a special character in the input field:

| Character | Mode | Description |
|-----------|------|-------------|
| (default) | Commands | Launch saved commands and applications |
| `>` | Commands files | Switch to another commands file |
| `-` | Snippets | Copy text snippets to clipboard |
| `?` | Clipboard | Access clipboard history |
| `,` | Steam | Launch installed Steam games |
| `;` | Steam not installed | Install the games your Steam account owns that are not installed |
| `)` | Uninstall Steam games | Uninstall installed Steam games, largest first |
| `@` | Applications | Launch any program installed on this machine |
| `(` | Uninstall apps | Uninstall installed programs, largest first, or by name, install date or publisher |
| `<` | Task manager | End running programs, every instance at once, sorted by memory, CPU, name or instances |
| `&` | Chrome profiles | Choose the profile commands open Chrome in |
| `'` | Screenshots | Capture, describe or crop a window or the full screen |
| `[` | Timers | Count down for X minutes (one-shot or repeating), or sound every so often as a stopwatch |
| `]` | Alarms | Fire at a time of day (24-hour) |
| `#` | Notebrook | Post a quick note to your Notebrook |
| `%` | Google Calendar | The next 30 days of your calendar, and adding events at 8:00 |
| `+` | Realtime data | Speak live prices, weather, news headlines and computer temperatures |
| `!` | Stats | Most and least used commands |
| `$` | SSH | Run commands on a remote server and read the output |
| `:` | Emoji | Find an emoji by its description and copy it |
| `=` | Unit conversion | Convert a typed number between units, shoe sizes included |
| `*` | Encrypted vault | Passwords and other secrets, encrypted behind a master password |
| `_` | Substitution variables | The `{{name}}` variables you write for yourself, used by snippets and commands alike |
| `/` | Paths | Act on the files on the clipboard: convert, transcribe, ask Claude, open |
| `{` | Audio inputs | Make a microphone or other input the system default |
| `}` | Audio outputs | Make a speaker or headset the system default, hearing each one first |
| `"` | Does it work? | Check whether a link, an email address or a file path works |
| `.` | (any mode) | Return to Commands mode |

## Audio Feedback

The app provides audio cues for various actions:

- Startup sound when the app launches
- Show/hide sounds when toggling the window
- Match sound when an exact shortcut is found
- Type sound when search results update
- Ask sound when a command or a snippet starts asking for a parameter, alongside the spoken "Query parameter 1"
- Query typing sound on every keystroke while you answer it, in place of the match/type sounds — the input field is taking an answer, not searching
- Run sound when executing a command or launching a game
- Copy sound when copying a snippet or clipboard item

Sounds can be turned off via the Settings dialog or by launching the app with `-q`.

## Accessibility

This application is designed with accessibility in mind, particularly for screen reader users:

- All UI changes are announced through your screen reader (via the Prism speech library, which talks to NVDA, JAWS and VoiceOver)
- First search result is automatically spoken
- Fully keyboard-driven interface (no mouse required)
- Audio feedback for all interactions

## Known issues

The visual appearance of the app might not be up to standards. I'm blind and cannot debug the interface.
Workaround: Open a PR and help me make it better ;)

## TODO

 1. Make the global hotkey configurable.
 2. Ship signed, notarized builds for macOS.
 3. More languages beyond English and Spanish.
