# Notation reference

`music_pattern(action="set", name=..., bars=N, tracks={channel: <track>})`. A `<track>` is one of:

| form | example | use |
|---|---|---|
| melody string | `"E2/8 G2 A2/4 r"` | riffs, melodies, chords, fills |
| step rows | `{"kick":"x---x---"}` | drum beats, ostinatos |
| raw notes | `[[0, "E2", 0.5, 100], [0.5, "G2", 0.5, 90, "m"]]` | generated material |
| list of voices | `[{...rows}, "fill string"]`, `["RH", "LH"]` | layers on one channel |
| `null` | | clear this channel's track |

`action="set"` replaces only the tracks you list; `mode="add"` (or `action="add"`) merges notes
into existing tracks. Positions and lengths are in **beats** (quarter notes); bars are 1-based.

## Melody string

Tokens are separated by spaces. A token is `HEAD` + modifiers.

**Head**
- `E2`, `F#3`, `Bb1`, `C-1` — pitch name + octave, C4 = 60 = middle C. Guitar low E is E2, drop D is D2,
  bass low E is E1.
- `60` — MIDI number.
- `kick`, `snare`, … on a drums channel (see the kit below).
- `E2:5` — chord on that root: `5` power chord (root, fifth, octave), `52` two-note power chord,
  `oct`, `maj`, `min`, `dim`, `aug`, `sus2`, `sus4`, `7`, `maj7`, `min7`, `m7b5`, `dim7`, `6`, `m6`,
  `add9`, `madd9`, `9`, `m9`, `maj9`.
- `[E2 B2 E3]` — any notes together (the modifiers go after the bracket: `[C4 E4 G4]/2!`).
- `r` (also `.` `_`) rest; `~` tie: the previous note or chord gets longer by the current duration.

**Modifiers**, any order, directly after the head
- `/8` — note value: `/1` whole, `/2`, `/4`, `/8`, `/16`, `/32`; `/4.` dotted, `/4..` double
  dotted, `/8t` triplet. **Sticky**: later tokens keep it until another duration appears.
- `=1.5` — duration in beats (sticky). Useful in 6/8 or for odd lengths.
- `@100` — velocity 1–127 (sticky). The default is 100.
- `!` accent (×1.25), `?` ghost (×0.5), `*` palm mute / muted, `'` staccato (half length). These
  affect only their own note.
- **expression**, also only on their own note:
  - `^-2` slide / bend in: the note starts 2 semitones below and glides to pitch (`^` alone = `^-2`,
    `^3` = from above, `^-12` = an octave scoop). The glide takes about a third of the note, at most 0.16 s;
  - `&35` vibrato of 35 cents that fades in after the attack (`&` alone = 35; 15–25 subtle strings,
    40–60 a rock guitar lead);
  - `<` crescendo across the note, `>` diminuendo (a swell on a held string or brass note).
  They work on `sfz`, `soundfont`, `synth`, `fm`, `wavetable`, `sampler` and `granular` channels,
  not on drums. Example lead: `"A4/2^-2&40 C5/2< | E5/1>&30"`.
- A token of modifiers only (`@70`, `/16`) sets the sticky values without playing anything.

**Structure**
- `|` bar line: timing is unaffected, but a bar line that is not on a bar boundary is reported in
  `warnings` with its position. Write one per bar.
- `( … )x4` repeats the group; groups nest.

Durations per 4/4 bar must add up to 4 beats: `/4.` + `/4.` + `/4` = 1.5 + 1.5 + 1. Handy cells:

```
(D2:52*/8)x8                                   eight muted eighths
D2:5/8! D2:52*/16 D2:52* F2:5/8 D2:52*/16 D2:52* ...   gallop: chord, two muted 16ths
X:5/4. X:5 X:5/8 X:5                           3+3+2 anthem rhythm (one bar)
r/2. snare/16 snare snare snare               fill on beat 4
A4/4. C#5 E5/4                                 dotted quarter, dotted quarter, quarter
```

## Step rows

```json
{"step": "1/16", "kick": "x---x---x---x---", "snare": "----X-------X---", "hat": "X-x-X-x-X-x-X-x-"}
```
- one character per step; `step` defaults to a 16th (`"1/8"`, `"1/8t"`, or beats as a number);
- `x` hit (velocity 100), `X` accent (127), `o` ghost (57), `1`–`9` velocity = n/9, `-` `.` `_` rest,
  `~` extends the previous hit by one step (`"x~~~"` is one note four steps long);
- spaces and `|` are ignored, so rows can be grouped: `"x--- x--- x-x- x---"`;
- a row shorter than the pattern is **tiled**: `"x---"` fills every beat; a 32-step row in a 4-bar
  pattern repeats twice (`"X-------------------------------"` = a crash every second bar);
- keys can be pitches or chords on a melodic channel: `{"E2:5": "x~~~----x~~~----"}`;
- **Euclidean rhythms**: `"E(5,16)"` spreads 5 hits as evenly as possible over 16 steps,
  `"E(3,8,2)"` rotates the result by 2 steps. `{"kick": "E(3,8)", "hat": "E(7,16)", "rim": "E(5,16,2)"}`
  gives an instant Afro-Cuban / electronic groove; the row tiles like any other.

A new pattern without `bars` is as long as its longest track, rounded up to a whole bar.

## Drum kit (GM notes)

`kick` 36 · `snare` 38 · `rim` 37 · `clap` 39 · `hat` 42 · `pedal` 44 · `openhat` 46 (the three hats
choke each other) · `tom_hi` 50 · `tom_mid` 47 · `tom_lo` 45 · `tom_floor` 41 · `crash` 49 (left) ·
`crash2` 57 (right) · `ride` 51 · `bell` 53 · `china` 52 · `splash` 55 · `tamb` 54 · `cowbell` 56 ·
`shaker` 70. Aliases: `bd sd hh ohh tom1…tom4`. A `kit` channel uses the same names for whatever
samples you mapped to them.

## Editing

- `music_pattern view name=verse channel=gtr` — text piano roll (`#` start, `m` muted start, `=` sustain).
- `get` — raw notes `[start_beat, pitch, length, velocity, flags]`; flags: `m` muted, `^-2` slide,
  `&35` vibrato, `<` / `>`.
- `copy name=a to=b transpose=2 channels=[...]` — variation of a section.
- `transform` — `transpose`, `shift` (beats), `velocity` (×), `length` (×), `stretch` (2 = half-time),
  `quantize` (grid in beats), `humanize_timing` (0.01 is subtle), `humanize_velocity` (0.05–0.15), `seed`.

## Modifiers (transform)

`music_pattern(action="transform", name=..., channel=..., <modifier>…)` rewrites the notes of a
track, so write the plain version first (block chords, straight notes) and let a modifier turn it
into the played version. `copy` takes the same arguments, which makes variations one call each.
`music_pattern(action="modifiers")` lists them.

| modifier | what it does | typical use |
|---|---|---|
| `arp: "up"` or `{mode, rate, octaves, gate}` | chords become arpeggios; modes `up` `down` `updown` `random` `played`; `rate` `"1/16"`, `"1/8t"`; `octaves` 1–4; `gate` 0.1–1 note length | synth arps, harp runs, piano accompaniment from block chords |
| `strum: 0.03` (+ `strum_dir: down / up / alt`) | the notes of a chord start one after another, 0.03 beats apart | guitar and harp chords that should not sound like a keyboard |
| `voicing: "drop2"` / `"spread"` | re-voices chords (second voice from the top down an octave / every other voice up) | wider string and brass pads, piano voicings |
| `octave_double: 12` (or `-12`) | adds the part an octave away | thicker bass lines, lead doubles |
| `ratchet: 3` | every note becomes n fast repeats | snare rolls, tremolo picking, trap hats |
| `thin: 0.7` | keeps each note with that probability (`seed` picks which) | variations of a busy hat or arp |
| `swing: 0.5` | swing for this track only | swung hats over a straight kick |
| `legato: true` | every note lasts until the next one | string and wind lines |
| `pedal: true` | notes ring to the end of their bar | piano sustain pedal |
| `velocity_ramp: [0.5, 1.2]` | velocity multiplier from the start to the end of the pattern | build-ups, fade-ins of a part |
| `vibrato: 30`, `slide: -2`, `shape: "cresc"` / `"dim"` (+ `min_beats: 1`) | adds the expression flags to every note at least `min_beats` long | a string or lead line that should breathe, without flagging each note |

Order inside one call: voicing, octave doubling, arpeggio, strum, ratchet, thin, swing, velocity
ramp, legato / pedal, expression. For another order use two calls.

## Time signatures

- the project has one (`time_signature`), and `meter_map: [[5, "3/4"], [9, "4/4"]]` changes it at
  the given bars (bar numbers, views, analysis and `from_bar` / `to_bar` follow the map);
- a pattern written for such a section carries its own: `music_pattern set name=waltz bars=4
  time_signature="3/4"` — `bars`, bar-line checking and the views of that pattern use 3 beats per bar;
- set `meter_map` before `tempo_map`, automation and clips placed by `bar`: positions are stored
  in beats, so a later change of meter renumbers the bars they fall on. A `sequence` is immune
  (patterns follow one another whatever their length);
- odd meters need no map: `time_signature: "7/8"` and durations that add up to 3.5 beats per bar.

## Song

`music_song(action="set", sequence=["intro", "riff*2", "verse+pad*4", {"pattern": "chorus", "repeat": 2, "transpose": 2}])`
- items play one after another; `*N` repeats; `a+b` layers patterns (shorter ones loop);
- `clips=[{pattern, bar, repeat?, transpose?, channels?}]` or `action="add"` place patterns freely;
- `channels` plays only some channels of a pattern (drop the drums from a repeat, etc.);
- `transpose` moves everything except drums — a key change for the last chorus is one number.

## Automation

`music_automation(action="set", target="lead.cutoff", points=[[1, 400], [5, 8000]])` — bar/value
pairs, linear in between, bars may be fractional (`4.75`). Targets: `<strip>.volume` (dB),
`<strip>.pan`, `<channel>.<instrument parameter>`, `<strip>.<fx kind>.<param>`, `<strip>.fx2.<param>`,
`<channel>.send.<bus>` (dB; the send must exist — create it at −90).
A lane holds its first value before the first point and its last value after the last, for the
whole song — add a final point to return to normal. A jump is two points 0.01 bar apart.

Things worth automating: a filter `cutoff` for sweeps, `wavetable.position` and `granular.position`
for moving timbres, `stutter.active` (0 → 1 for the bar that should glitch), a reverb send for a
"throw" on the last word of a phrase (`vox.send.verb`: −90 → −6 → −90), `tape.wow` for a tape stop
feel, `pitch.semitones` for a drop.

## MIDI

- `music_project(action="export_midi", path="out/song.mid")` — the arrangement as a standard MIDI
  file: one track per channel, drums on channel 10, tempo and meter changes. Sounds, effects,
  slides, vibrato and automation are not in a MIDI file.
- `music_project(action="import_midi", path="tune.mid", split_bars=8)` — a new project: one
  channel per track (its General MIDI program on the SoundFont bank; drums from channel 10),
  patterns `m001`, `m002`… of `split_bars` bars placed in order, tempo and meter maps. Then replace
  the important channels with better instruments (`music_channel set name=… instrument=sfz …`) and
  mix. Reading a tune this way is also how to check a melody you only half remember.
