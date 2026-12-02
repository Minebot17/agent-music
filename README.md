# agent-music

[![CI](https://github.com/Minebot17/agent-music/actions/workflows/ci.yml/badge.svg)](https://github.com/Minebot17/agent-music/actions/workflows/ci.yml)
[![License: MIT](https://img.shields.io/badge/license-MIT-blue.svg)](LICENSE)
[![MCP](https://img.shields.io/badge/MCP-stdio%20server-8A2BE2)](https://modelcontextprotocol.io)

**A headless, pattern-based DAW for AI agents.** One small native binary that is an
[MCP](https://modelcontextprotocol.io) server and an offline multi-core renderer: channel rack →
patterns → playlist → mixer → WAV. No window, no audio device — an agent (Claude Code, Claude
Desktop, Cursor, VS Code, Codex or any MCP client) writes notes as text, renders the song and
"listens" through a written analysis of the result.

```
agent  ──MCP──▶  agent-music  ──▶  song.wav · song.m4a/mp3 · stems · spectrogram.png · song.mid · song.amusic
                 (2 MB binary, ~4 MB RAM idle)  ▲
                       sounds/ (.sfz, .sf2) ────┘  recorded instruments, read on demand
```

*Русская версия: [README.ru.md](README.ru.md).*

## Highlights

- **Notes are text.** `"E2/8* E2* G2:5/4 r/8 [C3 E3 G3]/2"` for riffs and chords,
  `{"kick": "x---x---", "hat": "x-x-x-x-"}` for drums, Euclidean rhythms, triplets, slides, vibrato,
  swells. One call writes a whole section; replies report what was written and warn about bars that
  do not add up.
- **Real instruments.** Plays deeply sampled SFZ libraries (multi-microphone drum kits, a 16-layer
  grand piano, electric guitars and bass, a chamber orchestra, saxophones) and General MIDI
  SoundFonts — only the samples of the notes in use are loaded.
- **Electronic sound design.** Subtractive, FM, wavetable and granular synths; kicks, snares,
  risers and impacts designed from recipes inside the project; resampling, reversing, chopping.
- **A full mixer.** Buses, sends, sidechain, automation of any parameter, 29 effects (amp, EQ,
  compressor, multiband, limiter, convolution reverb with impulse responses, delay, chorus, tape,
  vinyl, stutter…).
- **Ears for an agent.** `music_analyze` reports LUFS, peaks, clipping, stereo correlation,
  spectrum balance, loudness per bar, a bars × frequency heatmap, per-channel levels and
  plain-language hints, and can compare the mix with a reference recording.
- **Fast, small and deterministic.** ~48× realtime on 16 threads with sampled instruments, streaming
  render with flat memory use, bit-identical output on any thread count, many projects per server.
- **Interoperable.** Standard MIDI import/export, projects are plain JSON (`.amusic`), a CLI that
  runs the same tool calls without any client.

## Quick start

You need [Rust](https://rustup.rs) and Git. Full instructions for Windows, macOS and Linux:
**[docs/INSTALL.md](docs/INSTALL.md)**.

```bash
git clone https://github.com/Minebot17/agent-music.git
cd agent-music
cargo build --release

# render an 8-bar demo that needs no downloaded sounds -> out/quickstart.wav
target/release/agent-music run examples/quickstart.json

# optional: download the recommended free instrument libraries (~1.1 GB)
scripts/fetch_sounds.sh                      # Windows: powershell -ExecutionPolicy Bypass -File scripts\fetch_sounds.ps1

# connect it to Claude Code (any MCP client works, see docs/INSTALL.md)
claude mcp add --scope user agent_music -- "$PWD/target/release/agent-music"
```

On Windows (PowerShell) the binary is `.\target\release\agent-music.exe`:

```powershell
claude mcp add --scope user agent_music -- "$PWD\target\release\agent-music.exe"
```

Then ask your agent something like *"Write a 1-minute lo-fi hip-hop beat at 80 bpm with a dusty
piano and render it to out/lofi.wav"*. In Claude Code, the bundled
[skill](.claude/skills/agent-music/SKILL.md) teaches the agent the workflow: plan the piece, write
patterns, arrange, analyse, fix the mix, render.

## Documentation

| guide | what is inside |
|---|---|
| [docs/INSTALL.md](docs/INSTALL.md) | installing Rust and building on Windows / macOS / Linux, sound libraries, connecting Claude Code, Claude Desktop, Cursor, VS Code, Codex, the Claude skill, updating, troubleshooting |
| [docs/GETTING_STARTED.md](docs/GETTING_STARTED.md) | your first track — with an agent, and by hand with a calls file, step by step |
| [sounds/CREDITS.md](sounds/CREDITS.md) | the sound libraries: authors, licences, sizes, how to install them |
| [.claude/skills/agent-music/](.claude/skills/agent-music/) | the agent skill and the full reference: [engine](.claude/skills/agent-music/references/engine.md), [notation](.claude/skills/agent-music/references/notation.md), [mixing](.claude/skills/agent-music/references/mixing.md), [sound and mix](.claude/skills/agent-music/references/sound-and-mix.md), [rock](.claude/skills/agent-music/references/rock.md) |
| [CONTRIBUTING.md](CONTRIBUTING.md) | building, testing and the code layout |

## Tools

| tool | what it does |
|---|---|
| `music_project` | create / open / save / info, bpm, tempo map (accelerando), time signature and meter map, swing, MIDI import and export, undo / redo, close |
| `music_channel` | instruments: `sfz` (sampled libraries), `soundfont` (General MIDI bank), `synth`, `fm`, `wavetable`, `granular`, `sampler` and `kit` (project samples), synthesized `guitar` / `drums` / `piano`; presets, parameters, fx chain, sends |
| `music_pattern` | write notes (melody strings, step rows with Euclidean rhythms, raw notes, layered voices), per-note slides / vibrato / swells, view as a text piano roll, copy, transform with modifiers (arpeggio, strum, ratchet, legato, pedal, voicings, velocity ramps…) |
| `music_song` | arrange patterns on the bar timeline (`sequence` or free `clips`), layering, transpose, per-clip channel filter |
| `music_mixer` | faders, pan, mute / solo, buses (bus → bus) and sends, 29 effects: `amp eq compressor multiband limiter transient gate sidechain duck reverb shimmer convolver delay reverse chorus phaser flanger tremolo autopan wah filter drive tape vinyl bitcrush exciter pitch stutter stereo` |
| `music_automation` | any numeric parameter, fader, pan or send level over time |
| `music_sample` | project-only sounds: design from a recipe (layered oscillators / noise, envelopes, filter sweeps, effects), bounce part of the song, import, edit (trim, pitch, speed, reverse, fades) |
| `music_analyze` | render in memory and describe the sound; `reference=<file>` compares it with a finished recording |
| `music_render` | WAV 16 / 24 / 32-bit float, normalize, stems, MP3 / M4A via ffmpeg, spectrogram PNG |
| `music_theory` | scales, chords, roman-numeral progressions → notation tokens |
| `music_batch` | many calls in one round trip |

### Notation in one minute

```
"E2/8* E2* G2:5/4 r/8 [C3 E3 G3]/2 | D3:min/1"
```
pitch or drum name · `/8` note value (sticky, `.` dotted, `t` triplet) or `=1.5` beats · `r` rest ·
`~` tie · `@100` velocity · `!` accent `?` ghost `*` palm mute `'` staccato · `^-2` slide in `&35`
vibrato `<` crescendo `>` diminuendo · `E2:5` / `[E2 B2 E3]` chords · `( … )x4` repeats · `|` bar
lines that are checked.

```json
{"kick": "x---x---x---x---", "snare": "----X-------X---", "hat": "x-x-x-x-x-x-x-x-"}
```
step rows: `x` hit, `X` accent, `o` ghost, `1-9` velocity, `~` extend, `"E(5,16)"` a Euclidean
rhythm; short rows tile to the pattern length. Full reference:
[notation.md](.claude/skills/agent-music/references/notation.md).

### Sounds made inside a project

```json
{"tool": "music_sample", "args": {"action": "design", "name": "kick", "recipe": {"length": 0.45, "drive": 0.3, "layers": [
  {"wave": "sine", "freq": 48, "pitch_from": 220, "pitch_time": 0.06, "decay": 0.4},
  {"wave": "noise", "filter": "hp", "cutoff": 3000, "decay": 0.015, "level": 0.25}]}}}
```
The recipe is stored in the project file and rendered on demand; the reply describes the sound
(length, peak, spectral centroid). `instrument: "kit"` maps drum names to such samples,
`"sampler"` plays one pitched (or looped into a pad), `"granular"` turns it into a cloud.

## Examples

Each example is a list of tool calls (`[{"tool": ..., "args": {...}}, ...]`) that builds and renders
a complete piece into `out/`. Run one with `target/release/agent-music run <file>` or over real MCP
with `python scripts/mcp_client.py <file>`.

| example | what it is | needs |
|---|---|---|
| [quickstart.json](examples/quickstart.json) | 8 bars of synth-pop, the tutorial piece | nothing |
| [neon_tide.json](examples/neon_tide.json) | 40 s of synthwave built only from sounds designed inside the project, sidechain pumping, a bar of 2/4 | nothing |
| [rise_again_synth.json](examples/rise_again_synth.json) | one minute of symphonic hard rock on synthesized instruments (chiptune-like) | nothing |
| [first_light.json](examples/first_light.json) | an orchestral cue | `orchestra` |
| [rise_again.json](examples/rise_again.json) | the same rock piece on recorded drums, piano, guitars and bass, SoundFont strings | `soundfont drums piano` + guitar / bass ¹ |
| [kalinka_rock.json](examples/kalinka_rock.json) | a rock arrangement of the folk song "Kalinka" (public domain) with an accelerating tempo; generated by [scripts/kalinka_gen.py](scripts/kalinka_gen.py) | `soundfont drums piano` + guitar / bass ¹ |
| [list_sounds.json](examples/list_sounds.json) | lists the libraries the engine can find | — |

¹ library names are those of `scripts/fetch_sounds.sh`; the METAL-GTX guitar and Standard Bass
libraries are a manual download, see [sounds/CREDITS.md](sounds/CREDITS.md#manual-downloads).

## Sound libraries

Recorded instruments live in `sounds/` and are not part of the repository.
`scripts/fetch_sounds.sh` / `scripts/fetch_sounds.ps1` downloads them;
[sounds/CREDITS.md](sounds/CREDITS.md) lists authors, licences and sources.

| library | licence | used for |
|---|---|---|
| MuseScore General (216 MB) | MIT | General MIDI SoundFont: everything not covered below |
| MuldjordKit (347 MB) | CC-BY-4.0 | multi-microphone rock drum kit |
| Salamander Grand Piano V3 (1.2 GB) | CC-BY-3.0 | grand piano, 16 velocity layers |
| VSCO-2 CE (3.1 GB) | CC0 | chamber orchestra: strings, brass, woodwinds, harp, timpani, mallets |
| MTG Solo Saxophones, Weresax, War Tuba, Kay banjo, Virtuosity Drums | CC-BY-4.0 / CC0 / GPL-3.0 | saxophones, tuba, banjo, a jazz drum kit |
| EMT 140 plate, Voxengo impulse responses (34 MB) | CC-BY / free | convolution reverb |
| METAL-GTX, Standard Bass V2 by Unreal Instruments (1.5 GB) | free, no redistribution | electric guitar and bass (manual download) |

Any other SFZ library or General MIDI SoundFont can be dropped into `sounds/`. Without libraries
the synths, designed samples and the synthesized `guitar` / `drums` / `piano` still work — the
last three sound like a chiptune. **Music rendered with CC-BY libraries must credit their authors**;
the credit lines are in [sounds/CREDITS.md](sounds/CREDITS.md).

## How it is built

| goal | how |
|---|---|
| comfortable for an agent | notes are text, one `tracks` call writes a whole section, every reply reports what was written and warns about notation that does not fit, errors list the valid names and ranges, `music_batch` sends many calls in one round trip |
| the agent cannot hear | `music_analyze`: LUFS, peak, clipping, stereo correlation, spectrum share per band, loudness of every bar, a bars × frequency heatmap, level of every channel, plain-language hints, optional waveform + spectrogram PNG |
| low RAM, many instances | sample libraries are never loaded whole — only the samples of the notes that are played, and only as far as each note lasts; streaming render in 16k-frame chunks (memory does not grow with song length); the thread pool is created on the first render |
| multi-core | per chunk every channel (instrument + fx chain) renders on its own core; buses / master / output of chunk *k* overlap with the channels of chunk *k+1*; analysis and file writing run on their own thread; different projects on one server render concurrently |
| reproducible | deterministic engine: the same project gives bit-identical audio with 1 or 16 threads |

Measured on a 16-thread desktop CPU with the example song (60 s, 8 channels, 1 bus, 1,787 notes):

| | sampled (`rise_again.json`) | synthesized only (`rise_again_synth.json`) |
|---|---|---|
| idle server (after `initialize`) | 3.9 MB | 3.8 MB |
| project loaded | 8 MB | 6 MB |
| peak while rendering | 231 MB (of 3.3 GB of libraries on disk) | 9 MB |
| render, 16 threads | 1.3 s (≈ 48× realtime; 1.6–1.9 s the first time, while samples are read) | 0.65 s |

Three projects rendering at once on one server finish in about the time of one and a half.

### Command line

```
agent-music                          # MCP server on stdio (what MCP clients start)
agent-music --threads 4              # cap render threads (or AGENT_MUSIC_THREADS=4)
agent-music run calls.json           # run [{tool, args}, ...] without a client
agent-music render song.amusic out.wav
agent-music tools                    # print the tool schemas
```

Environment: `AGENT_MUSIC_THREADS` (render threads), `AGENT_MUSIC_SOUNDFONT` (default `.sf2`).
Libraries are looked up in `./sounds` and in a `sounds/` folder next to the binary (up to four
levels up, so `target/release/agent-music` finds the repository's `sounds/`).

### Layout

```
src/main.rs        MCP stdio loop, project registry (one worker thread per project), CLI
src/schema.rs      tool schemas and server instructions
src/tools.rs       tool handlers, text views, undo
src/notation.rs    melody / step / raw parsers, scales, chords
src/modify.rs      note modifiers (arpeggio, strum, ratchet, legato…), Euclidean rhythms
src/project.rs     data model (plain serde structs; a project file is JSON), tempo and meter maps
src/samples.rs     project samples: recipe synthesis, edits, cache
src/midi.rs        standard MIDI file import and export
src/render.rs      scheduler, chunked parallel render pipeline, automation, bus routing, sidechain keys
src/inst/          sfz, soundfont, synth, fm, wavetable, granular, sampler + kit, guitar, drums, piano
src/fx.rs, fx2.rs  the effects
src/conv.rs        convolution with impulse responses (zero latency, partitioned FFT)
src/analyze.rs     loudness, spectrum, per-bar statistics, hints, reference comparison, PNG
src/params.rs      table-driven parameters: validation, catalogs, presets, automation targets
scripts/           mcp_client.py (minimal MCP client), fetch_sounds.sh / .ps1, kalinka_gen.py
examples/          complete pieces as lists of tool calls
.claude/skills/    the agent skill and the reference documentation
```

## Limits

No vocals and no audio input; no VST plugins. The SFZ and SoundFont 2 players cover the common
subset of both formats (no live controllers, no legato scripts, no `.sf3`). MIDI import / export
carries notes, tempo and meter only. MP3 needs an ffmpeg with a working MP3 encoder (otherwise AAC
`.m4a` is written). Tempo-synced effects follow the first tempo of a tempo map.

## Contributing

Issues and pull requests are welcome — see [CONTRIBUTING.md](CONTRIBUTING.md).

## License

The code is released under the [MIT License](LICENSE). The sound libraries are not part of this
repository and keep their own licences ([sounds/CREDITS.md](sounds/CREDITS.md)).
