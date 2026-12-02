# Rock recipes

Worked examples: `examples/kalinka_rock.json` (a folk tune as folk metal, see below) and
`examples/rise_again.json` — 35 bars, D minor, 144 bpm, 60.0 s, −10 LUFS, built
entirely through the MCP tools: sfz drum kit, piano, guitars and bass, SoundFont strings. Open it when you need a complete, correct
calls file to imitate. `examples/rise_again_synth.json` is the same song on the synthesized
instruments: keep it as the example of what *not* to deliver when real instruments are expected.

## Symphonic / modern hard rock (drop-tuned riffs + strings + piano)

The recognisable traits of the style, all of which you write yourself:
- **Tuning and key**: drop D or drop C, minor key; the low string is the riff's home (D2 or C2).
- **Tempo**: 130–160 bpm, 4/4, straight 8ths/16ths.
- **Band**: double-tracked high-gain rhythm guitars, bass doubling them, big drums, a lead voice
  (lead guitar or synth standing in for the vocal), **strings** (long lines and 16th ostinatos),
  **piano** (intro motif, chorus chords), risers and stops.
- **Form at one minute**: intro 4 · riff 4 · verse 8 · pre-chorus 2 · chorus 8 · bridge 4 ·
  final chorus 4 · held last chord 1.
- **Harmony**: i–VI–III–VII in the chorus; the verse sits on i with moves to VI/VII; the bar before
  a new section goes to V with a raised third (in D minor: A with C#) for tension.

Setup that worked:

```json
{"action":"add","name":"gtr","instrument":"sfz","preset":"rhythm_guitar","params":{"mute_keyswitch":20},
 "sample":"UnrealInstruments/UI_METAL-GTX/Programs/01-METAL-GTX Full.sfz",
 "fx":[{"kind":"amp","preset":"rhythm","drive":0.85,"tight":210,"bass":0.15,"mid":0.1,"treble":0.4,"presence":0.4,"gate":-48},
       {"kind":"eq","hp":90,"mid1_gain":-1,"mid1_freq":300,"mid2_gain":3,"mid2_freq":3000}]}
{"action":"add","name":"bass","instrument":"sfz","preset":"bass_guitar","params":{"mute_keyswitch":27},
 "sample":"UnrealInstruments/Ui_Standard_Bass_V2/Standard_Bass_V2_KSOP/#Standard_Bass_V2_KSOP.sfz",
 "fx":[{"kind":"amp","preset":"bass","drive":0.7,"tight":70,"mid":0.4,"treble":0.4,"level":-18},
       {"kind":"eq","hp":35,"mid2_gain":4,"mid2_freq":1200}, "compressor:bass"]}
{"action":"add","name":"lead","instrument":"sfz","preset":"lead_guitar",
 "sample":"UnrealInstruments/UI_METAL-GTX/Programs/01-METAL-GTX Full.sfz",
 "fx":[{"kind":"amp","preset":"lead","tight":220,"treble":0.4,"presence":0.4}, {"kind":"delay","time":0.75,"feedback":0.3,"mix":0.2}],"sends":{"verb":-10}}
{"action":"add","name":"drums","instrument":"sfz","preset":"big_drum_kit",
 "sample":"MuldjordKit/DrumGizmo/MuldjordKit/Stereo/DrumGizmo MuldjordKit.sfz",
 "fx":["compressor:drums", {"kind":"eq","hp":30,"high_gain":1.5,"high_freq":9000}],"sends":{"verb":-18}}
{"action":"add","name":"piano","instrument":"sfz","preset":"piano","params":{"width":0.7},
 "sample":"Salamander/SalamanderGrandPianoV3_44.1khz16bit/SalamanderGrandPianoV3.sfz","sends":{"verb":-10}}
{"action":"add","name":"strings","instrument":"soundfont","preset":"strings","fx":[{"kind":"eq","hp":220}],"sends":{"verb":-6}}
{"action":"add","name":"stab","instrument":"soundfont","preset":"strings","params":{"release":0.5},"sends":{"verb":-9}}
{"action":"add","name":"riser","instrument":"synth","preset":"noise_riser","params":{"attack":3.0,"release":0.08}}
```

Section by section:

| section | guitars | drums | others |
|---|---|---|---|
| intro | — | kick on quarters in bar 3–4, snare 8ths→16ths crescendo (`@45` … `@127`) | piano 3+3+2 arpeggio + octaves, string pad with a volume swell, noise riser |
| riff | chord on the beat + two muted 16ths: `D2:5/8! D2:52*/16 D2:52* F2:5/8 …`; bar 2 and 4 end on two quarter-note chords | `kick "x-xx--x-x-xx--x-"`, snare on 2 and 4, accented hats, crash every 2 bars, snare 16ths into the next section | strings in long notes above, staccato strings `(D4/16 A4 D5 A4)x16` |
| verse | muted 8ths with 3+3+2 accents: `(D2:52*/8! D2:52* D2:52* D2:52*! D2:52* D2:52* D2:52*! D2:52*)`, volume −5 dB | softer: `kick "6-------6-5-----"`, `hat "5-3-4-3-5-3-4-3-"`, tom fill in the last bar | the melody (lead), piano motif quietly, strings enter in the second half |
| pre-chorus | one whole-note chord, then six 8ths and **a quarter rest** | kick on quarters, snare 8ths→16ths, then the same rest | rising 8ths in the strings, riser, lead climbing |
| chorus | open chords `X:5/4. X:5 X:5/8 X:5`, one chord per bar | `kick "X-----x-X-----x-"`, open hat on quarters, crash every 2 bars | lead melody in long notes; strings double it an octave up; 16th ostinato; piano chords on the downbeat |
| bridge | half-time, stops: `D2:5/8! r D2:52*/16 D2:52* D2:52*/8 r D2:5! r F2:5`, a chromatic move (♭5) in bar 2 | kick on the guitar hits, snare on beat 3, china on quarters | unison string stabs on the same hits, low string octaves, bass an octave lower |
| last chorus | as chorus | extra crashes | an extra layered pattern (`"chorus_a+final_extra"`) with a harmony a third above |
| ending | `D2:5/1!` | `[kick crash crash2]/4@127` | everyone holds the tonic; `tail` ≈ 1.5–2 s |

Automation used: `strings.volume` swell in the intro, `gtr.volume`/`bass.volume`/`lead.volume` lower
in the verse and back up for the pre-chorus, `riser.cutoff` 500 → 9000 Hz over the two bars before
each drop.

## Folk tune as folk metal (worked example: `examples/kalinka_rock.json`)

"Kalinka" (Ivan Larionov, 1860 — public domain), A minor, 41 bars, 75 s. The calls file is written
by `scripts/kalinka_gen.py`; edit the script, not the JSON. What carried the idea:

- **The tempo is the arrangement.** The tune is famous for speeding up, so the project has a
  `tempo_map`: intro 96 → refrain 96…196 over twelve bars → one held bar at 80 → verse at 104 →
  refrains again 140…216. Every refrain statement is the same 4-bar pattern; only the tempo, the
  drum beat under it and the number of instruments change.
- **Drum beats by speed:** half-time with china while slow (`kick "X---------x-----"`, snare on 3),
  a straight rock beat in the middle, a polka beat when fast (`kick "X---X---X---X---"`,
  `snare "--X---X---X---X-"`, open hat on quarters), kick on every eighth for the last statement.
- **Melody** on the lead guitar; a mandolin (`soundfont`, `patch: "Mandolin"`) doubles it an octave
  up in 16th-note tremolo — the balalaika colour; an accordion (`patch: "Accordion"`) plays
  staccato chords on the off-beats (`(r/8 [G#4 B4 D5]/8')x4`).
- **Rhythm guitars** gallop on the dominant (`E2:5/8! E2:52*/16 E2:52* E2:52*/8 E2:52*`) and land on
  the tonic with the melody; the bass alternates root and fifth in eighths.
- **The verse is the contrast:** major key, piano arpeggios with a violin, soft drums (rim, ride,
  velocities 3–5), no distorted guitars; its repeat is a power ballad with the lead guitar, held
  power chords, strings and a snare build into the next refrain.
- **The last refrain is a tone higher:** the same pattern placed with `transpose: 2`; the bar before
  it ends on the new dominant (a pattern variant whose pickup is F# instead of E).
- Layers enter one by one through the `channels` filter of a sequence item:
  `{"pattern": "R+d_half", "channels": ["lead", "gtr", "bass", "drums"]}`.

## Other rock flavours (starting points)

- **Punk / pop-punk** — 170–200 bpm, `amp:crunch`…`rhythm` with `gate: -45`, open power chords in
  8ths (`(A2:5/8)x8`), `kick "x-----x-x-------"`, snare 2 and 4, hats or ride in 8ths, bass on roots.
- **Classic hard rock** — 110–130 bpm, `amp:crunch`, riffs from the minor pentatonic
  (`music_theory scale key="A pentatonic_minor"`), swing 0.2–0.4 for a shuffle, `drums: rock`.
- **Metal** — 180–220 bpm or half-time at 100; `tight: 150`, `gate: -30`, `mute: 0.95`; kick 16ths
  (`"xxxxxxxxxxxxxxxx"`) under a tremolo-picked riff; `drums: tight`; bass exactly with the guitars.
- **Ballad / intro texture** — `guitar: clean` + `chorus:wide` + `amp:clean`, arpeggios in 8ths with
  long ties, piano `soft`, `reverb:hall` bus, rim instead of snare.

## Checks before delivering a rock track

- every section's `bar_rms_db` is where the table above says (limiter bypassed);
- the rhythm-guitar channel's stereo correlation is near 0 (double tracking is on) and the full mix
  is above 0.5;
- sub share under ~12 %, mid (400–1k) under ~30 %;
- `clipped_samples` 0, LUFS −11…−9, peak ≤ −0.5 dBFS;
- the break before the chorus is visible as a dip in the waveform image.
