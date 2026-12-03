<p align="center">
  <img src="docs/readme/hero.svg" width="960" alt="DTXManiaST: play DTX drum charts and practice the parts you miss. An unofficial, fan-made practice app, drums only. Made for electronic drums. Windows first, macOS and Linux too.">
</p>

<p align="center">
  <a href="https://github.com/check5004/DTXManiaST/releases/latest/download/DTXManiaST-Setup.exe"><img src="docs/readme/download.svg" width="384" alt="Download for Windows (free)"></a>
</p>

<p align="center">
  <b>English</b> · <a href="README.ja.md">日本語</a>
</p>

<p align="center">
  A free, drums-only game and practice app for <b>DTX charts</b>, the song format of DTXMania.<br>
  Windows (64-bit). macOS (Apple silicon) and Linux (x86_64) builds are on the <a href="https://github.com/check5004/DTXManiaST/releases/latest">releases page</a>, but so far they have only been checked by automated tests, not on a real Mac or Linux PC.<br>
  <b>Beta:</b> it's a beta until version 1.0, so things may still change. Bug reports and feedback are welcome in <a href="https://github.com/check5004/DTXManiaST/issues">issues</a>.<br>
  <sub>In English and Japanese. Formerly called DTXmaniaNXT.</sub>
</p>

<p align="center">
  <img src="docs/readme/shots/play.gif" width="800" alt="Gameplay: notes fall down ten coloured lanes onto the judgement line, PERFECT and GREAT pop up as they are hit, the combo counts up and the score and gauge fill on the left.">
  <br>
  <sub>Playing “Neon Skyline” on MASTER. The songs in these pictures are demo songs made for this README (see <a href="#about-the-pictures">About the pictures</a>).</sub>
</p>

## About this project

DTXManiaST is an unofficial side project made by a DTXMania fan. It only does drums, and it's built around practice: finding the bars you keep missing and working on them.

It exists thanks to more than twenty years of work by the DTXMania community: DTXMania by FROM (where the DTX format began), DTXManiaNX by limyz and fisyher, and DTXManiaNX v2.0 by BocuD, whose screen layout this app follows. DTXManiaST isn't affiliated with them, and it isn't meant to replace their games. DTXManiaNX does a lot that this app doesn't, such as guitar and bass, custom skins and ASIO audio, so if that's what you're after, play DTXManiaNX. More in [Credits and rights](#credits-and-rights).

## What it does

<table>
<tr>
<td width="33%" valign="top">
<b>🥁 Plays your DTX songs</b><br>
Point it at your song folder, or drop the folder on the window. Got a new song as a zip? Drop the zip and it's added and selected. <code>set.def</code>, <code>box.def</code>, WAV / OGG / MP3 and old XA sounds all work.
</td>
<td width="33%" valign="top">
<b>🎛️ Made for electronic drums</b><br>
Plug in by USB-MIDI and play. Hi-hat openness, chokes, rim shots, cross-sticks and velocity are read. Splash, china and clap sounds in charts are handled too. The keyboard works too.
</td>
<td width="33%" valign="top">
<b>🎯 Judged on arrival</b><br>
Each hit is timestamped when it arrives and judged against where the music is playing.
</td>
</tr>
<tr>
<td valign="top">
<b>🔁 Practice mode</b><br>
Loop a few bars and climb 70 → 80 → 90 → 100 %. It shows the exact beat you keep missing.
</td>
<td valign="top">
<b>📈 Finds your weak spots</b><br>
Every note you play is recorded. The result screen shows your weak bars, weak phrases and timing habits.
</td>
<td valign="top">
<b>🖼️ Familiar screens</b><br>
The screen layout follows BocuD's DTXManiaNX v2.0, drawn with artwork and sounds made for this app. They're built in, so there's nothing else to install.
</td>
</tr>
<tr>
<td valign="top">
<b>🥢 Drills, no song needed</b><br>
118 short exercises with a click: timing, rudiments, accents, beats, fills, feet and more, each rated Easy, Normal or Hard. Most take under a minute. Today's Menu builds a 5, 10 or 15 minute session for you.
</td>
<td valign="top">
<b>🧭 Ten ways to practise a song</b><br>
Besides climbing the speed steps: part practice, watch then play, build up, song break, hidden notes, a weak spot tour, fills only, transitions, and a wait mode that holds the song until you hit the right pad.
</td>
<td valign="top">
<b>🎬 Replays and records</b><br>
Watch any past play again, from the result screen or the score ranking on song select. Your practice time and progress for each song are a press away.
</td>
</tr>
</table>

## Get started

<p align="center"><img src="docs/readme/steps.svg" width="960" alt="1. Install: run DTXManiaST-Setup.exe, no admin rights needed. 2. Add your songs: pick your DTX song folder or drop it on the window. 3. Plug in and play: connect your e-drum by USB-MIDI, it is found automatically."></p>

1. **Install.** Download [DTXManiaST-Setup.exe](https://github.com/check5004/DTXManiaST/releases/latest/download/DTXManiaST-Setup.exe) and run it. It installs for your Windows user only (no admin rights) and starts right away.
   The installer isn't code-signed yet, so Windows may say “Windows protected your PC”. Click **More info**, then **Run anyway**.
2. **Add your songs.** On the title screen choose **Config** and add your song folder, or simply drop the folder onto the window. Any folder with DTX charts works. If you also play DTXManiaNX, you can add its `Songs` folder and play the same songs in both. Later, drop a downloaded zip or a song folder onto the window to copy it into your song folder.
3. **Plug in and play.** Connect your electronic drum kit by USB-MIDI before starting. It is found automatically. No kit? Use the keyboard.

<details>
<summary><b>Controls</b></summary>

| | Keyboard | Drum pads |
| --- | --- | --- |
| Move | <kbd>↑</kbd> <kbd>↓</kbd> | HT / LT |
| Choose | <kbd>Enter</kbd> | CY |
| Back | <kbd>Esc</kbd> | LC |
| Difficulty (song select) | <kbd>Tab</kbd> | HH twice |
| Sort (song select) | <kbd>←</kbd> <kbd>→</kbd> | SD / FT |
| Quick settings (song select) | <kbd>F2</kbd> | RD |
| Pause (while playing) | <kbd>Esc</kbd> or <kbd>Space</kbd> | |
| Quit the song (while playing) | <kbd>Esc</kbd> twice | |
| Back out of a song you started by mistake | <kbd>Esc</kbd> twice | LC twice before the first note |

The game is built for people who keep tapping their kit between songs:

- The foot pedals (BD, LP) never control menus.
- Right after the screen changes, pads do nothing for a moment. If you keep hitting, they wait until you stop.
- Things that are a hassle to undo need the same pad twice in a row, then a confirmation (CY for yes, LC for no). On the result screen that is SD (play again), RD (practice), HH (replay) and FT (offset). The drill menu's HH and RD and the replay's RD work the same way. Keyboard shortcuts work right away.
- Mashing <kbd>Esc</kbd> goes back one screen at a time and stops there, so it never quits the game.

Playing on the keyboard: <kbd>A</kbd> <kbd>S</kbd> <kbd>Z</kbd> <kbd>D</kbd> <kbd>G</kbd> <kbd>F</kbd> <kbd>H</kbd> <kbd>J</kbd> <kbd>K</kbd> <kbd>L</kbd> are LC, HH, LP, SD, HT, BD, LT, FT, CY and RD, and <kbd>Q</kbd> is the open hi-hat. While playing, <kbd>↑</kbd> <kbd>↓</kbd> change the scroll speed, <kbd>R</kbd> restarts and <kbd>←</kbd> <kbd>→</kbd> skip back and forward. <kbd>F11</kbd> or <kbd>Alt</kbd>+<kbd>Enter</kbd> toggles full screen, <kbd>F9</kbd> shows the frame rate and latency, and <kbd>F12</kbd> saves a screenshot.
</details>

## Play

<p align="center">
  <img src="docs/readme/shots/select.gif" width="720" alt="Song select: the song list scrolls smoothly, each song with a lamp in the colour of the cleared difficulty, and the panel under the jacket shows the rank and achievement for each difficulty.">
</p>

Song select follows the DTXManiaNX v2.0 layout: browse your folders and BOXes, sort by title, artist, level or skill, and see your lamp, rank and best achievement for every difficulty.
If you played these songs in DTXManiaNX, the best results in its `score.ini` files are read once, so your lamps and ranks show up here too.
The top-left of song select shows your five best scores for the chart. Plays marked ▶ can be watched again: click one, or press <kbd>V</kbd> and choose it with the arrow keys. On the result screen, hit HH twice and confirm with CY (or press <kbd>V</kbd>) to watch the play you just finished. Each hit is drawn as a line that reaches the judgement line when you hit it, blue if you were early and red if late, like the timing numbers while you play. Pause a replay to see those bars as notes with your timing, and practise them from there.
Quick Settings (<kbd>F2</kbd> or RD) also has the metronome, and **This Song's Records**: your practice time over the last four weeks, and your best and how far you've come on each song.

<table>
<tr>
<td width="50%" valign="top">
<img src="docs/readme/shots/result.jpg" alt="Result screen: rank S and STAGE CLEARED, the judgement counts, achievement and skill, a timing panel with a histogram of early and late hits and a suggested offset, and a Weak Measures panel.">
<br><sub>The result screen, with your timing and a suggested offset.</sub>
</td>
<td width="50%" valign="top">
<img src="docs/readme/shots/result-analysis.jpg" alt="Second page of the result: a bar of all measures coloured from green to red by how often they were missed, and the weakest phrases with a Practice button each.">
<br><sub>Page 2: your weak bars and phrases, one press away from practice.</sub>
</td>
</tr>
</table>

## Practice the parts you miss

<p align="center"><img src="docs/readme/practice.svg" width="960" alt="Climb the steps to clear: four laps per step at 70, 80, 90 and 100 percent. A map of the section marks beats missed once in yellow and twice in red. Missing the same beat twice means try that step again, and two tries again in a row drop one step."></p>

Press <kbd>P</kbd> on song select or the result screen to open the practice menu (on drums: RD twice and then CY on the result screen, or RD then CY on song select). It lists your weak spots from past plays. Each one comes with a picture of its notes, and the notes you often miss are marked, so you can see which phrase it is, not just a bar number. The selected spot also plays on a loop so you can hear it, starting a bar early with the same count-in as practice. Pick one, or choose your own bars, and start. The section loops with a count-in and a metronome, from a slower speed up to your target. When you finish, you are back in the practice menu with the next weak spot selected.

- **One step is 4 laps.** If you don't miss the same beat twice, you move up to the next speed without stopping.
- **Same beat missed twice?** You try that step again. Two tries in a row and it steps down 10 %.
- **Clear the top step** and the section is marked as cleared. When you later play the whole song and that part is no longer weak, the result says so.
- Slowing down keeps the pitch of the music. Timing windows stay in real milliseconds, so slow laps are not easier to judge.
- **Other modes.** Change the **Mode** row in the practice menu to play only your part, alternate with a demo, build the section up bar by bar, let the music drop out for two bars at a time, hide some notes (the hidden part is shown as a dark band with a ?, and the notes come back after two missed bars), tour several weak spots or fills, or use Wait Mode, where the song waits for the right pad.

<table>
<tr>
<td width="50%" valign="top">
<img src="docs/readme/shots/practice-menu.jpg" alt="Practice menu: a bar of all measures, the list of weak spots with a small picture of the notes for each, and a large picture of the selected spot where often-missed notes are marked with how many times they were missed. Below it, the speed steps 70, 80, 90 and 100%.">
<br><sub>The practice menu: your weak spots, drawn as notes.</sub>
</td>
<td width="50%" valign="top">
<img src="docs/readme/shots/practice-step.gif" alt="Practice: a lap ends with no misses, the banner says OK! Next: 80%, and the step ladder on the right moves up.">
<br><sub>No misses, so it moves up to the next speed.</sub>
</td>
</tr>
<tr>
<td valign="top">
<img src="docs/readme/shots/practice-clear.gif" alt="Practice: the last lap at 100% ends and CLEAR! appears over the lanes.">
<br><sub>The top step cleared.</sub>
</td>
<td valign="top">
<img src="docs/readme/shots/practice-result.jpg" alt="Practice result: the ladder from 70% to 100% all cleared, practice time, laps played and laps with no misses, and the notes of the section with any missed ones marked.">
<br><sub>What you practised and where you missed. Next, back to the practice menu.</sub>
</td>
</tr>
</table>

**Drills** on the title screen are short exercises that don't need a song: 118 of them in ten groups, from single strokes and paradiddles to shuffles, odd meters and gap clicks that test your inner clock. Each group lists its drills from Easy (★☆☆) to Hard (★★★), and every drill says in one line what it's for. Each run counts you in, gets faster step by step and ends on its own, then shows your timing for each hand. On drums with velocity, accent drills also show whether your accents stood out, compared with your own normal strokes (it never fails you for it). Your best is shown as the fastest tempo you got through without a miss. Pick a mode (Speed Up, Limit Test, Endurance, Eyes Off, Call and Response) or let **Today's Menu** choose a 5, 10 or 15 minute set. If you're new, it starts you on Easy drills and brings in harder ones as you clear them.

<p align="center"><img src="docs/readme/shots/drills.jpg" width="800" alt="Drills: ten groups on the left, the drills of the Rudiments group in the middle, each with one to three stars, and on the right the Paradiddle pattern with R and L for each hand and accent marks, the mode and lead hand to choose, the tempo steps from 70 to 100 BPM and a Start button."><br><sub>Drills: pick a group, then a drill. The stars show how hard it is.</sub></p>

## How timing is judged

<p align="center"><img src="docs/readme/timing.svg" width="960" alt="Judged by when the hit arrives: each MIDI hit gets a timestamp on arrival and is compared with the audio playback position."></p>

Your drum hits are timestamped the moment they arrive and compared with where the song actually is in the audio, so the window size and frame rate don't change your judgements.

<p align="center"><img src="docs/readme/hit-error.svg" width="960" alt="A hit error bar: early on the left, late on the right, coloured bands for the judgement windows, a tick for each hit and a marker for the average of the last 20 hits."></p>

- **Hit error bar.** While you play, a small bar under the score shows each hit as early or late. It never covers the lanes.
- **Offsets.** One offset for your whole setup (for audio and MIDI latency), plus one per song for charts whose music is a little off.
- **Suggested offset.** The result screen works out an offset from your recent plays. Hit FT twice and confirm with CY (or press <kbd>O</kbd>) to use it.

## Made for electronic drums

<p align="center"><img src="docs/readme/devices.svg" width="960" alt="Every drum kit keeps its own settings: an e-drum module with the Roland preset on channel 10, a pad controller with custom notes, and the keyboard, all feeding the same ten lanes."></p>

- Each MIDI device keeps its own settings: on or off, model, channel, minimum velocity and pad mapping. Models are mapped from the makers' official documents; ones not yet tested on a real kit are marked BETA ([supported models](docs/drum-models.md)). If you own one, **Check by Hitting** walks you through each pad, rim, edge and hi-hat position and shows whether the notes match.
- **Map pads by hitting them.** The app names each lane in turn and you hit the pad for it.
- Hi-hat openness (CC4), cymbal chokes and the snare's head, rim and cross-stick are read.
- **Rim shots and cross-sticks.** DTX has no rim lane, so the game looks at the names of the chart's snare sounds (and, if the name doesn't say, at the sound itself). Cross-sticks get a stick drawn across the note, rim shots get marks on both ends, and a small label tells you when you hit the head or the other kind instead. It never changes your judgement. If your kit has no cross-stick, turn on **Rim OK on Cross Sticks**.
- **Splash, china, cowbell, clap and more.** Charts often put these on a regular lane, so the game spots them by their sound names. Splash, china and cowbell are yours to play, on the pad of their lane or one you assign (an extra cymbal works well for splash and china). Claps, tambourines and shakers play by themselves. When a song has them, the loading screen lists what it found and lets you choose for each. Turn on **Don't Ask Next Time** to skip the question.
- Left bass drum for twin pedals, with four ways to show it.
- **Roland V71, V51 and V31:** choose a drum kit for each song in Quick Settings. The module switches to it while the song loads and goes back when you return to song select. Choosing a kit plays a short beat on the module so you can hear it.
- A volume mixer for the whole game, the music, your hit sounds, the metronome and sound effects.

<p align="center"><img src="docs/readme/shots/special-sounds.jpg" width="720" alt="Loading screen of a song with special sounds: a panel lists Splash (8 in LC, Play), Cowbell (12 in RD, Play) and Clap (6 in SD, Auto), a Don't Ask Next Time switch and a Start with These Settings button."><br><sub>Before a song with splash, cowbell or clap sounds, choose which ones you play.</sub></p>

## Updates

<p align="center"><img src="docs/readme/update.svg" width="960" alt="Updating: 1. a New version row appears under the title menu. 2. it downloads while you play, with a percentage in the corner. 3. choose Restart to switch versions. 4. done, settings and records are kept."></p>

When a new version is out, a row appears under the title menu (Windows, installed with the Setup.exe). Choose it, keep playing while it downloads, then restart to switch. Your settings and play records stay where they are.

By default you're only told about bigger updates (like 0.15 → 0.16), and you always get the newest release. Turn on **Include Small Updates** in Settings > General to hear about small fixes (like 0.15.3 → 0.15.4) too, or use **Check for Updates** there any time.

## FAQ

<details>
<summary><b>Do I need DTXManiaNX or DTXMania installed?</b></summary>

No. Everything the app needs, including the screens and sounds, comes in the installer. Just bring your songs. If you also play DTXManiaNX, the two can be installed side by side: DTXManiaST never changes DTXManiaNX's settings or scores.
</details>

<details>
<summary><b>Can I use the songs and scores I have in DTXManiaNX?</b></summary>

Yes. Add the same song folder (or the DTXManiaNX folder itself). Best results from DTXManiaNX's `score.ini` files are read once when the songs are scanned: achievement, score and the progress bar, so your lamps, ranks and skill show up here too. They don't include per-note results, so weak-spot analysis starts from your plays in DTXManiaST.

So you don't have to set things up twice, Config → General → **Import from Other DTXMania** can copy settings from DTXManiaNX, DTXManiaXG or DTXMania (pick its folder, `.exe` or shortcut). You choose what to copy, such as pad and MIDI mappings, song folders and scroll speed, and you can undo it.
</details>

<details>
<summary><b>Guitar and bass?</b></summary>

No. DTXManiaST is drums only. For guitar and bass, play DTXManiaNX.
</details>

<details>
<summary><b>Does it support ASIO or exclusive mode?</b></summary>

Not yet. On Windows, sound goes through WASAPI shared mode, so it may reach you a little later than with ASIO. You can line up the music and your hits with the offsets in Config → Timing.
</details>

<details>
<summary><b>Can I switch the game to Japanese?</b></summary>

Yes. The game starts in English. Change it under Config → General → Language (言語).
</details>

<details>
<summary><b>macOS and Linux?</b></summary>

These builds have only been checked by automated tests so far; nobody has played them on a real Mac or Linux PC yet. If you try one, please tell us how it went in an [issue](https://github.com/check5004/DTXManiaST/issues).

Download the `.tar.gz` for your system from the [releases page](https://github.com/check5004/DTXManiaST/releases/latest) and extract it. On macOS, run `xattr -d com.apple.quarantine dtxmaniast` in the extracted folder before the first start, because the app isn't signed. Linux needs ALSA (`libasound2`). Automatic updates are Windows only.
</details>

<details>
<summary><b>Do chart videos (#AVI) play?</b></summary>

On Windows, yes. They play behind the lanes, read by Windows' own Media Foundation (MP4 H.264, AVI Xvid and DivX). macOS and Linux don't play them yet.
</details>

<details>
<summary><b>Where are my settings and records?</b></summary>

In `%APPDATA%\DTXManiaST` on Windows (`config.toml` for settings, `records.sqlite` for every note you played, and `dtxmaniast.log`). Updating or reinstalling keeps them. If you used the app back when it was called DTXmaniaNXT, your `%APPDATA%\DTXmaniaNXT` folder is renamed to `DTXManiaST` the first time you start it, with everything inside. Uninstall from Windows Settings → Apps; your settings and records are left in place.
</details>

<details>
<summary><b>How do I make my own charts?</b></summary>

Use [DTX Web Editor](https://github.com/check5004/dtx-mania-web-editor), a free drum chart editor that runs in your browser (by the same author). You can open it from Config → Songs → Open Chart Editor. It saves DTX song folders you can play here and in DTXMania; choose Rescan Songs to see your edits in the list.
</details>

<details>
<summary><b>Something is wrong.</b></summary>

Please open an [issue](https://github.com/check5004/DTXManiaST/issues). Attaching `dtxmaniast.log` from the folder above helps a lot.
</details>

**The full guide** (every setting, practice rules and the files the app writes) is in Japanese: [docs/guide.ja.md](docs/guide.ja.md).

## Credits and rights

DTXManiaST is an **unofficial fan project**. It would not exist without more than twenty years of work by the DTXMania community. Thank you to everyone who has made and kept DTXMania and its forks going.

DTXManiaST is not affiliated with or endorsed by the developers of DTXMania or DTXManiaNX. Please send questions and bug reports about DTXManiaST to this repository's [issues](https://github.com/check5004/DTXManiaST/issues), not to them.

<p align="center"><img src="docs/readme/lineage.svg" width="960" alt="The DTXMania family: DTXMania (FROM, DTXMania Group, since 2000), then DTXManiaXG verK (kairera0467), DTXManiaNX (limyz, fisyher) and DTXManiaNX v2.0 (BocuD), each forked from the one before. DTXManiaST is an unofficial side project outside this line. Its code is new; it follows the v2.0 screen layout, and its skin started from the v2.0 images and sounds and is now all its own artwork."></p>

### The DTXMania family

| Project | By | Notes |
| --- | --- | --- |
| [DTXMania](https://dtxmania.net/) | FROM | The original DTXMania and the DTX format, since 2000. Still developed today (DTXMania 4). The site reads “© 2000 FROM / Kenji yamazaki”, and DTXMania's license names “Copyright (C) 2000 2010 DTXMania Group”. |
| [DTXMania (OSDN)](https://osdn.net/projects/dtxmania) | yyagi | DTXMania as developed on OSDN, home of the [DTX data format wiki](https://osdn.net/projects/dtxmania/wiki/DTX%20data%20format). |
| [DTXManiaXG verK](https://osdn.net/projects/dtxmaniaxg-verk) | kairera0467 | The fork that DTXManiaNX started from. |
| [DTXManiaNX](https://github.com/limyz/DTXmaniaNX) | limyz / fisyher | This repository is a GitHub fork of it. |
| [DTXManiaNX v2.0](https://github.com/BocuD/DTXmaniaNX) | BocuD | DTXManiaST's screen layout follows this version, and its skin started from this version's skin (now replaced with our own artwork). |
| [DTXMania AL](http://senamih.com/dtxal) | Sena | Another DTXMania fork, listed with the others in the DTXManiaNX README. |

The names and the order above follow the DTXManiaNX READMEs and the projects' own pages. If something here is wrong, please tell us in an [issue](https://github.com/check5004/DTXManiaST/issues).

### What is in this repository

- **The code** (the `main` branch) is new code written in Rust for this project. It contains no code from DTXMania or DTXManiaNX, but much of how it behaves, from reading DTX files to judgement and the screen layout, follows those projects, which we studied as a reference. We owe them a great deal. The code is under the [MIT License](LICENSE).
- **The skin** (`assets/skin`, the images and sounds you see and hear) started as the DTXManiaNX v2.0 skin. So that we can license and ship everything in the app ourselves, every file has since been **replaced with artwork made for DTXManiaST**, in three steps. It keeps the v2.0 file names and layout, and it is built into the app. Details for every file: [assets/README.md](assets/README.md).

  | Step | What | Now |
  | --- | --- | --- |
  | 1 | Images that contained KONAMI's GITADORA artwork or logos (backgrounds, title logo, shutter, STAGE FAILED, ranks and more) | **Replaced** with artwork made for DTXManiaST (23 files). Unused ones were deleted. |
  | 2 | Sound effects and voices | **Replaced** with sounds made for DTXManiaST (25 files). Unused ones were deleted. |
  | 3 | All other images (lanes, notes, pads, judgement text, numbers, gauge, song bars, sort icons and more) | **Replaced** with artwork made for DTXManiaST (116 files). Unused ones were deleted. |

  - **Our artwork and sounds** are under [CC BY 4.0](https://creativecommons.org/licenses/by/4.0/); please credit “DTXManiaST”. **The voices are the exception** (see below).
    - Images, step 1: made with an image-generation AI (OpenAI GPT Image 2.6 Sunburst, through OpenRouter), then cropped, resized and lettered (with IPA Gothic and Inter). The prompts are in `tools/skin/prompts.json`; they don't name any existing game or product.
    - Images, step 3: mostly drawn by `tools/skin/build_stage3.py` from shapes and fonts (Rubik Spray Paint and Inter, both SIL Open Font License). The result lettering, the sort icons and the practice medal come from two more images made with the same AI.
    - Menu sounds: synthesized by `tools/skin/ui_sounds.py`.
    - Title music and the short jingles (stage clear, full combo, game start, loading and others): made with Google's music model Lyria 3 (through OpenRouter). The prompts don't name any existing song or artist. Lyria's output carries an inaudible SynthID watermark.
    - Voices (difficulty and sort names, and the voice over the jingles): **VOICEVOX:春日部つむぎ** (Kasukabe Tsumugi). They are under neither CC BY nor the MIT License; they follow the [VOICEVOX terms](https://voicevox.hiroshiba.jp/term/) and the [Kasukabe Tsumugi terms](https://tsumugi-official.studio.site/rule). They are only for use inside DTXManiaST, so please don't extract them for other works or redistribute them. The credit is also shown in the app under Config → General → Credits.
  - **Older releases** still contain files from the DTXManiaNX v2.0 skin (the `Runtime/System` folder of [BocuD/DTXmaniaNX](https://github.com/BocuD/DTXmaniaNX) at tag `V2.0.0-20260121-5`): the step 1 images up to 0.8.0, the sounds up to 0.9.1 and the step 3 images up to 0.10.0. So do older commits. Bundling them in DTXManiaST was our own decision, and the responsibility for that is ours. Those files are under neither the MIT License nor CC BY. Their rights stay with their original creators; there is no record of who made each image. The DTXManiaNX repositories have no license file, and DTXMania's own license (`Runtime/Licenses/dtxmania.txt`, MIT-style) covers the DTXMania software, not these files.
- **The app icon** is a remake of DTXManiaNX's `dtx.ico` (an icon handed down from DTXMania): redrawn with image generation on top of the original as an electronic drum kit, keeping its layout, with the “DTX” lettering changed to “ST”. Because it is based on that icon, it is not under the MIT License either.
- **The `master` branch** keeps the upstream C# DTXManiaNX code for reference only. Our license doesn't apply to it.

### Trademarks

GITADORA is a trademark of Konami Digital Entertainment Co., Ltd. The screen layout follows KONAMI's GITADORA series. Up to version 0.8.0, the bundled skin contained artwork and logos taken straight from GITADORA FUZZ-UP; step 1 replaced all of them. Up to version 0.10.0, other images we had carried over from the v2.0 skin were also in GITADORA's style; step 3 replaced them with our own. DTXManiaST is not affiliated with or endorsed by KONAMI, or by the developers of DTXMania or DTXManiaNX.

**If you hold rights to anything here and want it changed or removed, please open an [issue](https://github.com/check5004/DTXManiaST/issues). We will act on it promptly.**

### Other credits

- Voice: **VOICEVOX:春日部つむぎ** ([VOICEVOX](https://voicevox.hiroshiba.jp/)).
- XA sound decoding was written from the format description in [bjxa](https://github.com/dridi/bjxa)'s `bjxa(5)` manual. No code was copied.
- Built with [wgpu](https://wgpu.rs/), [egui](https://github.com/emilk/egui), [winit](https://github.com/rust-windowing/winit), [cpal](https://github.com/RustAudio/cpal), [midir](https://github.com/Boddlnagg/midir), [Symphonia](https://github.com/pdeljanov/Symphonia), [rusqlite](https://github.com/rusqlite/rusqlite), [timestretch](https://github.com/robmorgan/timestretch-rs), [Velopack](https://velopack.io/) and other open-source crates. Their licenses are listed in `THIRD-PARTY-LICENSES.html`, which comes with the app (in the install folder on Windows, in the archive on macOS and Linux) and is attached to every [release](https://github.com/check5004/DTXManiaST/releases).
- Sister project: [DTX Web Editor](https://github.com/check5004/dtx-mania-web-editor), the chart editor.

### About the pictures

The screenshots and clips come from the current development build, so details may differ slightly from the release you download. They show the current skin, which is all original artwork, with the English screens (the Japanese README shows the Japanese screens). All songs shown are demo songs made for these pictures, not real songs: “Neon Skyline” is the original demo song of DTX Web Editor, and the other titles are made-up names given to copies of it. The play records shown are made up as well.

## For developers

DTXManiaST is a Cargo workspace. Rust stable is all you need (on Linux, also `libasound2-dev`).

```sh
cargo run -p dtxmaniast                        # start at the title screen
cargo run -p dtxmaniast -- path/to/song.dtx    # play one chart right away
cargo fmt --all --check
cargo clippy --all-targets -- -D warnings
cargo test --all
```

Set `DTXMANIAST_AUTOPLAY=1` to have every note hit automatically while you check the screens.

| Path | What's in it |
| --- | --- |
| `crates/dtx` | DTX parser: text encoding, headers, chips, timing from BPM and measure length |
| `crates/engine` | Judging, audio and MIDI clocks, e-drum input normalisation, weak-spot analysis, practice loops |
| `crates/library` | Song folder scanning (`set.def`, `box.def`) and song select sorting |
| `crates/records` | Play records (SQLite) |
| `crates/nx` | Reading DTXManiaNX folders (`Config.ini`, `score.ini`) |
| `crates/video` | Chart videos (#AVI), via Media Foundation on Windows |
| `crates/i18n` | English and Japanese text for the screens |
| `crates/drum_module` | Talking to drum sound modules over MIDI (Roland V71/V51/V31 SysEx, the address map, restoring changed values) |
| `crates/app` | The app: winit + wgpu + egui, cpal, midir. Draws the skin at the same coordinates as DTXManiaNX v2.0 |
| `assets/skin` | The bundled skin, all our own artwork and sounds (see [Credits and rights](#credits-and-rights)) |
| `tools/skin` | Prompts and build scripts for the new skin artwork and sounds |
| `testdata/charts` | Test charts with hand-checked expected results |

- How judging works: hits are judged by MIDI arrival time and audio playback position, never by frame.
- DTX parsing follows upstream DTXMania behaviour and [DTX Web Editor](https://github.com/check5004/dtx-mania-web-editor)'s `src/dtx`. When it changes, add a chart and its expected result to `testdata/charts`.
- Releases: bump `version` in `Cargo.toml` on `main` and the Release workflow builds the installer, auto-update packages and the macOS / Linux archives. See [docs/releasing.md](docs/releasing.md) (Japanese).
- README pictures: the animated SVGs are generated by `python3 tools/readme/make_svgs.py` (standard library only, English and Japanese). `tools/readme/player.py` plays a chart like a person by sending keys, for recording clips.

Pull requests go to `main` of this repository (check5004/DTXManiaST), not to the upstream it was forked from.

## License

The code on the `main` branch is under the [MIT License](LICENSE). The skin in `assets/skin` (our artwork and sounds are CC BY 4.0 except the voices, which follow the VOICEVOX and Kasukabe Tsumugi terms), the app icon in `assets/icon` and the upstream code on the `master` branch are not covered by it (see [Credits and rights](#credits-and-rights)).
