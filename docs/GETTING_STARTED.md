# Getting started: your first track

This guide assumes agent-music is built and, for part A, connected to an MCP client
([INSTALL.md](INSTALL.md)). Part B needs no client at all.

- [A. With an agent](#a-with-an-agent)
- [B. By hand: a calls file, step by step](#b-by-hand-a-calls-file-step-by-step)
- [C. Rendering, exporting and reopening](#c-rendering-exporting-and-reopening)
- [D. Where to go next](#d-where-to-go-next)

## A. With an agent

Open your agent (Claude Code in this repository picks up the skill automatically) and describe the
music. Good requests name the length, tempo or feel, instruments and where the file should go:

> Write a 1-minute lo-fi hip-hop beat at 80 bpm: dusty Rhodes chords, a soft kick and snare with
> swing, a muted bass line and vinyl crackle. Render it to out/lofi.wav.

> Compose a 40-second orchestral trailer cue in D minor: low strings ostinato, French horns on the
> theme, timpani hits and a big final chord. Render WAV and M4A.

> Make a synthwave track like examples/neon_tide.json, but at 118 bpm in F# minor with a gated
> snare and an arpeggiated lead.

What the agent does, in order: creates a project, adds channels (instruments + effects), writes
patterns as text, arranges them on the timeline, runs `music_analyze` and reads the report
(loudness, spectrum balance, per-channel levels, hints such as *"low-heavy: 67% of the energy is
below 150 Hz"*), fixes the mix, and renders. It cannot hear, so **your ears are the final check**:
listen and give concrete feedback — "the kick is too boomy", "the lead is buried", "make the
chorus bigger", "drop the piano an octave". The agent edits the existing project instead of
starting over.

Useful things to ask for:

- *"save the project and the list of calls"* — the `.amusic` file reopens later; the calls file
  rebuilds the piece from scratch;
- *"export stems"*, *"export MIDI"* — to continue in a regular DAW;
- *"compare the mix with reference.wav"* — tonal balance and loudness against a finished recording;
- *"show me the spectrogram"* — `image=out/song.png` draws the waveform over a spectrogram.

If no sound libraries are installed the agent falls back to synthesizers; the result is fine for
electronic music and sounds like a chiptune for acoustic instruments. Install at least the
recommended set ([INSTALL.md → Sound libraries](INSTALL.md#4-sound-libraries)) for anything acoustic.

## B. By hand: a calls file, step by step

Every MCP tool call can also be written into a JSON list and run by the CLI. That is how the
examples are stored, and it is the quickest way to learn the model. Open
[examples/quickstart.json](../examples/quickstart.json) next to this guide and run it:

```bash
target/release/agent-music run examples/quickstart.json
```

(Windows PowerShell: `.\target\release\agent-music.exe run examples\quickstart.json`.) It writes
`out/quickstart.wav`, `out/quickstart.png` and `out/quickstart.amusic`. Entries with a `"_"` key
are comments.

### 1. Create a project

```json
{"tool": "music_project", "args": {"action": "create", "name": "quickstart", "bpm": 96, "time_signature": "4/4"}}
```

A project holds tempo, meter, channels, patterns, the song and the mixer. Calls after it use it
automatically; when several agents share one server, each passes the returned `project_id`.

### 2. Design sounds (optional)

```json
{"tool": "music_sample", "args": {"action": "design", "name": "kick", "recipe": {"length": 0.45, "drive": 0.3, "layers": [
  {"wave": "sine", "freq": 48, "pitch_from": 220, "pitch_time": 0.06, "decay": 0.4},
  {"wave": "noise", "filter": "hp", "cutoff": 3000, "decay": 0.015, "level": 0.25}]}}}
```

A kick is a sine wave that drops from 220 Hz to 48 Hz in 60 ms, plus a 15 ms click of filtered
noise. The reply describes the result (`centroid_hz: 49`, `energy_90pct_at_s: 0.096` — low and
short, as a kick should be). `music_sample action=help` prints the recipe format with eight more
examples.

### 3. Add channels

```json
{"tool": "music_channel", "args": {"action": "add", "name": "drums", "instrument": "kit", "kit": {"kick": {"sample": "kick", "gain": -5}, "snare": "snare", "hat": {"sample": "hat", "gain": -2}}}},
{"tool": "music_channel", "args": {"action": "add", "name": "keys", "instrument": "fm", "preset": "epiano", "volume": -6, "sends": {"verb": -10}}},
{"tool": "music_channel", "args": {"action": "add", "name": "lead", "instrument": "synth", "preset": "square_lead", "volume": -12, "pan": 0.15, "fx": [{"kind": "delay", "time_ms": 469, "mix": 0.25}], "sends": {"verb": -8}}}
```

A channel is an instrument, its own effect chain, a fader (`volume`, dB), `pan` and `sends` to
buses (here a shared reverb bus `verb` created with `music_mixer add_bus`). To see what exists:

```json
{"tool": "music_channel", "args": {"action": "catalog"}}
{"tool": "music_channel", "args": {"action": "catalog", "instrument": "fm"}}
{"tool": "music_mixer", "args": {"action": "catalog", "fx": "delay"}}
```

Wrong names and out-of-range values are errors that list the valid choices — nothing is silently
clamped.

### 4. Write patterns

```json
{"tool": "music_pattern", "args": {"action": "set", "name": "groove", "bars": 4, "tracks": {
  "drums": {"kick": "x-----x---x-----", "snare": "----x-------x---", "hat": "x-x-x-x-x-x-x-x-"},
  "keys": "[A3 C4 E4 G4]/2 r/4 [A3 C4 E4]/4 | [F3 A3 C4 E4]/2 r/4 [F3 A3 C4]/4 | ...",
  "bass": "A1/8 r A1 A2 r/4 G1/8 A1 | ..."}}}
```

A pattern is a named block of bars holding notes for any number of channels.

- **Step rows** (drums): one character per 16th note; `x` hit, `X` accent, `o` ghost, `-` rest.
  A 16-character row is one bar of 4/4 and repeats to fill the pattern.
- **Melody strings**: `A1/8` is A in octave 1 as an eighth note; the duration is sticky, so the
  following `r A1 A2` are eighths too. `[A3 C4 E4 G4]/2` is a chord held for a half note,
  `r/4` a quarter rest, `|` a bar line the parser checks. `B5/2&30` adds 30 cents of vibrato.

The reply counts the notes per channel and warns if a bar does not add up. See the whole pattern
as a text piano roll with `{"tool": "music_pattern", "args": {"action": "view", "name": "groove"}}`.

### 5. Arrange

```json
{"tool": "music_song", "args": {"action": "set", "sequence": ["groove", "groove+melody"]}}
```

The song is patterns on a bar timeline: `groove` plays bars 1–4, then `groove` and `melody`
together play bars 5–8. `"verse*4"` repeats a pattern; free placement uses `clips` or
`music_song add {pattern, bar}`. The reply draws the arrangement:

```
song 'quickstart': 8 bars, 96 bpm, 4/4, 20 s
          groove ########
          melody ....####
```

### 6. Listen with `music_analyze`

```json
{"tool": "music_analyze", "args": {}}
```

renders in memory and answers with numbers instead of sound. From the quickstart:

```
lufs -18.4   peak_db -2.2   clipped_samples 0   stereo_correlation 0.79
spectrum_share  sub 20.7%  bass 24.3%  low_mid 31.1%  mid 17.4%  high_mid 3.5%  presence 1.1%  ...
channels  drums: rms -25.4 dB · keys: rms -25.2 dB · bass: rms -29.1 dB · pad: rms -31.4 dB · lead: rms -30.4 dB
bar_rms_db [-21, -20, -21, -20, -20, -19, -20, -20, ...]
hints []
```

An earlier version of this file had the kick 5 dB louder and the bass 4 dB louder; the analysis then
said `"Low-heavy: 67% of the energy is below 150 Hz. Lower bass/kick or high-pass other
channels."` — that is the loop: change a value, analyse again, until the hints are gone and the
numbers look like the genre (the skill's [mixing reference](../.claude/skills/agent-music/references/mixing.md)
lists targets).

### 7. Save and render

```json
{"tool": "music_project", "args": {"action": "save", "path": "out/quickstart.amusic"}},
{"tool": "music_render", "args": {"path": "out/quickstart.wav", "normalize": -1, "image": "out/quickstart.png"}}
```

### Try a change

1. Change `"bpm": 96` to `120` and run the file again.
2. Replace the drum pattern with a half-time feel: `"snare": "--------x-------"`.
3. With the sound libraries installed, swap the FM piano for a sampled grand piano:
   ```json
   {"tool": "music_channel", "args": {"action": "add", "name": "keys", "instrument": "sfz", "preset": "piano",
     "sample": "Salamander/SalamanderGrandPianoV3_44.1khz16bit/SalamanderGrandPianoV3.sfz", "volume": -6, "sends": {"verb": -10}}}
   ```
   or, with only the SoundFont, `"instrument": "soundfont", "preset": "piano"`.

## C. Rendering, exporting and reopening

| want | call |
|---|---|
| 24-bit WAV, peak at −1 dBFS | `music_render {path: "out/song.wav", bits: 24, normalize: -1}` |
| MP3 (or M4A if your ffmpeg has no MP3 encoder) | `music_render {path: "out/song.wav", mp3: true}` |
| one WAV per channel | `music_render {path: "out/song.wav", stems: true}` |
| a section only | `music_render {path: "out/chorus.wav", from_bar: 9, to_bar: 16}` |
| waveform + spectrogram | `music_render {..., image: "out/song.png"}` |
| compare with a finished track | `music_analyze {reference: "reference.wav"}` |
| MIDI out / in | `music_project {action: "export_midi", path: "out/song.mid"}` / `{action: "import_midi", path: "song.mid"}` |
| reopen later | `music_project {action: "open", path: "out/song.amusic"}` |
| render a saved project from the shell | `agent-music render out/song.amusic out/song.wav` |

`.amusic` files are plain JSON. Designed samples are stored as recipes inside them; bounced samples
are written next to the project file.

## D. Where to go next

- The other [examples](../examples/): `neon_tide.json` (sound design, sidechain, automation, a
  bar of 2/4), `first_light.json` (orchestra), `rise_again.json` and `kalinka_rock.json` (rock band on
  sampled instruments, tempo changes).
- [notation.md](../.claude/skills/agent-music/references/notation.md) — every notation feature:
  articulations, slides, triplets, repeats, layered voices, modifiers (arpeggio, strum, ratchet).
- [engine.md](../.claude/skills/agent-music/references/engine.md) — every tool action, signal flow,
  project samples, render and analysis options, the SFZ libraries and their ranges.
- [mixing.md](../.claude/skills/agent-music/references/mixing.md) and
  [sound-and-mix.md](../.claude/skills/agent-music/references/sound-and-mix.md) — gain staging,
  buses, EQ and compression habits, target numbers by genre.
- [SKILL.md](../.claude/skills/agent-music/SKILL.md) — the workflow the agent follows.
