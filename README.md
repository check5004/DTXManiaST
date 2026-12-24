<p align="center">
  <img src="docs/readme/hero.svg" width="960" alt="DTXManiaST: play DTX charts on your electronic drums and practice the parts you miss. An unofficial, fan-made app, drums only. Windows first, macOS and Linux too.">
</p>

<p align="center">
  <a href="https://github.com/check5004/DTXManiaST/releases/latest/download/DTXManiaST-Setup.exe"><img src="docs/readme/download.svg" width="384" alt="Download for Windows (free)"></a>
</p>

<p align="center">
  <b>English</b> · <a href="README.ja.md">日本語</a> · <a href="https://dtxmaniast.tates.app/">Website</a>
</p>

<p align="center">
  A free, drums-only game and practice app for <b>DTX charts</b>, the song format of DTXMania, for Windows (64-bit).<br>
  The macOS and Linux builds on the <a href="https://github.com/check5004/DTXManiaST/releases/latest">releases page</a> have only been checked by automated tests so far.<br>
  <sub>It's a beta until version 1.0, so things may still change. Feedback is welcome in <a href="https://github.com/check5004/DTXManiaST/issues">issues</a>. Formerly called DTXmaniaNXT.</sub>
</p>

<p align="center">
  <img src="docs/readme/shots/play.gif" width="800" alt="Gameplay: notes fall down ten coloured lanes onto the judgement line, PERFECT and GREAT pop up as they are hit, the combo counts up and the score and gauge fill on the left.">
  <br>
  <sub>Playing “Neon Skyline” on MASTER. The songs in these pictures are demo songs made for this README (see <a href="#about-the-pictures">About the pictures</a>).</sub>
</p>

## About this project

DTXManiaST is an unofficial side project made by a DTXMania fan. It only does drums, and it's built around two things: playing on electronic drums, and practice that finds the bars you keep missing.

It exists thanks to more than twenty years of work by the DTXMania community: DTXMania by FROM (where the DTX format began), DTXManiaNX by limyz and fisyher, and DTXManiaNX v2.0 by BocuD, whose screen layout this app follows. DTXManiaST isn't affiliated with them, and it isn't meant to replace their games. DTXManiaNX does a lot that this app doesn't, such as guitar and bass, custom skins and ASIO audio, so if that's what you're after, play DTXManiaNX. More in [Credits and rights](#credits-and-rights).

## What it does

<table>
<tr>
<th width="33%">🥁 Made for electronic drums</th>
<th width="33%">🔁 Practice the parts you miss</th>
<th width="33%">✏️ Make your own charts</th>
</tr>
<tr>
<td valign="top">
Plug in your kit by USB-MIDI and play.
<ul>
<li>Settings for each kit, with models from seven makers</li>
<li>Reads the hi-hat pedal, chokes, rim shots, cross-sticks and velocity</li>
<li>Every menu works from the pads</li>
<li>Hits are timed the moment they arrive</li>
</ul>
<a href="#made-for-electronic-drums">More about e-drums</a>
</td>
<td valign="top">
Every note you play is recorded.
<ul>
<li>Your weak bars and phrases after every song</li>
<li>Loop them from a slower speed up to 100 %</li>
<li>Eleven ways to practice a song</li>
<li>118 drills that need no song</li>
</ul>
<a href="#practice-the-parts-you-miss">More about practice</a>
</td>
<td valign="top">
With DTX Web Editor, a free chart editor in your browser by the same author.
<ul>
<li>Transcribe by ear, with loops and slow playback</li>
<li>Drum hits found in the original song for you</li>
<li>Saves a song folder you can play right away</li>
</ul>
<a href="#make-your-own-charts">More about the editor</a>
</td>
</tr>
</table>

## Get started

<p align="center"><img src="docs/readme/steps.svg" width="960" alt="1. Install: run DTXManiaST-Setup.exe, no admin rights needed. 2. Add your songs: pick your DTX song folder or drop it on the window. 3. Plug in and play: connect your e-drum by USB-MIDI, it is found automatically."></p>

1. **Install.** Download [DTXManiaST-Setup.exe](https://github.com/check5004/DTXManiaST/releases/latest/download/DTXManiaST-Setup.exe) and run it. It installs for your Windows user only (no admin rights) and starts right away.
   The installer isn't code-signed yet, so Windows may say “Windows protected your PC”. Click **More info**, then **Run anyway**.
   The first time you start the game, a short guide takes you through the language, your e-drums, your songs and the timing, one screen at a time. You can skip any step, and open the guide again from **Config** → **General** → **Getting Started Guide**.
2. **Add your songs.** Choose your song folder in the guide (or later in **Config** → **Songs**), or simply drop the folder onto the window. Any folder with DTX charts works. No songs yet? “Neon Skyline”, a demo song with four difficulties, comes with the game, so you can play right away. If you also play DTXManiaNX, you can add its `Songs` folder and play the same songs in both. Later, drop a downloaded zip or a song folder onto the window to copy it into your song folder.
3. **Plug in and play.** Connect your electronic drum kit by USB-MIDI and hit any pad when the guide asks. The game finds the kit and maps the pads for that model. No kit? Use the keyboard or a gamepad (beta).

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

The mouse works on every screen too. Click a row or a button, click ◀ ▶ to change a value, and use the wheel to scroll. To close a list or the quick settings, click outside.

Playing on the keyboard: <kbd>A</kbd> <kbd>S</kbd> <kbd>Z</kbd> <kbd>D</kbd> <kbd>G</kbd> <kbd>F</kbd> <kbd>H</kbd> <kbd>J</kbd> <kbd>K</kbd> <kbd>L</kbd> are LC, HH, LP, SD, HT, BD, LT, FT, CY and RD, and <kbd>Q</kbd> is the open hi-hat. While playing, <kbd>↑</kbd> <kbd>↓</kbd> change the scroll speed, <kbd>R</kbd> restarts and <kbd>←</kbd> <kbd>→</kbd> skip back and forward. <kbd>F11</kbd> or <kbd>Alt</kbd>+<kbd>Enter</kbd> toggles full screen, <kbd>F9</kbd> shows the frame rate and latency, and <kbd>F12</kbd> saves a screenshot. Mashing <kbd>Esc</kbd> goes back one screen at a time and stops there, so it never quits the game.

The full list, for every screen, is in the game: **Config** → **General** → **Controls**.
</details>

## Made for electronic drums

<p align="center"><img src="docs/readme/devices.svg" width="960" alt="Every drum kit keeps its own settings: an e-drum module with the Roland preset on channel 10, a pad controller with custom notes, and the keyboard, all feeding the same ten lanes."></p>

Plug in your kit by USB-MIDI before starting and it's found automatically. The settings are built around real kits, and you can run the whole game from your pads.

### Set it up for your kit

- **Settings for each kit.** Every MIDI device keeps its own settings: on or off, model, channel, minimum velocity, double trigger filter and pad mapping. A kit and a pad controller can stay plugged in together.
- **Models from Roland, YAMAHA, Alesis, EFNOTE, Millenium, Simmons and GEWA**, mapped from the makers' official documents ([supported models](docs/drum-models.md)). Models not yet tried on a real kit are marked BETA.
- **Check by Hitting** walks you through each pad, rim, edge and hi-hat position and shows whether the notes match. If you own a BETA model, **Send the Result** opens a short form with the result filled in (no sign-in needed). It helps take the mark off.
- **Assign by Hitting.** The game names each lane in turn and you hit the pad for it.
- **A drum kit for each song on Roland V71, V51 and V31.** Choose a kit in Quick Settings and the module switches to it while the song loads, then goes back when you return to song select. Choosing a kit plays a short beat on the module so you can hear it.
- **Left bass drum** for twin pedals, with four ways to show it, and a **mixer** for the whole game, the music, your hit sounds, the metronome and sound effects.

### Read the way you play

- **Hi-hat.** How far the pedal is pressed (CC4) is read. A half-open hit counts for both closed and open notes, closing the hi-hat cuts its ring, and the pedal on screen stays down while you hold it.
- **Cymbal chokes.** Grab a cymbal and its sound stops.
- **Rim shots and cross-sticks.** DTX has no rim lane, so the game looks at the names of the chart's snare sounds (and, if the name doesn't say, at the sound itself). Cross-sticks get a stick drawn across the note, rim shots get marks on both ends, and a small label tells you when you hit the other way. It never changes your judgement. If your kit has no cross-stick, turn on **Rim OK on Cross Sticks**.
- **Splash, china, cowbell, clap and more.** Charts often put these on a regular lane, so the game spots them by their sound names. Play splash, china and cowbell on their lane's pad or on a pad you assign (an extra cymbal works well). Claps, tambourines and shakers play by themselves. When a song has them, the loading screen lets you choose for each.
- **Stray hits.** If a hit lands far too early, like the soft hi-hat some modules send when you press the pedal, a hit closer to the note can still take it.
- **Velocity.** Accent drills show whether your accents stood out, compared with your own normal strokes.

<p align="center"><img src="docs/readme/shots/special-sounds.jpg" width="720" alt="Loading screen of a song with special sounds: a panel lists Splash (8 in LC, Play), Cowbell (12 in RD, Play) and Clap (6 in SD, Auto), a Don't Ask Again for This Song switch and a Start with These Settings button."><br><sub>Before a song with splash, cowbell or clap sounds, choose which ones you play.</sub></p>

### Run it from your kit

Every menu works from the pads: HT and LT move, CY chooses and LC goes back (all of them are under **Controls** above). The game is also made for people who keep tapping their kit between songs:

- The foot pedals (BD, LP) never control menus.
- Right after the screen changes, pads do nothing for a moment. If you keep hitting, they wait until you stop.
- Things that are a hassle to undo, like playing again or starting practice from the result screen, need the same pad twice in a row and then a confirmation (CY for yes, LC for no). Keyboard shortcuts work right away.

### Timing and latency

<p align="center"><img src="docs/readme/timing.svg" width="960" alt="Judged by when the hit arrives: each MIDI hit gets a timestamp on arrival and is compared with the audio playback position."></p>

Your drum hits are timestamped the moment they arrive and compared with where the song actually is in the audio, so the window size and frame rate don't change your judgements.

<p align="center"><img src="docs/readme/hit-error.svg" width="960" alt="A hit error bar: early on the left, late on the right, coloured bands for the judgement windows, a tick for each hit and a marker for the average of the last 20 hits."></p>

- **Hit error bar.** While you play, a small bar under the score shows each hit as early or late. It never covers the lanes.
- **Calibrate Timing.** Go to Config → Timing → Calibrate Timing and hit along with a click, then with a light, 16 times each. In about a minute you get the right offsets for your speakers, display and drums.
- **Offsets.** One offset for your whole setup (for audio and MIDI latency), plus one per song for charts whose music is a little off.
- **Suggested offset.** The result screen works out an offset from your recent plays. Hit FT twice and confirm with CY (or press <kbd>O</kbd>) to use it.
- **Low Latency sound (Windows).** Config → Sound → Audio Output → Low Latency lets the game take over your speakers or headphones so hit sounds come out sooner. Other apps can't play sound while the game is open. You can also choose the Output Device, and if it's unplugged the game switches to another and comes back when it's reconnected.
- <kbd>F9</kbd> shows the frame rate and how long it takes from a hit to its sound.

## Practice the parts you miss

<p align="center"><img src="docs/readme/practice.svg" width="960" alt="Climb the steps to clear: four laps per step at 70, 80, 90 and 100 percent. A map of the section marks beats missed once in yellow and twice in red. Missing the same beat twice means try that step again, and two tries again in a row drop one step."></p>

Every note you play is recorded, so the game knows where you slip. Press <kbd>P</kbd> on song select or the result screen to open the practice menu (on drums: RD then CY on song select, or RD twice then CY on the result screen). It lists your weak spots from past plays, each drawn as notes with the ones you often miss marked, and plays the selected one on a loop so you can hear it. Pick one, or choose your own bars, and start.

- **Climb the speed steps.** The section loops with a count-in and a metronome, from a slower speed up to your target. One step is 4 laps. If you don't miss the same beat twice, you move up without stopping.
- **Same beat missed twice?** You try that step again. Two tries in a row and it steps down 10 %.
- **Clear the top step** and the section is marked as cleared. When you later play the whole song and that part is no longer weak, the result says so.
- Slowing down keeps the pitch of the music. Timing windows stay in real milliseconds, so slow laps aren't easier to judge.
- When you finish, you're back in the practice menu with the next weak spot selected.
- **Slow down the whole song.** Set **Mode** to **Full Song** to play from start to end once at 80 %, or any speed you like. An empty gauge won't stop you, and the result compares you with your last run at that speed.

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
<br><sub>What you practiced and where you missed. Next, back to the practice menu.</sub>
</td>
</tr>
</table>

<details>
<summary><b>Eleven ways to practice</b> (the <b>Mode</b> row in the practice menu)</summary>

| Mode | What it does |
| --- | --- |
| Step Up | Climbs from the start speed to your target, one step at a time. |
| Full Song | Play the whole song once at the speed you choose. An empty gauge won't stop you, and the results stay separate from your normal scores. |
| Part Practice | You play one part (hands, feet, hi-hat, snare, toms or cymbals) and the rest plays itself. |
| Watch, Then Play | Watch and listen to one loop played for you, then play the next loop yourself. |
| Build Up | Starts with one bar and makes it longer each time you clear it. |
| Song Break | The music and the click drop out every other two bars. Keep the beat going. |
| Hidden Notes | Learn it on the first loop, then play from memory with some notes hidden (shown as a dark band with a ?). Miss two bars in a row and the next two show the notes again. |
| Weak Spot Tour | Visits several weak spots in a mixed-up order. |
| Fills Only | Plays each fill in the song, through the first hit after it. |
| Transitions | Plays the bars around each place where the beat changes, like verse to chorus. |
| Wait Mode | The notes wait until you hit the right pad, so you can learn the order before the timing. |

</details>

### Drills

<p align="center"><img src="docs/readme/shots/drills.jpg" width="800" alt="Drills: ten groups on the left, the drills of the Rudiments group in the middle, each with one to three stars, and on the right the Paradiddle pattern with R and L for each hand and accent marks, the mode and lead hand to choose, the tempo steps from 70 to 100 BPM and a Start button."><br><sub>Pick a group, then a drill. The stars show how hard it is.</sub></p>

**Drills** on the title screen are short exercises that don't need a song.

- 118 drills in ten groups, from single strokes and paradiddles to shuffles, odd meters and gap clicks that test your inner clock. Each is rated from Easy (★☆☆) to Hard (★★★) and says in one line what it's for.
- A run counts you in, gets faster step by step and ends on its own, then shows your timing for each hand. Your best is the fastest tempo you got through without a miss.
- On drums with velocity, accent drills also show whether your accents stood out. It never fails you for it.
- Pick a mode (Speed Up, Limit Test, Endurance, Eyes Off, Call and Response), or let **Today's Menu** choose a 5, 10 or 15 minute set. If you're new, it starts you on Easy drills.

## Make your own charts

<p align="center"><a href="https://dtxeditor.tates.app/"><img src="docs/readme/shots/editor.png" width="800" alt="DTX Web Editor: a 10-lane chart in the middle, the drum hits and spectrum of the original song beside it, and a track for each instrument below."></a><br><sub>DTX Web Editor, looping the chorus of the demo song “Neon Skyline”.</sub></p>

[**DTX Web Editor**](https://dtxeditor.tates.app/) is a free drum chart editor by the same author. It runs in your browser with nothing to install, on a PC, iPad or iPhone, and saves song folders you can play in DTXManiaST and DTXMania.

- **Transcribe by ear.** Loop and slow down the song, listen to just the low, mid or high band, and see the drum hits a transcription AI finds in the original lined up beside the chart. It all runs in your browser.
- **Write faster.** Tab completion suggests the next bars from what you've already written.
- **Split the song** into drums, bass, vocals and other, and use the mix without drums as the BGM.
- **Record from your e-drums** while the song plays (Web MIDI, in Chrome or Edge on a PC).
- **Make the easier difficulties** from your MASTER chart in one go, by rules or with AI (using your own OpenRouter key).
- <kbd>Ctrl</kbd>+<kbd>S</kbd> saves `set.def`, the DTX files and the sounds you used as one song folder.

In DTXManiaST, Config → Songs → **Open Chart Editor** opens it. After saving a chart into your song folder, choose **Rescan Songs** to see it in the list. There's much more in the [editor's README](https://github.com/check5004/dtx-mania-web-editor).

## Songs, scores and replays

<p align="center">
  <img src="docs/readme/shots/select.gif" width="720" alt="Song select: the song list scrolls smoothly, each song with a lamp in the colour of the cleared difficulty, and the panel under the jacket shows the rank and achievement for each difficulty.">
</p>

- **Your songs.** Add your song folder in Config, or drop it onto the window. Drop a downloaded zip or song folder later and it's copied in and selected. Once you have songs of your own, you can hide the included demo song under **Config** → **Songs**. `set.def`, `box.def`, WAV, OGG, MP3 and old XA sounds all work, and chart videos (#AVI) play on Windows.
- **Song select** follows the DTXManiaNX v2.0 layout, drawn with artwork and sounds made for this app. Browse folders and BOXes, sort by title, artist, level or skill, and see your lamp, rank and best achievement for every difficulty. Press <kbd>F3</kbd> to search, or <kbd>F</kbd> to add a song to Favorites (Quick Settings does it from the pads).
- **BPM and tempo changes.** The current BPM sits in the left column. Two measures before the tempo changes mid-song, the next BPM and a beat countdown appear there, and the bar line where it changes turns orange (faster) or blue (slower). Nothing is drawn over the notes, small wobbles aren't flagged, and in practice the BPM is the tempo you actually hear.
- **Quick Settings** (<kbd>F2</kbd> or RD) has the settings you change most, the metronome, and **This Song's Records**: your practice time over the last four weeks and how far you've come on each song.
- **Results** show your rank, judgements and timing, with a suggested offset, and how you did against your best and your last play. Page 2 breaks the play down by measure and by pad, and you can practice a weak spot right from there.
- **Replays.** The top-left of song select shows your five best scores for the chart, and plays marked ▶ can be watched again (click one, or press <kbd>V</kbd>). On the result screen, hit HH twice and confirm with CY (or press <kbd>V</kbd>) to watch the play you just finished. Pause a replay to see your timing on the notes and practice those bars from there.
- **Discord.** Turn on Show Song on Discord (Config > General) and your Discord profile shows the song, difficulty and time left while you play. It's off by default, and scores are never shared.

<table>
<tr>
<td width="50%" valign="top">
<img src="docs/readme/shots/result.jpg" alt="Result screen: rank S and STAGE CLEARED, the judgement counts, achievement and skill, the difference from the best and the last play with a small graph, a timing panel showing the current offset, how early or late this play was and a suggested offset, above a histogram of early and late hits, and a Weak Measures panel.">
<br><sub>The result screen, with your progress, your timing and a suggested offset.</sub>
</td>
<td width="50%" valign="top">
<img src="docs/readme/shots/result-analysis.jpg" alt="Second page of the result: a chart of all measures with taller, redder bars where more notes were missed, the spots to practice, the judgements, misses and average timing of each pad, and a table of timing habits on and off the beat.">
<br><sub>Page 2: your weak spots, pad by pad and measure by measure.</sub>
</td>
</tr>
</table>

## Updates

<p align="center"><img src="docs/readme/update.svg" width="960" alt="Updating: 1. a New version row appears under the title menu. 2. it downloads while you play, with a percentage in the corner. 3. choose Restart to switch versions. 4. done, settings and records are kept."></p>

When a new version is out, a row appears under the title menu (Windows, installed with the Setup.exe). Choose it to read what's new, select **Update Now**, and keep playing while it downloads. Then restart to switch. Your settings and play records stay where they are.

After an update, the same row shows what changed, and **What's New** in Settings > General keeps the list for earlier versions too.

By default you're only told about bigger updates (like 0.15 → 0.16), and you always get the newest release. Turn on **Include Small Updates** in Settings > General to hear about small fixes (like 0.15.3 → 0.15.4) too, or use **Check for Updates** there any time. If a new version gives you trouble, **Roll Back to an Earlier Version** in the same place goes back to an earlier release (0.18.0 or later) with your records and settings as they are.

## FAQ

<details>
<summary><b>Do I need DTXManiaNX or DTXMania installed?</b></summary>

No. Everything the app needs, including the screens and sounds, comes in the installer, along with one demo song. Just bring your own songs. If you also play DTXManiaNX, the two can be installed side by side: DTXManiaST never changes DTXManiaNX's settings or scores.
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

Exclusive mode, yes, on Windows. It's called Low Latency in the game: Config → Sound → Audio Output → Low Latency. Normally Windows mixes the sound of every app before it reaches your speakers, which adds a little delay. In Low Latency the game takes over the device and skips that step, so hit sounds come out sooner. While the game is open, other apps such as your browser or voice chat can't play sound on that device. If the sound crackles, make Buffer Size longer. If Low Latency can't be used, for example because another app already has the device, the game plays in Standard and says why next to the setting.

This only matters when the game plays your hit sounds. If you play with your drum module's own sounds, Standard is fine, and judgements work the same either way. You can still line up the music and your hits with the offsets in Config → Timing.

ASIO isn't supported yet.
</details>

<details>
<summary><b>Can I switch the game to Japanese?</b></summary>

Yes. The game starts in English. Change it under Config → General → Language (言語).
</details>

<details>
<summary><b>macOS and Linux?</b></summary>

These builds have only been checked by automated tests so far; nobody has played them on a real Mac or Linux PC yet. If you try one, please tell us how it went in an [issue](https://github.com/check5004/DTXManiaST/issues).

Download the `.tar.gz` for your system (macOS on Apple silicon, or Linux on x86_64) from the [releases page](https://github.com/check5004/DTXManiaST/releases/latest) and extract it. On macOS, run `xattr -d com.apple.quarantine dtxmaniast` in the extracted folder before the first start, because the app isn't signed. Linux needs ALSA (`libasound2`) and `libudev1`. Automatic updates are Windows only.
</details>

<details>
<summary><b>Do chart videos (#AVI) play?</b></summary>

On Windows, yes. They play behind the lanes, read by Windows' own Media Foundation (MP4 H.264, AVI Xvid and DivX). macOS and Linux don't play them yet.
</details>

<details>
<summary><b>Where are my settings and records?</b></summary>

In `%APPDATA%\DTXManiaST` on Windows (`config.toml` for settings, `records.sqlite` for every note you played, and `dtxmaniast.log`). Updating or reinstalling keeps them. Once a day when you start the app (and after each update), your records and settings are also copied into `backups` in the same folder, keeping the newest 10. Config → General → Restore from Backup takes you back to one of them, and Export / Import Records & Settings moves everything to another PC as one ZIP file. Records Location (same place) moves your records and backups to another folder, such as OneDrive or another drive. If you used the app back when it was called DTXmaniaNXT, your `%APPDATA%\DTXmaniaNXT` folder is renamed to `DTXManiaST` the first time you start it, with everything inside. Uninstall from Windows Settings → Apps; your settings and records are left in place.
</details>

<details>
<summary><b>Does it collect anything about me?</b></summary>

No. Your settings and records stay on your PC, and there are no ads or usage tracking. The app goes online to check GitHub for updates (you can turn that off) and to download them. Reports reach the developer only when you send them yourself. The [Privacy Policy](https://dtxmaniast.tates.app/privacy/) has the details.
</details>

<details>
<summary><b>How do I make my own charts?</b></summary>

With [DTX Web Editor](https://dtxeditor.tates.app/), a free chart editor in your browser. See [Make your own charts](#make-your-own-charts).
</details>

<details>
<summary><b>Something is wrong.</b></summary>

Please open an [issue](https://github.com/check5004/DTXManiaST/issues). Attaching `dtxmaniast.log` from the folder above helps a lot. Issues are public, and the folder paths in the log can include your Windows user name, so take the name out first if you'd rather not share it.

If the game quits because of an error, it asks whether you want to report it the next time you start. Choose **See the Report** and your browser opens a draft issue with the details filled in. Nothing is sent until you submit it yourself.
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
- **The skin** (`assets/skin`, the images and sounds you see and hear) started as the DTXManiaNX v2.0 skin. So that we can license and ship everything in the app ourselves, every file has since been **replaced with artwork and sounds made for DTXManiaST**, in three steps (see below). It keeps the v2.0 file names and layout, and it is built into the app. Our artwork and sounds are under [CC BY 4.0](https://creativecommons.org/licenses/by/4.0/); please credit “DTXManiaST”. Details for every file: [assets/README.md](assets/README.md).
- **The voices** (difficulty and sort names, and the voice over the jingles) are **VOICEVOX:春日部つむぎ** (Kasukabe Tsumugi), and they are the exception. They are under neither CC BY nor the MIT License; they follow the [VOICEVOX terms](https://voicevox.hiroshiba.jp/term/) and the [Kasukabe Tsumugi terms](https://tsumugi-official.studio.site/rule). They are only for use inside DTXManiaST, so please don't extract them for other works or redistribute them. The credit is also shown in the app under Config → General → Credits.
- **The demo song** (`assets/demo`, “Neon Skyline”) is an original song made for [DTX Web Editor](https://github.com/check5004/dtx-mania-web-editor), arranged for this app and built into it. The music, jacket and charts are under CC BY 4.0, like the skin. The drum sounds you play it with come from [Big Rusty Drums](https://github.com/sfzinstruments/karoryfer.big-rusty-drums) by Karoryfer Samples (CC0 1.0). Details: [assets/README.md](assets/README.md).
- **Releases up to 0.10.0** contained files from the DTXManiaNX v2.0 skin (the `Runtime/System` folder of [BocuD/DTXmaniaNX](https://github.com/BocuD/DTXmaniaNX) at tag `V2.0.0-20260121-5`): the step 1 images up to 0.8.0, the sounds up to 0.9.1 and the step 3 images up to 0.10.0. We took those releases down in December 2026. Older commits, and the source code archives of their tags, still contain the files. Bundling them in DTXManiaST was our own decision, and the responsibility for that is ours. Those files are under neither the MIT License nor CC BY. Their rights stay with their original creators; there is no record of who made each image. The DTXManiaNX repositories have no license file, and DTXMania's own license (`Runtime/Licenses/dtxmania.txt`, MIT-style) covers the DTXMania software, not these files.
- **The app icon** is a remake of DTXManiaNX's `dtx.ico` (an icon handed down from DTXMania): redrawn with image generation on top of the original as an electronic drum kit, keeping its layout, with the “DTX” lettering changed to “ST”. Because it is based on that icon, it is not under the MIT License either.
- **The `master` branch** keeps the upstream C# DTXManiaNX code for reference only. Our license doesn't apply to it.

<details>
<summary><b>How the skin was replaced</b></summary>

| Step | What | Now |
| --- | --- | --- |
| 1 | Images that contained KONAMI's GITADORA artwork or logos (backgrounds, title logo, shutter, STAGE FAILED, ranks and more) | **Replaced** with artwork made for DTXManiaST (25 files). Unused ones were deleted. |
| 2 | Sound effects and voices | **Replaced** with sounds made for DTXManiaST (25 files). Unused ones were deleted. |
| 3 | All other images (lanes, notes, pads, judgement text, numbers, gauge, song bars, sort icons and more) | **Replaced** with artwork made for DTXManiaST (118 files). Unused ones were deleted. |

- Images, step 1: made with an image-generation AI (OpenAI GPT Image 2.6 Sunburst, through OpenRouter), then cropped, resized and lettered (with IPA Gothic and Inter). The prompts are in `tools/skin/prompts.json`; they don't name any existing game or product.
- Images, step 3: mostly drawn by `tools/skin/build_stage3.py` from shapes and fonts (Rubik Spray Paint and Inter, both SIL Open Font License). The result lettering, the sort icons and the practice medal come from two more images made with the same AI.
- Menu sounds: synthesized by `tools/skin/ui_sounds.py`.
- Title music and the short jingles (stage clear, full combo, game start, loading and others): made with Google's music model Lyria 3 (through OpenRouter). The prompts don't name any existing song or artist. Lyria's output carries an inaudible SynthID watermark.

</details>

### Trademarks

GITADORA is a trademark of Konami Digital Entertainment Co., Ltd. The screen layout follows KONAMI's GITADORA series. Up to version 0.8.0, the bundled skin contained artwork and logos taken straight from GITADORA FUZZ-UP; step 1 replaced all of them. Up to version 0.10.0, other images we had carried over from the v2.0 skin were also in GITADORA's style; step 3 replaced them with our own. DTXManiaST is not affiliated with or endorsed by KONAMI, or by the developers of DTXMania or DTXManiaNX.

**If you hold rights to anything here and want it changed or removed, please open an [issue](https://github.com/check5004/DTXManiaST/issues). We will act on it promptly.**

### Other credits

- Voice: **VOICEVOX:春日部つむぎ** ([VOICEVOX](https://voicevox.hiroshiba.jp/)).
- XA sound decoding was written from the format description in [bjxa](https://github.com/dridi/bjxa)'s `bjxa(5)` manual. No code was copied.
- Built with [wgpu](https://wgpu.rs/), [egui](https://github.com/emilk/egui), [winit](https://github.com/rust-windowing/winit), [cpal](https://github.com/RustAudio/cpal), [midir](https://github.com/Boddlnagg/midir), [Symphonia](https://github.com/pdeljanov/Symphonia), [rusqlite](https://github.com/rusqlite/rusqlite), [timestretch](https://github.com/robmorgan/timestretch-rs), [Velopack](https://velopack.io/) and other open-source crates. Their licenses are listed in `THIRD-PARTY-LICENSES.html`, which comes with the app (in the install folder on Windows, in the archive on macOS and Linux) and is attached to every [release](https://github.com/check5004/DTXManiaST/releases).
- Sister project: [DTX Web Editor](https://github.com/check5004/dtx-mania-web-editor), the chart editor.

### About the pictures

The screenshots and clips come from the current development build, so details may differ slightly from the release you download. They show the current skin, which is all original artwork, with the English screens (the Japanese README shows the Japanese screens). The picture of DTX Web Editor comes from its own README. All songs shown are demo songs made for these pictures, not real songs: “Neon Skyline” is the original demo song of DTX Web Editor (it also comes with this app), and the other titles are made-up names given to copies of it. The play records shown are made up as well.

## For developers

DTXManiaST is a Cargo workspace. Rust stable is all you need (on Linux, also `libasound2-dev` and `libudev-dev`).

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
| `assets/demo` | The demo song that comes with the app, “Neon Skyline” (built by `tools/demo/build.py`) |
| `testdata/charts` | Test charts with hand-checked expected results |

- How judging works: hits are judged by MIDI arrival time and audio playback position, never by frame.
- DTX parsing follows upstream DTXMania behaviour and [DTX Web Editor](https://github.com/check5004/dtx-mania-web-editor)'s `src/dtx`. When it changes, add a chart and its expected result to `testdata/charts`.
- Releases: bump `version` in `Cargo.toml` on `main` and the Release workflow builds the installer, auto-update packages and the macOS / Linux archives. See [docs/releasing.md](docs/releasing.md) (Japanese).
- README pictures: the animated SVGs are generated by `python3 tools/readme/make_svgs.py` (standard library only, English and Japanese). `tools/readme/player.py` plays a chart like a person by sending keys, for recording clips.

Pull requests go to `main` of this repository (check5004/DTXManiaST), not to the upstream it was forked from.

## License

The code on the `main` branch is under the [MIT License](LICENSE). The skin in `assets/skin` (our artwork and sounds are CC BY 4.0 except the voices, which follow the VOICEVOX and Kasukabe Tsumugi terms), the demo song in `assets/demo` (CC BY 4.0), the app icon in `assets/icon` and the upstream code on the `master` branch are not covered by it (see [Credits and rights](#credits-and-rights)).
