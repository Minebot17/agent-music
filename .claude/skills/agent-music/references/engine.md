# Engine reference

## Tools and actions

| tool | actions |
|---|---|
| `music_project` | `create {name,bpm,time_signature,swing,sample_rate,tempo_map,meter_map}` → `project_id` · `open {path}` · `import_midi {path,split_bars?,name?}` → `project_id` · `list` · `info` · `set {bpm,tempo_map,meter_map,…}` · `save {path}` · `export_midi {path}` · `undo` · `redo` · `close` |
| `music_channel` | `add {name,instrument,preset?,patch?,params?,sample?,kit?,fx?,volume?,pan?,sends?,output?}` · `set {name,…,new_name?}` · `remove` · `list` · `catalog {instrument?,sample?,search?}` |
| `music_pattern` | `set {name,bars?,time_signature?,tracks,mode?}` · `get` · `view {name,channel?,grid?}` · `list` · `copy {name,to,transpose?,channels?,…modifiers}` · `transform {…}` · `modifiers` · `clear {name,channel?}` · `remove` |
| `music_song` | `set {sequence \| clips}` · `add {pattern,bar,repeat?,transpose?,channels?}` · `remove {pattern?,bar?}` · `clear` · `view` |
| `music_mixer` | `get` · `set {strip,volume?,pan?,mute?,solo?,sends?,output?}` · `add_bus {name,fx?,volume?,output?}` · `remove_bus` · `add_fx {strip,fx,index?}` · `set_fx {strip,index\|fx,params?,preset?,bypass?}` · `remove_fx` · `catalog {fx?}` |
| `music_automation` | `set {target,points}` · `remove {target}` · `clear` · `list` |
| `music_sample` | `design {name,recipe}` · `bounce {name,channels?,from_bar?,to_bar?,tail?,master?}` · `import {name,file}` · `edit {name,to?,trim,speed,pitch,reverse,fade,gain,normalize}` · `get {name}` · `export {name,path}` · `remove {name}` · `list` · `help` |
| `music_analyze` | `{from_bar?,to_bar?,channels?,reference?,image?,inline_image?,tail?}` |
| `music_render` | `{path,bits?,normalize?,stems?,mp3?,image?,from_bar?,to_bar?,channels?,tail?,sample_rate?,reference?,full?}` |
| `music_theory` | `scale {key}` · `chord {chord}` · `progression {key,numerals,octave?}` |
| `music_batch` | `{calls:[{tool,args},…]}` |

Conventions: volumes and sends in **dB** (0 = unity), pan −1…1, bars **1-based**, positions inside a
pattern in beats from 0, fx index 1-based, `strip` = channel name, bus name or `master`.
`music_project info` shows the whole project in one reply; `undo` steps back one changing call.

## fx specs

An fx is `"kind"`, `"kind:preset"`, or an object `{"kind": "reverb", "preset": "hall", "decay": 2.2, "mix": 1}`
(any other key is a parameter). A channel's `fx` argument replaces its whole chain; `add_fx`,
`set_fx`, `remove_fx` edit one unit. `set_fx … bypass=true` switches a unit off without removing it.
Two kinds need one more key: `{"kind": "sidechain", "source": "kick"}` (the channel that ducks this
strip) and `{"kind": "convolver", "file": "impulses/hall.wav"}` (an impulse response).

## Signal flow

```
channel: instrument → fx chain → fader/pan ─┬─────────────→ master, or its `output` bus
                                            └─ sends (dB) → bus
bus:     fx chain → fader ─→ master, or its `output` bus (drums → drum bus → band bus → master)
master:  fx chain → fader → file
```
Sends are post-fader and can be automated (`<channel>.send.<bus>`). A bus may play into another
bus but not in a loop. `solo` on any channel silences the non-solo ones; `channels=[…]` on
analyze/render is a temporary solo that leaves the project untouched. A channel that is the
`source` of a sidechain is rendered even when muted — a muted "ghost kick" can pump the pads.

## Project samples

`music_sample` keeps sounds inside the project; nothing is shared between projects.

- `design` — a recipe is rendered to audio whenever it is needed (same recipe, same sound) and is
  saved inside the `.amusic` file. `help` returns the format and eight worked recipes.

  ```json
  {"length": 0.45, "drive": 0.3, "layers": [
     {"wave": "sine", "freq": 48, "pitch_from": 220, "pitch_time": 0.06, "decay": 0.4},
     {"wave": "noise", "filter": "hp", "cutoff": 3000, "decay": 0.015, "level": 0.25}]}
  ```
  A layer: `wave` (sine, triangle, saw, square, noise, pink) at `freq` (Hz or a note name);
  `pitch_from` drops or rises to `freq` within `pitch_time` (kick and tom sweeps), `pitch_to`
  glides away over `pitch_time` (risers, lasers); `voices` + `detune` (cents) for unison;
  `fm_ratio` / `fm_amount` / `fm_decay` for metallic and bell tones; level envelope `delay`,
  `attack`, `hold`, `decay` (seconds to silence; leave it out for a sustained tone), `sustain`;
  `filter` lp / hp / bp with `cutoff` → `cutoff_to` over `sweep_time`, `resonance`; `level`, `pan`.
  The whole sound: `drive`, `fx` (any effect chain, e.g. a reverb baked in), `fade_in`,
  `fade_out`, `reverse`, `normalize` (peak, default −1 dBFS), `seed` (another noise).
- `bounce` — renders channels and bars of the song itself into a sample (resampling): bounce a
  chord, reverse it into a swell; bounce a drum fill, pitch it down. The audio file goes next to
  the saved project (`<project>.samples/`) or to `out/samples/` before the first save; it is a
  snapshot. `master=true` keeps the master effects in it.
- `import` — a WAV or FLAC from disk.
- `edit` — `trim: [start_s, end_s]`, `speed` (×), `pitch` (semitones; changes the length),
  `reverse`, `fade: [in_s, out_s]`, `gain` (dB), `normalize` (peak dBFS), always applied in that
  order; `to=<new name>` edits a copy; `null` removes an edit.
- every reply describes the result: `length_s`, `peak_db`, `rms_db`, `centroid_hz` (bright or
  dark), `energy_90pct_at_s` (how soon it is over). A kick should read ~50–80 Hz and be over in
  0.1–0.2 s; a hat 8 kHz+.

Playing them:

| instrument | call | notes |
|---|---|---|
| `sampler` | `sample: "riser"`, `preset: "one_shot"` | effects and hits: every note plays the whole sound, `pitch_track` off |
| `sampler` | `sample: "tone"`, `params: {"root": 48}` | pitched by note; `root` is the note the sound was made at |
| `sampler` | `preset: "looped"` or `"pad"` | sustains by looping `loop_start`…`loop_end` with a crossfade (`loop_xfade`), so a 3-second tone becomes a playable pad |
| `kit` | `kit: {"kick": "my_kick", "snare": {"sample": "my_snare", "gain": -2, "pan": 0.1, "tune": -1}, "C4": "my_fx"}` | a drum channel made of your samples: drum names in notation, step rows, velocity; `hat` / `pedal` / `openhat` choke each other; `choke: N` puts other pieces in a group |
| `granular` | `sample: "tone"`, presets `cloud`, `freeze_pad`, `stretch`, `shimmer`, `texture`, `glitch` | grains cut from the sound: `position`, `scan` (0 = frozen, 1 = original speed), `grain` (ms), `density`, `spread`, `pitch_jitter` |

`sampler` and `granular` also take an audio file path in `sample`.

## Render and analysis options

- `from_bar`, `to_bar` (inclusive) — a section; effects start cold at `from_bar`.
- `tail` — maximum seconds after the last bar (default 6); rendering stops earlier once the output
  is silent, and a still-ringing tail is faded at the limit.
- `normalize=-1` — second pass that scales the peak to −1 dBFS (use a limiter for loudness instead).
- `bits` 16 (dithered) / 24 / 32 float; `sample_rate` overrides the project's.
- `stems=true` — `<name>.<channel>.wav` per audible channel (post-fader, without bus/master fx).
- `mp3=true` — needs ffmpeg; falls back to `.m4a` and says so.
- `image="x.png"` — waveform (red where clipped) over a log-frequency spectrogram, bar lines every
  bar, brighter every 4 bars. Read the file to look at it.
- `reference="track.wav"` — adds a `reference` block comparing the mix with a finished recording:
  energy share per band (mix − reference, in dB), LUFS, crest factor, loudness range and stereo
  correlation, with hints such as "presence: the mix has 6 dB less than the reference". WAV and
  FLAC are read directly, MP3 and others through ffmpeg. It compares balance, not sound quality.

Analysis fields: `lufs` (BS.1770 integrated), `peak_db`, `rms_db`, `crest_db`, `clipped_samples`,
`stereo_correlation` (1 mono, 0 unrelated sides, negative = cancels in mono),
`balance_db_left_minus_right`, `spectrum_share` (energy share per band), `bar_rms_db` (one value
per bar starting at `first_bar`, the tail bars included), `spectrum_by_bar` (text heatmap: rows are
bands from 12 kHz down to sub, one column per bar, ` .:-=+*#%@` in 5 dB steps), `channels` (rms,
peak, note count per channel, post-fader), `hints`, `render` (time, threads, × realtime).

## Running without MCP tools

```
cargo build --release
python scripts/mcp_client.py calls.json            # each call over real MCP stdio, results printed
python scripts/mcp_client.py calls.json --batch    # the same calls as one music_batch
target/release/agent-music run calls.json          # in-process, no protocol
target/release/agent-music render song.amusic out.wav
target/release/agent-music --threads 4             # limit render threads (or AGENT_MUSIC_THREADS)
```
A calls file is a JSON list; entries without `"tool"` (e.g. `{"_": "comment"}`) are ignored. A
project created earlier in the list is the default for the calls after it. Paths are relative to
the directory the server was started in. Several calls files can be passed to `mcp_client.py`; they
are concatenated — handy for "the song" + "today's experiments".

Registering the server in Claude Code: `claude mcp add --scope user agent_music -- <repo>/target/release/agent-music`
(`agent-music.exe` on Windows), or a project `.mcp.json` with
`{"mcpServers": {"agent_music": {"command": "<repo>/target/release/agent-music"}}}`.
A running session keeps the server binary it started with: after rebuilding, the new tools appear
in sessions started afterwards (the build fails with "access denied" while an old server still
runs — stop that process first).

## SFZ libraries

An `sfz` channel plays a library described by an `.sfz` file: `sample=<path>`, relative paths are
looked up in `./sounds`. `music_channel(action="catalog", instrument="sfz")` lists every installed
`.sfz`; add `sample=<one of them>` to see its regions, key range, articulations (keyswitches),
microphones and, for drum kits, which notes exist. **Run that before writing notes for a library
you have not used: every instrument has its own range, and a note outside it is silent.**

Libraries the examples use (sources, licences and download commands in `sounds/CREDITS.md`;
`scripts/fetch_sounds.sh` / `.ps1` installs the free ones):

| library | `sample` | use |
|---|---|---|
| MuldjordKit — Tama rock/metal kit, 16 microphones, up to 5 velocity layers, round robins (CC-BY-4.0) | `MuldjordKit/DrumGizmo/MuldjordKit/Stereo/DrumGizmo MuldjordKit.sfz` | `preset: "drum_kit"` or `"big_drum_kit"` |
| Salamander Grand Piano V3 — Yamaha C5, 16 velocity layers, release samples (CC-BY-3.0) | `Salamander/SalamanderGrandPianoV3_44.1khz16bit/SalamanderGrandPianoV3.sfz` | `preset: "piano"` |
| METAL-GTX — direct-recorded electric guitar, F#1…E6, 9 round robins, two takes per sample (free, no redistribution) | `UnrealInstruments/UI_METAL-GTX/Programs/01-METAL-GTX Full.sfz` | `preset: "rhythm_guitar"` + `mute_keyswitch: 20`, or `"lead_guitar"`; always into an `amp` |
| Standard Bass V2 — direct-recorded electric bass, E0…E5 (free, no redistribution) | `UnrealInstruments/Ui_Standard_Bass_V2/Standard_Bass_V2_KSOP/#Standard_Bass_V2_KSOP.sfz` | `preset: "bass_guitar"` + `mute_keyswitch: 27`, into `amp:bass` |
| VSCO-2 CE — chamber orchestra, 75 patches (CC0) | `VSCO2CE/<Patch>.sfz` — see the table below | strings, brass, woodwinds, harp, timpani, mallets, organ |
| Virtuosity Drums — contemporary jazz kit played with sticks, close and overhead microphones, round robins (CC0) | `VirtuosityDrums/Programs/01-basic-kit.sfz` (`02-full-kit.sfz` adds articulations on keys above the GM range) | `preset: "drum_kit"`, `gain: 8`; `overhead` / `close` balance the microphones |
| MTG Solo Saxophones — soprano, alto, tenor, baritone; 2–3 velocity layers, 3 round robins, mono (CC-BY-4.0) | `MTG_SoloSax/MTG Solo Saxophones/MTG Alto Sax.sfz` (also `Soprano`, `Tenor`, `Baritone`) | sounding ranges: soprano G#3–E6, alto C#3–A5, tenor G#2–E5, baritone C2–A4 (one key below each range is a breath noise); quiet — `params: {"gain": 10}` |
| Weresax — alto saxophone, forte and piano layers, two microphones (CC0) | `Weresax/Programs/Sax.sfz` | C#3–G#5; a rougher, louder alto |
| War Tuba — solo tuba and tuba trio, staccatissimo / staccato / sustain (CC0) | `WarTuba/Programs/2-solo-poly.sfz`, `WarTuba/Programs/6-trio-poly.sfz` | D#1–E4; `params: {"keyswitch": 26}` for sustained notes (24 staccatissimo, 25 staccato = default) |
| FlameStudios Kay 5-String Banjo (GPL) | `Kay5StringBanjo/FS KayBanjo (release mw1).sfz` | C3–E6 |

**VSCO-2 CE patches** (`sample: "VSCO2CE/<name>.sfz"`). The LUFS column is a four-bar test
phrase at velocity 100 with the fader at 0 — use it to guess the `gain` a patch needs.

| instrument | range | patches (test level, LUFS) |
|---|---|---|
| violins (section) | G3–D6 | `ViolinEnsSusVib` (−22), `ViolinEnsSusVib-Quiet`, `ViolinEnsTrem` (−21), `ViolinEnsSpic` (−19), `ViolinEnsPizz` (−20), `ViolinEns-KS`: 36 sustain · 37 tremolo · 38 spiccato · 39 pizzicato |
| violas (section) | C3–D6 | `ViolaEnsSusVib` (−13), `ViolaEnsTrem` (−17), `ViolaEnsSpic` (−21), `ViolaEnsPizz` (−19), `ViolaEns-KS`: 36 · 37 · 38 · 39 as above |
| cellos (section) | C2–F5 | `CelloEnsSusVib` (−16), `CelloEnsTrem` (−13), `CelloEnsSpic` (−25), `CelloEnsPizz` (−23), `CelloEns-KS`: 84 sustain · 85 tremolo · 86 spiccato · 87 pizzicato |
| double basses | C1–C4 | `ContrabassSusVB` (−23), `ContrabassSusNV`, `ContrabassTrem` (−18), `ContrabassSpic`, `ContrabassPizz` (−26), `Contrabass-KS`: 84 sustain NV · 85 sustain vib · 86 tremolo · 87 spiccato · 88 pizzicato |
| solo violin | G3–C7 | `SViolinVib` (−17), `SViolinTrem`, `SViolinSpic`, `SViolinPizz`, `SViolin-KS`: 36 · 37 · 38 · 39 |
| flute | C4–C7 | `FluteSusVib` (−19), `FluteSusNV`, `FluteExpVib`, `FluteStac` (F4 up, −26), `Flute-KS`: 36 NV · 37 vib · 38 expressive · 39 staccato |
| piccolo | G4–G6 | `PiccoloSus` (−13; stereo correlation −0.5: use `mono: "sum"` or `width: 0.3`), `PiccoloStac` |
| oboe | A#3–F6 | `OboeSusVib` (−21), `OboeSusNV`, `OboeStac` |
| clarinet | D3–F#6 | `ClarinetSus` (−20), `ClarinetStac`, `Clarinet-KS`: 36 sustain · 37 staccato |
| bassoon | A#1–D#5 | `BassoonSus` (−16), `BassoonVib`, `BassoonStac` |
| trumpet | E3–C6 | `TrumpetSus` (−11), `TrumpetSusVib` (−22), `TrumpetStac`, `TrumpetStraightMuteSus`, `TrumpetHarmonMuteSus` (A#3 up) |
| French horn | A1–F5 | `FHornSus` (−16), `FHornStac`, `FHornMute` (A#2 up) |
| trombone | A#1–F4 | `TromboneSus` (−25), `TromboneVib` (F2–G4), `TromboneStac` (to A#4) |
| tuba | F1–D4 | `TubaSus` (−19), `TubaStac` (−30), `Tuba-KS`: 84 sustain · 85 staccato |
| harp | E1–F7 | `Harp` (−26) |
| timpani | C2–C4 | `Timpani` (single hits, −28), `TimpaniRolls` (−23; a held note is a roll) |
| mallets, bells | — | `Glockenspiel` G4–C7 (−36), `Xylophone` G3–C7, `Marimba` F2–C7 (−28), `TubularBells` C4–G5 |
| organ | C2–C7 | `OrganLoud`, `OrganQuiet`, `OrganLoudPedal` / `OrganQuietPedal` (C2–F#4) |
| upright piano | A0–C8 | `UprightPiano` (−25), `VSUpright1` (−13) |
| percussion | — | `GM-StylePerc` (General MIDI drum notes: bass drum, snares, cymbals, triangle…; set `params: {"drums": "on"}`) |

Most patches are spaced stereo recordings of a player in a room: a single instrument has a
stereo correlation of 0.3–0.8 and already carries some room sound.

Parameters: `drums` (on = drum names in notation, notes ring out), `humanize` (0…1: force and timing
vary per hit), `close` / `overhead` / `room` (dB, microphone balance of multi-mic kits), `width`
(stereo recordings), `velocity`, `release` (×), `transpose`, `gain`, `release_samples`, and for
guitars: `keyswitch` (articulation for every note), `mute_keyswitch` (articulation for notes flagged
`*`), `force` (multiplies velocity before the library picks its layer and brightness), `mono`
(`left` = one take of a two-take stereo sample), `double` / `spread` / `timing` / `detune` (double
tracking for libraries that do not bring their own).

Articulations of the guitar (keyswitch numbers): 17 Sus_Down (default), 18 Sus_Up, 19 Sus_Alt,
20 Mute_Down, 21 Mute_Up, 22 Mute_Alt, 14–16 fret mutes, 11–13 brushes, 9 natural / 10 picking
harmonics, 23/24 slides, 27 Slide_In, 28 Slide_Out. Bass: 24 Sus_Down (default), 25 Sus_Up,
27 Mute_Down, 28 Mute_Up, 23 Mute_Fret, 31–34 slides.

The MuldjordKit has kick (35/36), snare, rim, hi-hat closed/open, four toms, two crashes, two rides
with bells and a china; names it lacks (`tom_hi`, `splash`, `pedal`, `clap`…) play the nearest piece.

Any SFZ library can be added by unpacking it into `sounds/`. Supported: `#include`/`#define`,
`<control> <global> <master> <group> <region>`, key and velocity ranges, round robin (`seq_*`,
`lorand/hirand`), `group/off_by` chokes, `note_polyphony`, amp envelope, `amp_veltrack`,
`amp_velcurve_N`, loops, release-triggered samples with `rt_decay`, keyswitches with labels, a
low/high-pass filter with velocity and key tracking and a filter envelope (`fileg_*`), three EQ
bands, `default_path` changing between sections, and controller opcodes evaluated at the
library's default values (`set_cc`, `locc/hicc`, `*_oncc`, the bipolar and inverted `*_curvecc`). WAV and FLAC samples. Not supported: live controllers, the library's own LFOs, pitch
envelopes and legato scripts (`trigger=legato` regions are skipped — use a `poly` / non-legato
patch), `<curve>`, built-in oscillators. Vibrato, slides and swells come from the note flags
`&`, `^`, `<`, `>` instead, which work on every library.

Memory: a sample is read when a note first needs it, and only as far as the note lasts (a piano key
rings for 20 s on disk; a quarter note loads a second of it). The example song holds about 230 MB
with the drum kit, piano, guitars, bass and two SoundFont string channels.

## SoundFont bank

`soundfont` channels read a `.sf2` file: the channel's `sample=<path>`, else `$AGENT_MUSIC_SOUNDFONT`,
else the first `.sf2` in `./sounds` (or in `sounds/` next to the build). This repository uses
`sounds/MuseScore_General.sf2` (216 MB, MIT licence, 309 presets,
http://ftp.osuosl.org/pub/musescore/soundfont/MuseScore_General/). Any General MIDI SoundFont 2 file
works; `.sf3` and `.sfz` do not.

- `music_channel(action="catalog", instrument="soundfont")` lists every preset as `bank:program name`;
  add `search="string"` to filter. Bank 128 holds the drum kits.
- choose a sound with `preset` (shortcuts such as `piano`, `violin`, `power_drums`), with
  `patch="Strings Tremolo"` (looked up by name) or with `params: {bank, program}`.
- parameters: `transpose`, `gain`, `release` (×), `velocity` (0 = flat dynamics), `tone` (octaves,
  negative = darker), `mute_program` (program played by `*` notes), `double`/`spread`/`timing`/`detune`
  (double tracking; on a drum kit `spread` is the stereo width of the kit).
- The file is never loaded whole: only the samples of notes that are actually played are read, and
  they stay cached while the server runs (about 50 MB for the eight-channel example).
- Supported: key/velocity zones, loops, volume and modulation envelopes, low-pass filter,
  modulators evaluated at note-on (velocity and key tracking), vibrato LFO, exclusive classes
  (hi-hat choke). Not supported: live controllers (pitch bend, mod wheel), tremolo, chorus/reverb sends.

## Limits worth knowing

- Tempo (`tempo_map`) and meter (`meter_map`) can change. Tempo-synced effects (`delay time`,
  `duck`) use the first tempo of the map.
- No vocals. `sfz` libraries are studio recordings; `soundfont` instruments are General-MIDI quality
  (a good notation-program playback); the built-in `guitar`, `drums`, `piano` are synthesized and
  sound like it.
- Automation is linear between points and updates every 256 samples.
- `convolver` plays impulse response files from `sounds/impulses/` (`music_mixer catalog
  fx=convolver` lists them). Installed: `emt140/emt_140_{bright,medium,dark}_{1..5}.wav` — a real
  plate reverb, 1 = shortest decay, 5 = longest; `voxengo/<name>.wav` — 38 modelled spaces
  (`Scala Milan Opera Hall`, `Musikvereinsaal`, `St Nicolaes Church`, `Nice Drum Room`,
  `Small Drum Room`, `Ruby Room`, `Parking Garage`, `Deep Space`…) and `Direct Cabinet N1`–`N4`.
  No recorded guitar-cabinet impulses are installed. Convolution is the most expensive effect:
  three convolvers took a short test from 100× to 11× realtime — keep them on buses, one or two
  per song, and shorten long halls with `length` (seconds).
- MIDI files carry notes, tempo and meter only. No audio input, no VST plugins.
