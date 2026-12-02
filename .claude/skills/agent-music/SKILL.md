---
name: agent-music
description: Compose, arrange, mix and render original instrumental music with the headless Agent Music DAW (agent_music MCP server, tools music_*). Use when the user asks to write, produce or render a song, track, beat, riff, loop, jingle, soundtrack, sound effect or stems, to make music "in the style of" a band or genre (rock, orchestral, electronic, lo-fi, folk...), to design drum or synth sounds, to import or export MIDI, or to open/edit an .amusic project. Output is a WAV (plus MP3/M4A, stems, spectrogram, MIDI) and an editable project. Real instruments are played from sampled SFZ libraries and a SoundFont bank; no GUI, no audio device.
---

# Agent Music composing

Revision 7 · agent-music 0.1 · 2026-12-02 (adds the mandatory mix pass, written while mixing an
orchestral cue). Built while producing `examples/rise_again.json`
(symphonic hard rock), `examples/kalinka_rock.json` (a folk tune arranged for a rock band with an
accelerating tempo), `examples/neon_tide.json` (synthwave made only of sounds designed inside
the project) and `examples/first_light.json` (an orchestral cue); the pitfalls below are the ones
that actually happened.

How the sound got to "all good now", by the listener's ear: fully synthesized instruments were
rejected as "8-bit, sandy"; a General MIDI SoundFont was "better, but the piano is synthetic and the
drums are flat"; deeply sampled SFZ libraries for drums, piano, guitars and bass were accepted.
Start from that last setup. Everything added in revision 6 (orchestral and wind libraries, the FM /
wavetable / granular synths, designed samples, the new effects) has been checked by measurement
only — nobody has listened to it yet, so say so when you use it. The same holds for the mix pass
of revision 7: its targets come from measurements of one orchestral cue.

Agent Music is a pattern-based DAW without a screen: **channels** (instruments with their own fx)
→ **patterns** (notes for several channels) → **song** (patterns on a bar timeline) → **mixer**
(buses, master) → **render**. You cannot hear the result. `music_analyze` is your ears: read it
after every meaningful change and believe it over your expectations.

Deliver a WAV, the saved `.amusic` project, and the list of calls that built it, unless the user
asks for something else. Write original music: "in the style of X" means X's tempo range, tuning,
instrumentation, form and production habits — never a known riff, melody or chord-for-chord copy.

**Arranging an existing tune** (a folk song, a classical theme) is a different job: first make sure
the tune is in the public domain, then get its notes from a score — do not write a famous melody
from memory. For "Kalinka" the refrain was remembered correctly and the verse was not (it is in the
relative major); a 1.5 KB MIDI of the melody settled it. Ask before downloading a reference file;
`music_project import_midi` turns it into channels and patterns you can read with
`music_pattern get`. Keep the original bar lines and pickups when you re-bar it.

## Set up the engine

Tools are `music_project`, `music_channel`, `music_pattern`, `music_song`, `music_mixer`,
`music_automation`, `music_sample`, `music_analyze`, `music_render`, `music_theory`, `music_batch`
(prefixed `mcp__agent_music__` in Claude Code). Create your own project and pass its `project_id`
on every call when other agents may share the server: calls on one project run in order, different
projects render in parallel.

If the tools are not connected, or the connected server is older than this revision (no
`music_sample` tool: the session started before the last rebuild), the same engine works from the
shell — build once with `cargo build --release`, then either `python scripts/mcp_client.py
calls.json` (real MCP over stdio) or `target/release/agent-music run calls.json`. `calls.json` is
`[{"tool": ..., "args": {...}}, ...]`; keep it next to the project so the piece can be rebuilt. See
[references/engine.md](references/engine.md) for every action, the catalog calls and the CLI.

**Outside the agent-music repository** (when this skill is installed for every project): the
engine, the sound libraries and the examples live in the folder where agent-music was cloned —
`<repo>` below. Paths in this skill such as `examples/…`, `scripts/…` and `sounds/CREDITS.md` are
relative to that folder. If the `music_*` tools are not connected in the current project, run
`<repo>/target/release/agent-music run <calls.json>` (`agent-music.exe` on Windows) from the folder
where the output should land (`python <repo>/scripts/mcp_client.py <calls.json>` does the same
over MCP). The server is usually registered for all projects as `agent_music`
(`claude mcp add --scope user agent_music -- <repo>/target/release/agent-music`); if the tools are
missing, the session predates the registration or the binary was not built - say so.
Library paths like `MuldjordKit/…` need no prefix: the engine finds `sounds/` next to its own
build. Output paths are relative to the folder the server was started in.

Ask the engine instead of guessing: `music_channel(action="catalog", instrument="fm")`,
`music_channel(action="catalog", instrument="sfz", sample="<library>")` (its range and
articulations), `music_mixer(action="catalog", fx="amp")`, `music_sample(action="help")`,
`music_pattern(action="modifiers")`. Wrong names and out-of-range values are errors that list the
valid ones; nothing is silently clamped.

## Decide before writing a note

In a few lines:
- **key, tempo, meter** and the feel (straight, half-time, swing); if the tempo moves, a
  `tempo_map` on the project: `[[bar, bpm], ...]`, linear between points, so
  `[[1, 96], [5, 96], [9, 140]]` holds 96 for four bars and then accelerates to 140; two points
  0.01 bar apart are a sudden change. A section in another meter is a `meter_map`
  (`[[9, "3/4"], [13, "4/4"]]`) plus patterns written with their own `time_signature`.
  Tempo-synced effects follow the first tempo only, so give a delay a `time_ms` instead of beats;
- **form with a bar budget**: `bars = seconds × bpm / (60 × beats_per_bar)`. One minute at 144 bpm
  in 4/4 is 36 bars. Make the last bar a held chord: the ring-out after it is the `tail`
  (render `tail=<s>` caps it, so total length ≈ song length + tail);
- **the palette**: which instrument plays each role and from which tier (see Sound). Decide it
  from what the genre needs, then check that the library exists and what its range is;
- **who plays what in each section**: the dynamics of the piece are decided here, by how many
  channels play and how busy they are, not later in the mix;
- **one hook** (riff or melody) that returns, and where the loudest moment is;
- **the harmony** — `music_theory(action="progression", key="D minor", numerals="i VI III VII")`
  returns chord tokens ready to paste into notation.

## Build order

1. `music_project create` (bpm, time_signature; `meter_map` now if the meter changes).
2. Project samples, if the piece needs designed sounds (`music_sample design`).
3. Buses first (`music_mixer add_bus`, e.g. a reverb with `mix: 1`, a drum bus), then channels with
   their fx and sends — a send to a bus that does not exist is an error.
4. One pattern per section, all channels in it (`music_pattern set`, `bars` given explicitly). Read
   the reply: it reports notes and beats per track and **warns when notation does not fill or
   overflows the pattern, or a bar line is misplaced**. Fix every warning before going on.
5. `music_song set sequence=[...]`, then `music_song view`: a timeline of patterns and note density
   per channel per bar. Check the form there.
6. Rough balance → `music_analyze` → fix → repeat (next section). This only keeps the piece from
   clipping while you compose; it is not the mix.
7. **The mix pass — mandatory** (section "Mix before you deliver"). Do not render the deliverable
   before it is done.
8. `music_project save`, `music_render`.

Send bulk work through `music_batch`: it stops at the first failing call and says which one.

## Notation in one screen

```
"E2/8* E2* G2:5/4 r/8 [C3 E3 G3]/2 | D3:min/1"     melody string for one channel
```
- pitch `E2 F#3 Bb1` (C4 = middle C) or a drum name on a drums channel; `r` rest; `~` tie;
- `/8` note value, sticky (`/4.` dotted, `/8t` triplet) or `=1.5` beats; `@100` velocity, sticky;
- after a note: `!` accent, `?` ghost, `*` palm mute (guitar), `'` staccato;
- expression after a note: `^-2` slide / bend in from two semitones below, `&35` vibrato (cents),
  `<` crescendo, `>` diminuendo — `"A4/2^-2&40 C5/2< | E5/1>"`. This is what makes a lead guitar,
  a violin or a sax line sound played rather than typed;
- chords `E2:5` (power chord), `:min :maj :sus4 :min7 …`, or `[E2 B2 E3]`; `( … )x4` repeats;
- `|` changes nothing but is checked — write bar lines, they catch counting mistakes.

Drums are step rows, 16ths by default, tiled to the pattern length:
`{"kick":"x---x---x---x---","snare":"----X-------X---","hat":"x-x-x-x-x-x-x-x-"}` — `x` hit,
`X` accent, `o` ghost, digits `1-9` velocity, `~` extend; `"E(5,16)"` writes a Euclidean rhythm.
A track may be a **list of voices**:
`[ {step rows}, "r/1 | r/2 tom_hi/16 tom_hi tom_lo tom_lo tom_floor tom_floor ..." ]` is a beat plus a
fill; `["right hand", "left hand"]` is two piano voices.

**Modifiers** turn plain notes into played ones (`music_pattern transform`, or as arguments of
`copy`): `arp` (block chords → arpeggio), `strum` (guitar / harp chords), `voicing` (drop2, spread),
`octave_double`, `ratchet` (rolls), `thin`, `swing`, `legato`, `pedal` (piano sustain),
`velocity_ramp` (build-ups), `vibrato` / `slide` / `shape` on all long notes. Write block chords
once, `copy` them with `arp` for the next section. Full grammar, modifiers and counting tricks:
[references/notation.md](references/notation.md).

## Sound

The listener hears the tier of a sound at once:

1. **`sfz`** — deeply sampled libraries in `sounds/` (velocity layers, round robins, several
   microphones). Use it whenever a library exists for the instrument.
   `music_channel(action="catalog", instrument="sfz")` lists what is installed; with
   `sample=<library>` it shows the range and the articulations.
2. **`soundfont`** — a General MIDI bank: hundreds of recorded instruments of "good MIDI playback"
   quality. Use it for what no sfz library covers; its piano sounds synthetic and its drum kits
   flat (one sample per piece, mono).
3. **electronic** — `synth` (subtractive), `fm`, `wavetable`, `granular`, and designed samples
   (`music_sample` → `sampler` / `kit`). These are the right tools for electronic music and sound
   effects, where nobody expects a recording.
4. **`guitar` / `drums` / `piano`** — synthesized imitations of real instruments; a last resort,
   a song made of them sounds like a chiptune.

If a catalog call says a library or bank is `NOT AVAILABLE`, tell the user what is missing (see
[references/engine.md](references/engine.md)) instead of quietly dropping a tier.

**The band** (accepted by ear):
- **drums**: `sfz`, `preset: "big_drum_kit"`,
  `sample: "MuldjordKit/DrumGizmo/MuldjordKit/Stereo/DrumGizmo MuldjordKit.sfz"`. Same drum names
  as always; pieces the kit lacks fall back to the nearest one. `room` / `overhead` / `close` (dB)
  balance the microphones — more room is the cure for "flat" drums — and `humanize` varies force
  and timing per hit.
- **piano**: `sfz`, `preset: "piano"`,
  `sample: "Salamander/SalamanderGrandPianoV3_44.1khz16bit/SalamanderGrandPianoV3.sfz"`; in a dense
  mix narrow it with `params: {"width": 0.7}`.
- **rock guitars**: `sfz`, `sample: "UnrealInstruments/UI_METAL-GTX/Programs/01-METAL-GTX Full.sfz"`, **into an `amp` fx** (the library is a dry direct
  recording: dark and thin until an amp distorts it). Rhythm: `preset: "rhythm_guitar"`,
  `params: {"mute_keyswitch": 20}` so that `*` notes play the palm-mute articulation; every sample
  has a different take on each side, so the channel is double-tracked by itself and a stereo
  correlation near 0 is correct. Lead: `preset: "lead_guitar"` (one take, centred) + `amp:lead`,
  with `^` bends and `&` vibrato on the long notes.
- **bass**: `sfz`, `preset: "bass_guitar"`, `sample: "UnrealInstruments/Ui_Standard_Bass_V2/Standard_Bass_V2_KSOP/#Standard_Bass_V2_KSOP.sfz"`,
  `params: {"mute_keyswitch": 27}`, into `amp:bass` with more drive than usual — a direct bass is
  almost a pure fundamental until the amp adds harmonics.
- other articulations (slides, harmonics, up-strokes…) are keyswitches: `catalog instrument=sfz
  sample=…` lists them by name; choose one for the whole channel with `params: {"keyswitch": N}`.

**Winds and more** (installed, measured, not yet listened to):
- **saxophones**: `sfz`, `sample: "MTG_SoloSax/MTG Solo Saxophones/MTG Alto Sax.sfz"` (also
  `Soprano`, `Tenor`, `Baritone`), `params: {"gain": 10}` — they are quiet. Sounding ranges:
  soprano G#3–E6, alto C#3–A5, tenor G#2–E5, baritone C2–A4. Velocity above 100 switches to the
  forte recordings. `Weresax/Programs/Sax.sfz` is a rougher, louder alto.
- **tuba / low brass**: `sample: "WarTuba/Programs/2-solo-poly.sfz"` (or `6-trio-poly.sfz` for a
  section), D#1–E4; `params: {"keyswitch": 26}` for sustained notes, the default 25 is staccato.
- **banjo**: `sample: "Kay5StringBanjo/FS KayBanjo (release mw1).sfz"`, C3–E6; `strum` its chords.
- **jazz drums**: `sfz`, `preset: "drum_kit"`, `sample: "VirtuosityDrums/Programs/01-basic-kit.sfz"`,
  `params: {"gain": 8}` — a club kit played with sticks (ride, cross-stick, pedal hat); softer
  and drier than the rock kit. Use it for jazz, funk, lo-fi and acoustic styles.
- **orchestra** — VSCO-2 CE, 75 patches named `VSCO2CE/<Instrument><Articulation>.sfz`:
  - strings: `ViolinEns`, `ViolaEns`, `CelloEns`, `Contrabass`, solo `SViolin`; articulations
    `SusVib`, `Trem`, `Spic` (short bow), `Pizz`. The `-KS` patch of each holds them all: sustain
    by default, and with `params: {"mute_keyswitch": 38}` (cellos and basses: 86 / 87) notes
    flagged `*` play spiccato — long lines and a short ostinato on one channel;
  - brass: `TrumpetSus` / `TrumpetStac`, `FHornSus` / `FHornStac`, `TromboneSus` / `TromboneStac`,
    `TubaSus` / `TubaStac`; woodwinds: `FluteSusVib`, `PiccoloSus`, `OboeSusVib`, `ClarinetSus`,
    `BassoonSus` (each with a `Stac` twin);
  - `Harp`, `Timpani`, `TimpaniRolls`, `Glockenspiel`, `Xylophone`, `Marimba`, `TubularBells`,
    `OrganLoud` / `OrganQuiet`, `UprightPiano`, `GM-StylePerc`.
  Ranges and levels differ per patch (see the table in references/engine.md); levels by up to
  20 dB, so expect `gain` 6–12 on oboe, trombone, harp and timpani rolls. Without the library use
  the `soundfont` presets below and say so.

**Everything else recorded** — `soundfont`: presets `strings`, `slow_strings`, `violin`, `cello`,
`choir`, `brass`, `trumpet`, `french_horn`, `flute`, `harp`, `timpani`, `organ`, `nylon_guitar`,
`clean_guitar`… or `patch="<name in the bank>"` for any of its hundreds of sounds. Without the
guitar libraries: `rock_guitar` / `lead_guitar` / `bass_pick` into an `amp`; never a bank's
pre-distorted guitar patches for chords. Its drum kits (`power_drums`, `jazz_drums`,
`orchestral_percussion`) only when no sfz kit fits the style.

**Electronic**:
- `synth`: `saw_lead`, `supersaw`, `pad`, `synth_bass`, `sub_bass`, `pluck`, `bell`, `noise_riser`.
- `fm`: `epiano`, `bell`, `marimba`, `vibes`, `fm_bass`, `growl_bass`, `brass`, `organ`, `glass_pad`,
  `clav` — bright attacks that mellow; velocity changes the tone.
- `wavetable`: `evolving_pad`, `vocal_pad`, `pwm_strings`, `wobble_bass`, `digital_lead`,
  `sweep_pluck`, `glass_bells` — timbres that move; automate `<channel>.position`.
- `granular`: `freeze_pad`, `shimmer`, `stretch`, `texture`, `glitch` over any sample.
- designed drums: `music_sample design` a kick, snare, clap and hats, then
  `music_channel add instrument=kit kit={"kick": "my_kick", …}` — an electronic kit that belongs
  to this track only. The same tool makes risers, impacts, lasers and tones, and `bounce` turns a
  part of the song itself into a sample to reverse, pitch or granulate. Recipes:
  [references/sound-and-mix.md](references/sound-and-mix.md), "Designing a sound".

Sampled instruments come at very different levels (a piano note is ~15 dB quieter than a guitar
note, the saxophones need `gain: 10`): expect faders from −12 to +2 dB and check `channels` in the
analysis. Music rendered with CC-BY libraries must credit their authors: copy the lines from
`sounds/CREDITS.md` into your report.

## Palettes that work

| genre | palette | what makes it sound right |
|---|---|---|
| rock, metal | sfz drums, rhythm + lead guitars, bass; piano / strings on top | amp settings from sound-and-mix.md; palm mutes; dynamics by arrangement |
| orchestral, soundtrack | sfz string sections, brass, woodwinds, timpani, harp; piano | each line in the instrument's real range; `legato` + `<` `>` on long notes; a hall `reverb` bus on everything; no compressor on the master beyond a gentle limiter |
| synthwave, electronic | designed `kit`, `fm` bass and keys, `wavetable` / `synth` pads, risers and impacts | `sidechain` from the kick on bass and pads; filter and `position` automation; a riser into every new section |
| lo-fi, chillhop | piano or `fm:epiano`, soft designed kit or brushed soundfont drums, bass | `tape:worn` on the music bus, `vinyl` on the master, `swing` 0.5 on hats, everything quiet and dull on purpose |
| jazz, funk | sfz piano, saxophones, bass, the Virtuosity jazz kit | `swing`, `strum` on chords, `&` vibrato and `^` scoops on the sax, `wah` / `phaser` on keys |
| folk, acoustic | banjo, soundfont nylon / steel guitar, strings, light percussion | `strum`, `arp mode=played`, room reverb |
| ambient | `granular` over a bounced chord, `wavetable:evolving_pad`, `shimmer` reverb | no drums, slow automation, 60–80 bpm, long tails |

## Listen by numbers

`music_analyze` after each change. Read, in this order:
1. `hints` — clipping, too quiet/loud, muddy, harsh, thin, silent channels. Hints describe a full
   mix; on a solo render ("channels": ["gtr"]) "thin" and "dull" are expected.
2. `bar_rms_db` — the loudness of every bar. It must draw the form you planned: quiet intro, verse
   below chorus, a visible dip for a break. A flat line from start to end means the arrangement or
   the master chain is flattening the song.
3. `channels` — rms/peak per channel. In a dense rock mix drums, rhythm guitars and bass sit within
   about 3 dB of each other, the melody at or just under them, pads and doubles 4–10 dB lower.
4. `spectrum_share` and `spectrum_by_bar` — where the energy is, per band and per bar.
5. `lufs`, `peak_db`: finish around −14…−9 LUFS (louder for rock/EDM, quieter for acoustic and
   orchestral: −18…−14) with a `limiter` last on the master and no clipped samples.

To judge the arrangement itself, bypass the master dynamics
(`music_mixer set_fx strip=master fx=limiter bypass=true`, same for the compressor) and analyze
again: the pre-master peak should be near 0 dB or below and verse/chorus should differ by 3–5 dB.
Use `from_bar`/`to_bar` and `channels=[...]` to listen to one section or one instrument, and
`image="x.png"` for a waveform + spectrogram you can look at.

If the user names a recording they want to sound like and has the file,
`music_analyze(reference="<file>")` reports the difference per band, in loudness, dynamics and
width. Fix differences of 3 dB and more. It measures balance only.

## Mix before you deliver

**Mandatory for every piece you hand over.** Empty `hints`, a sane LUFS and no clipping do not mean
the piece is mixed: the rough mix of `iskhod_theme` had all three, and its reverb was inaudible,
three families of instruments sat in one band, the low end leaned to one side and the opening was
at −42 dB. The only exception is a sketch the user asked for as a draft — then call it a rough mix
in your report.

The pass, in this order (procedure, starting values and the measurements behind them:
[references/mixing.md](references/mixing.md)):

1. **Freeze the notes; keep the rough mix** (`*_premix.amusic` and its render) for comparison.
2. **Diagnose** with the limiter bypassed: the whole piece, the loudest and a quiet section, and
   one solo analysis per family (`channels=[...]`) in the loudest section — which families stack in
   one band, who is louder than the tune, left against right, the pre-master peak. Measure the
   reverb: analyze, mute the reverb bus (`music_mixer set strip=hall mute=true`), analyze again.
3. **Buses and EQ**: one bus per family; high-pass every channel that is not the bass; cut each
   family where they stack (the supporting ones more); then lift presence and air.
4. **Balance per section**: the tune leads, harmony 3–4 dB under it, pads and drones 5–10 dB;
   an instrument that changes role gets volume automation at the section border.
5. **Space**: depth is the send level (far −2…−4 dB, near −8…−10, bass almost dry); keep lows and
   mud out of the tail; measure the reverb again — 6–9 dB under the dry sound for ambient and slow
   orchestral music, 9–13 dB for tutti and ballads, 14 dB or more for dense rock and electronic.
6. **Panorama**: seat the families, keep bass instruments near the centre, `stereo {bass_mono: 120}`
   on the master; left and right within ±1 dB, `stereo_correlation` 0.2–0.8.
7. **Dynamics of the whole piece**: the first bar audible (above about −36 dB rms), quiet sections
   8–12 dB under the climax; ride `master.stereo.gain` with automation instead of compressing.
8. **Master**: trim so the pre-limiter peak is −2…0 dBFS, then a limiter with 1–3 dB of gain.

Done when the checklist at the end of mixing.md passes. Report the numbers before and after, and
that the mix was judged by measurement, not by ear.

## Pitfalls that cost time

- **Numbers do not hear timbre.** The first version of the example passed every measurement
  (LUFS, spectrum, dynamics) and still sounded like a chiptune, because every instrument was
  synthesized; the second, on a General MIDI bank, still had a "synthesized" piano and "flat"
  drums. Loudness and balance can be judged from the analysis; realism cannot. Use the best tier
  available for every instrument, say plainly what is sampled and what is synthesized, and ask the
  listener which instrument sounds wrong instead of guessing.
- **A library plays only its own range.** A note above or below it is silent, and the only sign is
  a low note count or level in `channels`. Check `catalog instrument=sfz sample=…` first; a tuba
  line written in octave 4 or a flute line in octave 3 is a wrong instrument choice, not a bug.
- **Short and long notes are different articulations.** Orchestral and wind libraries record
  them separately (`…Sus` / `…Stac`, or keyswitches). Pick the patch for the part; a part that
  needs both uses a `-KS` patch with `mute_keyswitch` (then `*` = the short one) or two channels.
- **An orchestra is balanced by seating and register, not by faders alone.** In `first_light` the
  first render had violins and harp peaking above 0 dB and the oboe solo 20 dB under them: set
  each section from a solo analysis, pan them like a stage (violins left, cellos right, basses
  and tuba near the centre, winds centre), send everything to one hall, and keep the master to a
  limiter with little gain.
- **High-gain guitars have no dynamics.** Distortion makes palm mutes as loud as open chords.
  Contrast comes from who plays, from `*` mutes with gaps, and from `music_automation` on
  `<channel>.volume` per section — not from velocity.
- **Count beats, then trust the reply.** A melody string shorter than the pattern is silently
  followed by silence unless you read the `warnings`.
- **Bass octave.** Octave 1 (D1 = 37 Hz) is mostly sub; doubling the guitars' lowest notes in
  octave 2 gives a low end that survives small speakers. Check the `sub` share.
- **Big piano chords peak far above their rms.** Keep to 4–6 notes around `@80`.
- **Designed samples are full-scale.** A sample is normalized to −1 dBFS; a kit or a chord of
  sampler notes sums far above that. Start those faders at −8…−10 dB.
- **Drums bury everything in electronic mixes.** A designed kick is all sub and bass: in
  `neon_tide` the first balance had the drums 10 dB over the music and 60 % of the energy under
  150 Hz. Set the kit first, then bring bass, keys and pad to within ~3 dB rms of it.
- **Everything at once is not "big".** A section sounds bigger when the one before it is smaller: a
  beat of full-band silence before the chorus and a bar of thinner texture do more than gain.
- **Reverb belongs on a bus** (`mix: 1`) fed by sends, so one tail glues the band and the low end stays dry.
  For a recorded plate or a modelled concert hall instead of the algorithmic `reverb`, put a
  `convolver` on the bus (`file: "emt140/emt_140_medium_3.wav"`, `"voxengo/Scala Milan Opera Hall.wav"`;
  the list is in `music_mixer catalog fx=convolver`). It renders several times slower, so use one or two.
- **The master chain hides problems.** A limiter pushed past ~4 dB of `gain` gives a flat
  `bar_rms_db` and a "crushed" hint; fix the balance, not the limiter.
- **Clean numbers are not a mix.** No hints, −17 LUFS and no clipping described a mix whose hall
  changed the level by 0.3 dB when muted and whose choir, brass and organ all sat at 400–1000 Hz.
  Hints look at the whole signal; masking, depth and seating show only in family solos and in the
  mute test of the mix pass.
- **A reverb is quieter than its numbers.** Sends of −3…−6 dB into a hall bus at −4 dB put the
  tail 11 dB under the dry sound. Measure it (mute the bus, compare `rms_db`) instead of assuming.
- **Low instruments off-centre tilt the mix.** Cellos and basses seated on the right made the
  strings 2.5 dB heavier there; keep basses and tuba near the centre and mono the lows.
- **Step rows tile.** `"x---"` in an 8-bar pattern is a kick on every beat for 8 bars; that is the
  point, but give `bars` explicitly so the tiling length is what you meant.
- **Set the meter map before placing things by bar.** Clips, automation and tempo points are
  stored in beats; changing the meter afterwards moves the bar lines under them.
- **A pickup belongs to the bar before.** A phrase that starts with an upbeat is written with the
  pickup in the last beat of the previous pattern (or of the phrase's own last bar when it repeats);
  a variant of the pattern without the pickup ends a section.
- **Generate long calls files with a script.** Repeated cells (a chug, an off-beat chord, a tremolo)
  are easier to keep consistent as variables in a small Python script that writes the JSON.

Style notes and two worked rock arrangements: [references/rock.md](references/rock.md). A worked
electronic piece with designed sounds: `examples/neon_tide.json`; a worked orchestral cue
(sections on buses, one hall, keyswitched spiccato, a ritardando): `examples/first_light.json`.

## Deliver

Render the deliverable only after the mix pass ("Mix before you deliver"); a piece that skipped it
is reported as a rough mix.

`music_render(path="out/name.wav", mp3=true, image="out/name.png")` — check `duration_s`, `lufs`,
`clipped_samples: 0` and empty `hints` in the reply before you report. `mp3` falls back to `.m4a`
when the local ffmpeg has no MP3 encoder; say which file you produced. `stems=true` writes one WAV
per channel; `music_project export_midi` writes the notes for other software. Tell the user plainly
which instruments are sampled, which are synthesized and which sounds you designed, and that you
judged the mix from measurements, not by ear.
