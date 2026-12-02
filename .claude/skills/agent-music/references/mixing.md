# The mix pass

Every piece gets this pass after the arrangement is finished and before it is delivered. The rough
balance made while composing is not a mix: it only keeps the piece from clipping.

Written while mixing `iskhod_theme` (an orchestral / choral / ambient cue, 17 channels). Its rough
mix had passed every hint (`hints: []`, −17.4 LUFS, no clipping) and still had these faults, all
found by the measurements below:

- the hall was almost inaudible: muting the reverb bus changed the climax by 0.3 dB;
- choir, brass and organ all sat at 400–1000 Hz (75 %, 73 % and 33 % of their own energy), so half
  of the climax was in that one band and 3 % was above 2.5 kHz;
- cellos and basses on the right made the string group 2.5 dB heavier on that side;
- the pad and the sub drone were as loud as the theme they accompanied;
- the first bar was at −42 dB rms, and the master relied on a flat −4 dB trim.

Like the rest of the skill it has been checked by measurement only. Say so when you report a mix.

## Order of work

Work in this order; each step changes the numbers the next one reads.

1. **Freeze and keep the rough mix.** No more notes. `music_project save` a copy
   (`name_premix.amusic`) and keep the rough render next to the new one: the listener compares.
2. **Diagnose** with the limiter bypassed (below). Write down what is wrong before touching a fader.
3. **Buses** by family, **subtractive EQ** per channel.
4. **Balance** per section: who leads, who supports.
5. **Space**: reverb amount, depth, tail.
6. **Panorama**: seating, low end in the centre.
7. **Dynamics of the whole piece**: quiet parts audible, climax still the loudest.
8. **Master**: trim, limiter, loudness target.
9. **Verify** against the checklist, save, render, report before / after.

## 1. Diagnose

```
music_mixer set_fx strip=master fx=limiter bypass=true
music_analyze                                   # whole piece: bar_rms_db, spectrum_share, balance
music_analyze from_bar=A to_bar=B               # the loudest section and one quiet section
music_analyze from_bar=A to_bar=B channels=[...]   # one call per family, in the loudest section
```

Read from them:

- **which families stack in one band.** A family solo gives its own `spectrum_share`. Two families
  that both have most of their energy in the same band, at similar level, mask each other; that
  band is where to cut. (`thin` and `dull` hints on a solo are expected.)
- **who is louder than the melody**, from `channels` of a section (rms per channel).
- **left / right**: `balance_db_left_minus_right` of the whole mix and of each family solo.
- **pre-master peak**: above 0 dBFS means the limiter is doing the mixing.
- **the reverb's real level**: analyze the loudest section, mute the reverb buses, analyze again.

  ```
  music_mixer set strip=["hall","shim"] mute=true      # then mute=false
  wet_db = 10·log10(10^(rms_with/10) − 10^(rms_without/10))
  ```
  With −15.7 and −16.0 dB the reverb is at −27.4 dB, 11 dB under the dry sound: a dry mix. Sends
  of −3…−6 dB into a bus at −4 dB give that; the reverb is quieter than its numbers suggest.

## 2. Buses and EQ

One bus per family (`music_mixer add_bus`, then `music_mixer set strip=[...] output=<bus>`), so a
family can be moved and treated as one. Effects sends stay on the channels.

EQ before faders, cutting before boosting (`music_mixer add_fx strip=<ch> fx={kind: "eq", …}`):

- **high-pass everything that is not the bass**, just under the lowest note it plays. Starting
  points: choir 140–160, violins 180, tremolo / high pads 300–350, trumpet 220, horn 110,
  trombone 80, cellos 60, organ 60–70, bells and plucks 400+, basses 35, tuba 40, a designed
  impact 30–35. The low end then belongs to the two or three channels that are meant to carry it.
- **cut where the families stack** (`mid1_gain` −2…−5, `mid1_q` ~1): the choir at 550–600 Hz, horns
  at 500, trombones at 450, organ at 300, cellos at 280, basses at 220. Cut the supporting
  channels more than the one carrying the tune.
- **then lift what should speak** by 1.5–3 dB: `mid2` at 3–3.5 kHz on choir, violins, trumpet;
  `high_gain` 2–4 dB at 7–8 kHz on choir and strings.
- sampled orchestras and choirs have almost nothing above 6 kHz. An `exciter`
  (`amount` 0.2–0.3, `freq` 4000–5000) on the choir and string buses adds air; bells, plucks and
  cymbals should carry the real top.

In `iskhod_theme` this moved the whole mix from 40 % to 37 % in the mid band and from 3 % to 7 % in
presence, and the climax from 49 % to 41 % mid.

## 3. Balance per section

Analyze every section and read `channels`:

- the channel(s) with the tune lead;
- harmony (held chords, counter-lines) 3–4 dB under the tune;
- pads, drones, ostinatos 5–10 dB under it;
- a sustained sub or drone is the usual offender: it has the highest rms in quiet sections while
  nobody hears it as loud. Check the `bass` share of quiet sections (38 % was too much).

An instrument that changes role between sections (a horn that plays the theme first and chords
later, a pad that is the foreground in the intro) gets `music_automation` on `<channel>.volume`
with a jump (two points 0.01 bar apart) at the section border — not a compromise fader.

## 4. Space

- one reverb bus (`mix: 1`), fed by sends; the low end stays dry (`lowcut` 200–260 Hz on the
  reverb, low sends from basses, tuba, impacts);
- **depth is the send**: far sources (choir, bells, high tremolo) −2…−4 dB, the middle of the
  stage (violins, horns, organ) −5…−8, close or heavy ones (cellos, trombones, timpani) −8…−10,
  bass −12…−16;
- `predelay` 20–40 ms keeps the attack in front of the tail; `damping` 0.5–0.6 keeps a long tail
  from hissing; a tail longer than the harmony's rhythm blurs chord changes — 6.5 s over chords
  that change every 4 s was shortened to 5.5 s;
- an `eq` after the reverb on the bus (cut 3 dB at 500 Hz, +2 dB shelf at 6 kHz) stops the tail
  from adding to the mid build-up;
- **measure it again** with the mute test. After raising the hall bus from −4 to +2 dB the
  reverb sat 8 dB under the dry sound in the climax. Aim (by measurement, not yet by ear):
  6–9 dB under for ambient and slow orchestral music, 9–13 dB for orchestral tutti and ballads,
  14 dB or more for dense rock and electronic mixes;
- special effects go on their own bus or channel: a `shimmer` bus with a high-pass after it, a
  ping-pong `delay` (`ping_pong: "on"`, `mix` 0.15–0.25) and a slow `autopan` (`rate` 0.05–0.1 Hz)
  on bells or arps.

## 5. Panorama

- seat the families like a stage, but **keep the weight in the middle**: basses and tuba within
  ±0.15, cellos at 0.25, violins −0.3, a second high string part further out (−0.45), choir
  voices mirrored (−0.2 / +0.2);
- `stereo {bass_mono: 120}` first on the master makes everything below 120 Hz mono;
- targets: `balance_db_left_minus_right` within ±1 dB for the whole mix and for each section,
  `stereo_correlation` between 0.2 and 0.8 (lower: check in mono, something cancels).

## 6. Dynamics of the whole piece

`bar_rms_db` must still draw the form, but the listener must hear the quiet bars:

- the first and last musical bars above about −36 dB rms; an opening at −42 dB is silence on most
  speakers. Lift the instrument that carries it with volume automation;
- the quiet sections 8–12 dB under the climax, not 14–20. A slow ride on the master trim does it
  without touching the balance:

  ```
  music_automation set target="master.stereo.gain"
      points=[[1,-1],[14,-1],[15,-2],[20,-3],[21,-4],[28,-4],[29,-2.5],[33,-1]]
  ```
  (a `stereo` fx first on the master is the trim; 3 dB of ride is enough);
- do not use a master compressor to do this on orchestral or ambient music.

## 7. Master

Chain: `stereo {gain, bass_mono}` → `eq {hp: 25–30, high_gain: 1–1.5 at 9 kHz}` → `limiter`.

- with the limiter bypassed, set the trim so the peak of the loudest section is −2…0 dBFS;
- then `limiter {gain: 1–3, ceiling: -1}`: it should take 1–2 dB off the loudest peaks and
  nothing elsewhere. More gain than 3–4 dB flattens `bar_rms_db`;
- loudness: −18…−14 LUFS for orchestral and ambient, −14…−9 for rock and electronic.

## Done when

- [ ] `clipped_samples: 0`, pre-limiter peak ≤ 0 dBFS, limiter gain ≤ 3 dB;
- [ ] no `muddy` / `boxy` / `harsh` / `low-heavy` hints; no band above ~40 % in the loudest
      section unless the genre asks for it;
- [ ] in every section the tune is the loudest pitched channel, harmony 3–4 dB under, pads lower;
- [ ] the reverb's level was measured with the mute test and is in the range for the genre;
- [ ] left / right within ±1 dB, correlation 0.2–0.8, lows mono;
- [ ] `bar_rms_db` draws the form, quiet sections 8–12 dB under the climax, first bar audible;
- [ ] LUFS in the genre's range;
- [ ] the rough mix is kept (`*_premix`) and the report gives the numbers before and after.

`iskhod_theme`, before → after: mid 40 → 37 %, presence 3 → 7 %, bass 21 → 18 %, left − right
−0.6 → 0.0 dB, reverb 11 → 8 dB under the dry sound, first bar −42 → −35 dB, the opening
13.5 → 12 dB and the first statement of the theme 10.5 → 8.5 dB under the climax,
−17.4 → −16.1 LUFS with the limiter taking about 1 dB.
