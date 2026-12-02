# Sound and mix

Always confirm names and ranges with `music_channel catalog instrument=<x>` / `music_mixer catalog fx=<x>`.

## Instruments

**sfz** — deeply sampled libraries; first choice for every acoustic and electric instrument that
has one (see `engine.md` for the paths).
- drum kit: `preset: "big_drum_kit"` (`humanize 0.3`, `room +4`, `overhead +2`). The kit is a real
  stereo recording: expect a stereo correlation around 0.7 on the channel, kick and snare peaks
  10–15 dB above the channel's rms, and energy in every band. Shape it with the microphones before
  reaching for eq: `room` up for size, `close` up for punch, `overhead` up for cymbals.
  Velocity matters now — `x`/`X`/`o` and digits pick different recordings, so write dynamics into
  the step rows (softer verses, accents on the backbeat, ghost notes).
- piano: `preset: "piano"`; the samples are a wide spaced-microphone recording (some notes have a
  negative left/right correlation), so use `width` 0.6–0.8 in a band mix and 1.0 for solo piano.
  Keep chords to the range and density a pianist could play.

- guitar (METAL-GTX) and bass (Standard Bass): dry direct recordings. Solo, without an amp, the
  guitar has no energy above 1 kHz and the bass is 95 % fundamental — that is correct, not a bug;
  the `amp` makes the tone. Settings that gave a balanced result (solo spectrum of the rhythm
  guitar: low mid 16 %, mid 39 %, high mid 24 %, presence 20 %):
  `{"kind":"amp","preset":"rhythm","drive":0.85,"tight":210,"bass":0.15,"mid":0.1,"treble":0.4,"presence":0.4,"gate":-48}`
  + `{"kind":"eq","hp":90,"mid1_gain":-1,"mid1_freq":300,"mid2_gain":3,"mid2_freq":3000}`;
  bass: `{"kind":"amp","preset":"bass","drive":0.7,"tight":70,"mid":0.4,"treble":0.4,"level":-18}`
  + `{"kind":"eq","hp":35,"mid2_gain":4,"mid2_freq":1200}` + `compressor:bass`;
  lead: `{"kind":"amp","preset":"lead","tight":220,"treble":0.4,"presence":0.4}` + a dotted-eighth delay.
  Raise `tight` when chugs turn to mud, lower it when the guitar sounds thin.
  Bends and vibrato on a lead are note flags: `"A4/2^-2&45 C5/2&45"`.

- orchestra (VSCO-2 CE; patch table in `engine.md`): write each part in the instrument's range
  and the way it is played — violins carry the tune in octave 5, violas fill the middle, cellos
  and basses the bass line an octave apart, horns hold the harmony, trumpets and timpani mark the
  climaxes, flute and oboe double or answer the melody, the harp arpeggiates (`arp`) or strums
  (`strum: 0.045`). Sections on buses (`strings`, `winds`), everything sent to one `reverb:hall`
  bus at −6…−10 dB. Long notes get `<` / `>`; a held last chord with `>` and a `tempo_map`
  ritardando ends a cue. Starting faders from `first_light` (rms within ~4 dB of each other in the
  tutti): violins −3, violas −7, cellos −9, basses −3 (`gain 6`), horns −4, trumpets −15,
  trombone −4 (`gain 8`), flute −9, oboe −2 (`gain 12`), harp −3 (`gain 4`), timpani −4 (`gain 2`).
  Finish at −18…−14 LUFS with `limiter gain: 0`; orchestral music has almost nothing above 6 kHz,
  so ignore the "dull" hint.
- winds (saxophones, tuba) and other solo instruments: one voice per channel, in the instrument's
  real range; write breaths (rests) into the line; `&` vibrato on notes of a beat or more and a
  `^-1` or `^-2` scoop on the important ones; `legato` for slurred passages, `'` for tongued ones.
  Short and long notes are separate articulations in many libraries (the tuba: keyswitch 25
  staccato, 26 sustain) — use two channels when a part needs both. A room or hall reverb send is
  what puts a dry solo recording into the same space as the band.

**soundfont** — a General MIDI bank; use it for what no sfz library covers.
- shortcuts: `piano`, `bright_piano`, `electric_piano`, `organ`, `nylon_guitar`, `steel_guitar`,
  `clean_guitar`, `rock_guitar`, `lead_guitar`, `bass_finger`, `bass_pick`, `violin`, `viola`,
  `cello`, `contrabass`, `tremolo_strings`, `pizzicato`, `harp`, `timpani`, `strings` (fast attack),
  `slow_strings`, `choir`, `trumpet`, `french_horn`, `brass`, `flute`, `drums`, `room_drums`,
  `power_drums`, `electronic_drums`, `jazz_drums`, `orchestral_percussion`; everything else by
  `patch="<name>"` (section strings such as "Violins Fast", "Celli Slow", woodwinds, mallets, organs…).
- `rock_guitar` = clean guitar + palm-muted samples for `*` notes + double tracking + flattened
  velocity; it needs an `amp` after it. Settings that gave a balanced tone:
  `{"kind":"amp","preset":"rhythm","drive":0.8,"tight":260,"bass":0.1,"mid":0.15,"treble":0.3,"presence":0.2,"gate":-50}`
  then `{"kind":"eq","hp":90,"mid1_gain":-4,"mid1_freq":260,"mid2_gain":2.5,"mid2_freq":3000}`.
  A recorded guitar has far more low end than a synthesized string: without the high `tight` the
  distortion turns to mud (50 % of the energy at 150–400 Hz).
- short string notes: `strings` with `params: {"release": 0.5}`; long lines: `strings` or
  `slow_strings`; a solo line: `violin` / `cello`.
- levels differ a lot between presets — set faders from the analysis, not by habit.

**synth** — two oscillators + unison + sub + noise → filter with envelope → amp envelope, LFO.
- presets: `saw_lead`, `square_lead`, `supersaw`, `pad`, `strings`, `staccato_strings`, `brass`,
  `synth_bass`, `sub_bass`, `pluck`, `organ`, `bell`, `noise_riser`.
- the parameters you will touch most: `cutoff`, `resonance`, `filter_env`, `attack`, `release`,
  `unison`, `unison_detune`, `vibrato`, `gain`.

**fm** — one carrier and two modulators. The character of FM is a bright attack that mellows:
`index2` / `index3` set how bright, `decay2` / `decay3` how fast it fades, `ratio2` / `ratio3` which
overtones (whole numbers = harmonic; 1.41, 3.5, 7.07 = bells and metal).
- presets: `epiano` (the 80s ballad piano; `tremolo` for the wobble), `bell`, `marimba`, `vibes`,
  `fm_bass` (tight, percussive), `growl_bass`, `brass`, `organ`, `glass_pad`, `pluck`, `clav`, `metallic`.
- velocity makes it brighter (`vel_index`), so accents and ghost notes change tone, not only level.
- algorithms: `stack` (3→2→1, the harshest), `pair` (2 and 3 both on 1), `split` (2→1 plus 3 as a
  second sine), `add` (three sine partials — drawbar organ).

**wavetable** — the oscillator reads through a set of waveforms, so the timbre itself moves.
- `table`: `classic` (sine → triangle → saw → square), `pwm`, `vocal` (a-e-i-o-u), `harmonic` (a
  peak climbing the overtones), `organ`, `metal`, `digital`.
- movement: `pos_env` + `pos_decay` (a sweep on every note), `pos_lfo` + `lfo_rate` (slow drift or
  a wobble), or `music_automation` on `<channel>.position` (a sweep across a whole section).
- presets: `evolving_pad`, `vocal_pad`, `pwm_strings`, `wobble_bass`, `growl_bass`, `digital_lead`,
  `sweep_pluck`, `organ_swell`, `glass_bells`.

**granular** — a cloud of short grains cut from a sound (`sample` = a project sample or a file).
- `position` (where in the sound), `scan` (0 = frozen in place, 1 = original speed, 0.25 = four
  times slower — time-stretching without changing pitch), `grain` (ms), `density` (grains/s),
  `spread`, `pitch_jitter` (1200 = octave shimmer), `reverse`, `pan_spread`.
- presets: `cloud`, `freeze_pad` (hold one moment of any sound as a pad), `stretch`, `shimmer`,
  `texture`, `glitch`.
- good sources: a bounced chord or vocal-like pad, a cymbal, a piano note, a designed noise sweep.

**sampler** and **kit** — play project samples (see `engine.md`, "Project samples").
- one sound pitched by note (`root` = its original note), a one-shot effect (`preset: "one_shot"`),
  or a looped pad (`preset: "pad"`); a `kit` maps drum names to your own designed drums.
- a designed sample is normalized to −1 dBFS, so several notes at once clip: start faders at
  −10 dB and read the channel's peak.

**guitar**, **drums**, **piano** — synthesized fallbacks; a song made of them sounds like a
chiptune. `guitar` presets `rhythm`, `lead`, `clean`, `acoustic`, `bass_pick`, `bass_finger` (feed an
`amp`); `drums` presets `rock`, `arena`, `tight`, `electro` with `kick_level … cymbal_level`;
`piano` presets `grand`, `bright`, `soft`, `honky`. `drums:electro` and a designed `kit` are the
honest choices for electronic music.

**amp** (fx) — `clean`, `crunch`, `rhythm`, `lead`, `bass`.
- `drive` 0…1, `bass`/`mid`/`treble`/`presence` −1…1, `tight` (low cut before the distortion: higher =
  tighter chugs, thinner tone), `cab` (`4x12`, `1x12`, `bass`, `off`), `level` (dB, the amp's output
  is constant whatever the input, so set loudness here or on the fader), `gate` (dB; raises the floor
  under which the input is silenced — it is what separates palm-muted notes; −90 = off).
- Left and right are distorted independently, so a double-tracked guitar stays wide.

## Designing a sound

`music_sample design` is for sounds no library has: the kick of an electronic track, a riser into
the chorus, an impact on the downbeat, a laser, a tone to loop into a pad. Work the way a sound
designer does: one layer for the body, one for the attack, one for the air.

| sound | layers |
|---|---|
| kick | sine at 45–60 Hz with `pitch_from` 150–250 Hz over 0.04–0.08 s, `decay` 0.3–0.5; + a noise click (`hp` 3 kHz, `decay` 0.015); `drive` 0.3 |
| 808 bass | the same sine with `decay` 1.5–2.5 and a slower sweep; play it pitched with `sampler`, `root` = its note |
| snare | triangle at 180–200 Hz with a short downward sweep, `decay` 0.12; + band-passed noise at 2–3 kHz, `decay` 0.2 |
| clap | three noise layers, `bp` 1.5 kHz, `delay` 0, 0.012, 0.024, `decay` 0.1; a short reverb in `fx` |
| hat | high-passed noise (8 kHz) `decay` 0.04–0.08; + a square with `fm_ratio` 1.47 for the metal; open hat = `decay` 0.4 |
| tom | sine 80–160 Hz, `pitch_from` twice that over 0.1 s, `decay` 0.4 |
| riser | band-passed noise, `cutoff` 300 → `cutoff_to` 9000, `attack` almost the whole length; + a saw unison with `pitch_to` two octaves up |
| downlifter | a riser with `reverse: true` (or `edit … reverse`) |
| impact | sub sine with a slow sweep, `decay` 2.5; + pink noise, `lp` sweeping 6000 → 200; `drive`; a hall reverb in `fx` |
| laser / zap | square, `pitch_from` 3000 down to 200 over 0.25 s |
| bell / chime | sine with `fm_ratio` 3.5, `fm_amount` 2–3, `fm_decay` half the length |
| pad tone | 7-voice saw unison, `detune` 25, `lp` 1800, no `decay`, `fade_out: 0` → `sampler preset=pad` or `granular` |

Check the reply: `centroid_hz` tells bright from dark, `energy_90pct_at_s` how long it really is.
Then judge it in the song with a solo analysis, like any other channel. Sounds made by resampling:
`bounce` two bars of the chorus chords → `edit reverse` → a one-shot swell into the chorus;
`bounce` a snare fill → `edit pitch=-12` → a slow-motion fill for the bridge.

## Effects

| fx | for | notes |
|---|---|---|
| `amp` | guitars, bass | see above |
| `eq` | every channel that fights another | `hp`, `lp` (Hz, 0 = off), `low_gain/low_freq`, `mid1_*`, `mid2_*` (gain, freq, q), `high_gain/high_freq` |
| `compressor` | drums, bass, master glue | presets `glue`, `drums`, `bass`, `smash`; `threshold ratio attack release knee makeup mix` |
| `multiband` | master, boomy or harsh sources | three bands with their own thresholds; presets `master`, `tight_low` |
| `limiter` | last on the master | `gain` pushes loudness, `ceiling` −0.5…−1 |
| `transient` | drums, plucks | `attack` up = more punch, `sustain` down = tighter, drier; presets `punch`, `soft` |
| `gate` | noisy sources, chopped pads | `threshold`, `hold`, `release`, `range` |
| `sidechain` | bass and pads under a kick | needs `source: "<channel>"`; presets `pump` (EDM breathing), `subtle` (just makes room); the source may be muted |
| `duck` | the same pumping without a source | tempo-synced volume dip, `rate` in beats, `depth` |
| `reverb` | on a bus | presets `room`, `hall`, `plate`, `arena`; set `mix: 1` on a bus; `lowcut` keeps the low end dry |
| `shimmer` | ambient pads, post-rock guitars | a reverb whose tail climbs in octaves; `shift`, `feedback` |
| `convolver` | a real plate, modelled halls and rooms | `file` = an impulse response in `sounds/impulses/`: `{"kind": "convolver", "preset": "bus", "file": "emt140/emt_140_medium_3.wav"}` on a bus is a classic plate for snare, vocals-like leads and piano; `voxengo/Scala Milan Opera Hall.wav` or `Musikvereinsaal.wav` a concert hall for an orchestra; `voxengo/Nice Drum Room.wav` a drum room. The impulse is normalized, so set the amount with the send. `voxengo/Direct Cabinet N1.wav` after an `amp` with `cab: "off"` is brighter and ~3 dB louder than the built-in cabinet and decorrelates left and right (correlation −0.1 on a centred guitar) — fine for double-tracked rhythm guitars, not for a mono lead. Costly: one or two per song |
| `delay` | leads | `time` in beats (0.5 eighth, 0.75 dotted eighth) or `time_ms`, `feedback`, `mix`, `ping_pong` |
| `reverse` | pads, guitar swells | every slice plays backwards one slice later |
| `chorus` | clean guitars, pads | `subtle`, `wide` |
| `phaser` | electric piano, funk guitar, pads | `slow`, `jet` |
| `flanger` | drums and guitars in a transition | `jet` |
| `tremolo` | electric piano, surf guitar | `rate`, `depth`, `shape`; preset `helicopter` |
| `autopan` | arps, hats | `rate`, `depth` |
| `wah` | funk guitar, clav, bass | `mode` follows the dynamics or an LFO; presets `auto`, `funk` |
| `filter` | sweeps | automate `cutoff` |
| `drive` | grit on synths/drums | `warm`, `fuzz` |
| `tape` | lo-fi warmth, a whole "old recording" bus | saturation, `wow`, `flutter`, `hiss`; presets `warm`, `worn` |
| `vinyl` | lo-fi intros | `crackle`, `dust`, `wear`; preset `old` |
| `bitcrush` | chiptune, industrial | `bits`, `rate`; presets `chip`, `grit` |
| `exciter` | dull samples | adds harmonics above `freq` |
| `pitch` | octaver, harmonies, detune thickening | presets `octave_up`, `octave_down`, `fifth`, `detune` |
| `stutter` | glitch fills | automate `active` 0 → 1 for the beats that should repeat; `slice`, `decay`, `pitch` |
| `stereo` | utility | `gain`, `width`, `pan`, `bass_mono` |

Typical chains: electronic bass → `sidechain {source: kick, preset: pump}`; lo-fi keys → `tape:warm`
→ `vinyl` on the master of an intro; a build-up → `filter` sweep + riser sample + `stutter` on the
last beat; a wide ballad lead → `delay:dotted` → send to a `shimmer` bus.

## A starting mix

This section is the rough balance you keep while composing. The mix itself — buses, EQ, depth,
panorama, dynamics, master — is the mandatory pass in [mixing.md](mixing.md).

Faders (dB) that gave a clean pre-master with eight channels: sfz drum kit −3.5, sfz rhythm guitars
−7, sfz bass −5, sfz lead guitar −5, sfz piano −6, strings −8, short strings −4, noise riser 0. Then adjust from `channels` in the analysis:

- drums, rhythm guitars and bass within ~3 dB rms of each other;
- the melody as loud as the rhythm guitars while it plays;
- doubles, pads, ostinatos 4–10 dB under the thing they support;
- pre-master peak (limiter and master compressor bypassed) between −3 and 0 dB. If it is higher,
  pull every fader down by the same amount rather than leaning on the limiter.

Group with buses: drums → `drumbus` (a `compressor:drums`), everything melodic → `band`, both →
master; one fader then balances drums against band, and an effect on the bus glues its members.

Master chain that worked: `eq {hp: 28, high_gain: 1.5, high_freq: 10000}` → `compressor:glue` →
`limiter {gain: 3.5, ceiling: -0.8}` → about −10 LUFS for dense rock.

## Mixing against a reference

`music_analyze(reference="some_finished_track.wav")` shows where the mix differs from a recording
the user likes: dB per band, loudness, crest factor (how squashed), loudness range, stereo width.
Act on differences of 3 dB and more, from the bottom up (sub and bass first — they move every
other share), and re-analyze after each change. Compare like with like: a chorus against a chorus
(`from_bar` / `to_bar`), a dense arrangement against a dense one. A reference fixes balance; it
cannot tell that a sound is cheap. Ask the user for a file — do not download commercial music.

## Reading the spectrum

Rough shares for a full rock mix: sub (<60 Hz) 6–12 %, bass (60–150) 15–22 %, low mid (150–400)
15–20 %, mid (400–1k) 18–27 %, high mid (1–2.5k) 14–20 %, presence (2.5–6k) 5–10 %, 6 kHz and up
3–6 %. What to do when a band is off:

| symptom | usual cause | fix |
|---|---|---|
| sub > 15 % | bass in octave 1, long kick | bass up an octave, `kick_decay` down, `eq hp` 30–40 on the bass |
| low mid > 25 % ("muddy") | pads, piano left hand, guitars all at 200–350 Hz | `eq hp` 150–250 on pads/strings, cut `mid1` there on guitars |
| mid > 30 % ("boxy") | distorted guitars + lead | `eq mid1_gain: -3, mid1_freq: 600` on rhythm guitars |
| presence < 4 % ("dull") | amp cabinet too dark, no cymbals | amp `presence`/`treble` up, `eq mid2` +2 dB at 3 kHz, raise `cymbal_level` |
| 6 kHz+ > 10 % ("harsh") | hats/crashes too loud, bright synths | `hat_level`, `cymbal_level` down; synth `cutoff` down |
| correlation < 0 | two wide channels cancelling | `stereo width` down on one of them |

Judge single instruments with a solo analysis of a few bars. A distorted rhythm guitar that sounds
right in a mix has roughly: bass 4–8 %, low mid 17–30 %, mid ~40 %, high mid 20–30 %, presence
5–10 %. A drum kit: more than half the energy below 400 Hz, with visible 2.5 kHz+ content from the
snare and cymbals. A solo wind or string line is "thin" and "dull" by these hints — that is what
one instrument looks like.

## Dynamics of the arrangement

Plan loudness per section, then verify with `bar_rms_db` (master dynamics bypassed):

| section | relative level | how |
|---|---|---|
| intro | −10 … −6 dB | one or two instruments, a volume swell on the pad |
| verse | −5 … −3 dB | muted guitars, softer drum velocities (digits in step rows), fewer layers |
| pre-chorus | rising | open chords, snare build (`ratchet`, `velocity_ramp`), riser, **a beat of silence before the chorus** |
| chorus | 0 dB | open chords, crashes, doubled melody, ostinato |
| bridge | −2 dB, different texture | half-time, stops, unison hits, another meter |

Tools: `music_automation` on `<channel>.volume`, velocities, which channels a pattern contains,
and `music_song … channels=[…]` to drop instruments from a repeat.
