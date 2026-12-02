//! MCP tool schemas and the server instructions shown to every client.

use serde_json::{json, Value};

pub const INSTRUCTIONS: &str = r#"agent-music is a headless pattern-based DAW (channel rack -> patterns -> playlist -> mixer -> render). No GUI, no audio device: you write notes as text and get a WAV plus a written analysis of what it sounds like.

MODEL
- project: bpm, time signature, channels, patterns, song, mixer. music_project(action='create') returns project_id; pass it on every call when several agents share a server (calls on one project run in order, different projects run in parallel). Without project_id the most recently created/opened project is used.
- channel = one instrument + its own fx chain, volume (dB), pan, sends. Instruments, best first for real instruments: sfz (deeply sampled libraries in ./sounds: drum kits, grand piano, guitars, bass, orchestral strings / brass / woodwinds, saxophones...; catalog instrument=sfz lists what is installed), soundfont (a General MIDI bank: hundreds of recorded instruments of average quality - use it for what no sfz library covers). Electronic: synth (subtractive), fm (electric pianos, bells, mallets, FM basses), wavetable (moving timbres: evolving pads, wobble basses), granular (clouds and frozen pads cut from any sound). Your own sounds: sampler (one sound pitched by note) and kit (drum names -> sounds), both playing project samples made with music_sample. Last resort: synthesized guitar / drums / piano (chiptune-like).
- project samples (music_sample): sounds that belong to this project - designed from a recipe (layers of oscillators / noise with pitch, level and filter envelopes, then effects: kicks, snares, risers, impacts, lasers, tones), bounced from the song itself (resample, reverse, chop) or imported audio; edited with trim / pitch / speed / reverse / fade. action=help shows the recipe format with examples.
- pattern = a named block of bars holding notes for any number of channels (music_pattern action='set').
- song = patterns placed on the bar timeline (music_song). Bars are 1-based. Nothing sounds until patterns are placed.
- mixer: channel -> [fx] -> fader -> master (or a bus); sends go to buses (reverb/delay returns); a bus may play into another bus (output=); master fx last. A sidechain fx is ducked by another channel (source=<channel>).
- time: tempo_map changes the tempo, meter_map changes the time signature at a bar ([[5, "3/4"], [9, "4/4"]]); a pattern may have its own time_signature. music_project import_midi / export_midi exchange notes with other software.

NOTE ENTRY (tracks: {channel: notation})
- melody string: "E2/8 G2 A2/4 r/8 [E3 G3 B3]/2 | D3:min/1" - pitch (C4 = middle C = 60), '/8' note value (sticky; 4 quarter, 8 eighth, '.' dotted, 't' triplet) or '=1.5' beats, 'r' rest, '~' tie, '@100' velocity (sticky), flags after a note: ! accent, ? ghost, * palm mute (guitar), ' staccato, ^-2 slide in from two semitones below, &35 vibrato (cents), < crescendo, > diminuendo. Chords: "E2:5" power chord, ":min :maj :sus4 :min7 ..." or "[E2 B2 E3]". "( ... )x4" repeats a group. '|' bar lines are checked and reported if misplaced.
- step rows (drums): {"kick":"x---x---x---x---","snare":"----x-------x---","hat":"x-x-x-x-x-x-x-x-"} - 16th steps by default ("step":"1/8" to change), x hit, X accent, o ghost, - rest, ~ extend; \"E(5,16)\" writes a Euclidean rhythm. Short rows tile to fill the pattern.
- raw: [[start_beat, "E2", length_beats, velocity], ...].
- a list layers several voices on one channel: ["right hand ...", "left hand ..."] or [{step rows}, "r/1 | r/2 tom_hi/16 tom_hi tom_lo tom_lo ..."] (a beat plus a fill).

WORKFLOW
1. music_project create (bpm, time_signature). 2. music_channel add (instrument, preset, fx). 3. music_pattern set for each section. 4. music_song set sequence=["intro*2","verse*4",...] ("a+b" layers patterns). 5. music_analyze: read hints, bar_rms_db, spectrum, per-channel levels; fix; repeat (reference=<audio file> compares tone, loudness, dynamics and width with a finished recording). 6. music_render path=... (normalize=-1, mp3=true).
Use music_batch to send many calls in one round trip. music_channel/music_mixer action='catalog' list instruments, effects, presets and parameter ranges. Wrong names and out-of-range values are errors that list the valid ones.

You cannot hear: trust music_analyze. Aim for about -14..-9 LUFS with a limiter last on the master, no clipping, and a bar_rms_db curve that follows the intended dynamics (quiet intro, loud chorus)."#;

pub fn tools() -> Value {
    let pid = json!({"type": "string", "description": "Project to act on (from music_project create/open). Default: the most recent project."});
    json!([
        {
            "name": "music_project",
            "description": "Create, open, save, inspect and configure projects. action: create {name,bpm,time_signature,swing,sample_rate,tempo_map,meter_map} -> project_id | open {path} | import_midi {path, split_bars?, name?} -> a new project with one channel per MIDI track and patterns of split_bars bars | list | info (channels, patterns, samples, song, mixer in one view) | set {bpm,time_signature,swing,name,sample_rate,tempo_map,meter_map} | save {path} | export_midi {path} | undo | redo | close.",
            "inputSchema": {"type": "object", "properties": {
                "action": {"type": "string", "enum": ["create", "open", "import_midi", "list", "info", "set", "save", "export_midi", "undo", "redo", "close"]},
                "project_id": pid,
                "name": {"type": "string"},
                "bpm": {"type": "number", "description": "20..400"},
                "time_signature": {"type": "string", "description": "e.g. '4/4', '6/8'"},
                "swing": {"type": "number", "description": "0..1, delays every second 16th (1 = triplet feel)"},
                "tempo_map": {"type": "array", "description": "tempo changes: [[bar, bpm], ...], linear between points (accelerando / ritardando); two points 0.01 bar apart make a sudden change; [] = constant bpm", "items": {"type": "array", "items": {"type": "number"}}},
                "meter_map": {"type": "array", "description": "time-signature changes: [[bar, \"3/4\"], ...] (1-based whole bars; [] removes them). Set it before tempo_map and before placing clips by bar.", "items": {"type": "array"}},
                "split_bars": {"type": "integer", "description": "import_midi: length of the patterns the file is cut into (default 8; 0 = one pattern)"},
                "sample_rate": {"type": "integer", "description": "44100 (default) or 48000 etc."},
                "path": {"type": "string", "description": "project file for open/save (.amusic, JSON); .mid file for import_midi / export_midi"}
            }, "required": ["action"]}
        },
        {
            "name": "music_channel",
            "description": "Channels (instruments). action: add {name, instrument, preset?, params?, fx?, volume?, pan?, sends?, output?} | set {name, ...same fields, new_name?} | remove {name} | list | catalog {instrument?} (instruments, presets, parameter ranges). Instruments: sfz (deeply sampled libraries: sample=<.sfz file>, preset drum_kit / big_drum_kit / piano; prefer it for drums and piano when a library is installed), soundfont (recorded instruments; presets like piano, strings, violin, clean_guitar, rock_guitar (double-tracked, * = palm-muted samples; put an 'amp' fx after it), bass_pick, drums, power_drums - or patch=\"<name in the bank>\"; catalog instrument=soundfont search=<word> lists the bank), synth (electronic leads, pads, basses, risers), fm (epiano, bell, marimba, vibes, fm_bass, brass, organ, glass_pad...), wavetable (evolving_pad, vocal_pad, wobble_bass, digital_lead...; automate `position`), granular (sample=<project sample or audio file>: cloud, freeze_pad, stretch, shimmer, texture, glitch), sampler (sample=<project sample or audio file>; presets one_shot, looped, pad), kit (kit={drum name or note: project sample}; played like drums), and synthesized fallbacks guitar / drums / piano.",
            "inputSchema": {"type": "object", "properties": {
                "action": {"type": "string", "enum": ["add", "set", "remove", "list", "catalog"]},
                "project_id": pid,
                "name": {"type": "string", "description": "channel name: letters, digits, _ -"},
                "new_name": {"type": "string"},
                "instrument": {"type": "string", "enum": ["sfz", "soundfont", "synth", "fm", "wavetable", "granular", "sampler", "kit", "guitar", "drums", "piano"]},
                "kit": {"type": "object", "description": "kit instrument: {\"kick\": \"my_kick\", \"snare\": {\"sample\": \"my_snare\", \"gain\": -3, \"pan\": 0.1, \"tune\": 2, \"choke\": 0}, \"C4\": \"my_fx\"} - keys are drum names or notes, values are project samples (music_sample); null removes a piece; hat / pedal / openhat choke each other"},
                "patch": {"type": "string", "description": "soundfont only: choose the sound by (part of) its name in the bank, e.g. \"Violin\", \"Power\" (sets bank/program)"},
                "search": {"type": "string", "description": "catalog instrument=soundfont: list only bank presets containing this word"},
                "preset": {"type": "string", "description": "instrument preset (see catalog). Setting a preset clears earlier param overrides."},
                "params": {"type": "object", "description": "instrument parameter overrides {name: value}; null removes an override"},
                "sample": {"type": "string", "description": "sfz: path to an .sfz library file (relative paths are looked up in ./sounds; catalog instrument=sfz lists them). sampler / granular: name of a project sample (music_sample) or a WAV / FLAC path. soundfont: .sf2 path (default: $AGENT_MUSIC_SOUNDFONT or the first .sf2 in ./sounds)"},
                "volume": {"type": "number", "description": "fader, dB (0 = unity)"},
                "pan": {"type": "number", "description": "-1 left .. 1 right"},
                "mute": {"type": "boolean"},
                "solo": {"type": "boolean"},
                "fx": {"description": "the whole fx chain: list of \"kind\", \"kind:preset\" or {kind, preset?, <param>: value}", "type": ["array", "string", "object"]},
                "sends": {"type": "object", "description": "{bus_name: level_dB} post-fader sends"},
                "output": {"type": "string", "description": "bus name or 'master'"}
            }, "required": ["action"]}
        },
        {
            "name": "music_pattern",
            "description": "Patterns (piano roll / step sequencer). action: set {name, bars?, tracks:{channel: notation}} writes or replaces the listed tracks (mode='add' merges; a null track clears it; without bars a new pattern is as long as its longest track, rounded up to whole bars) | get {name, channel?} raw notes | view {name, channel?, grid?} text piano roll | list | copy {name, to, transpose?, channels?} | transform {name, channel?, transpose, shift, velocity, length, stretch, quantize, humanize_*, and modifiers: arp, strum, ratchet, thin, swing, legato, pedal, octave_double, voicing, velocity_ramp, vibrato/slide/shape} | modifiers (lists them) | clear {name, channel?} | remove {name}. Notation: melody string \"E2/8* E2* G2:5/4 r/8 [C3 E3 G3]/2\", step rows {\"kick\":\"x---x---\"}, raw [[beat,\"E2\",len,vel]], or a list of melody strings for several voices. The reply reports notes and beats per track and warns about notation that does not fit the pattern.",
            "inputSchema": {"type": "object", "properties": {
                "action": {"type": "string", "enum": ["set", "add", "get", "view", "list", "copy", "transform", "modifiers", "clear", "remove"]},
                "project_id": pid,
                "name": {"type": "string", "description": "pattern name"},
                "bars": {"type": "number", "description": "pattern length in bars"},
                "beats": {"type": "number", "description": "pattern length in beats (alternative to bars)"},
                "time_signature": {"type": ["string", "null"], "description": "set: this pattern's own time signature, e.g. \"3/4\" or \"7/8\" (bar lines, `bars` and views follow it; null = the project's). Use with meter_map for sections in another meter."},
                "tracks": {"type": "object", "description": "{channel_name: melody string | step-row object | raw note list | [voices: melody strings and/or step-row objects] | null}"},
                "mode": {"type": "string", "enum": ["replace", "add"]},
                "channel": {"type": "string"},
                "channels": {"type": ["array", "string"], "items": {"type": "string"}},
                "to": {"type": "string", "description": "copy: new pattern name"},
                "grid": {"type": "number", "description": "view: beats per column (default 0.25)"},
                "transpose": {"type": "number", "description": "semitones (drums are not transposed)"},
                "shift": {"type": "number", "description": "move notes, beats"},
                "velocity": {"type": "number", "description": "velocity multiplier"},
                "length": {"type": "number", "description": "note length multiplier"},
                "stretch": {"type": "number", "description": "time stretch (2 = half-time; also scales the pattern length when no channel is given)"},
                "quantize": {"type": "number", "description": "snap starts to this grid, beats"},
                "humanize_timing": {"type": "number", "description": "random timing offset, beats (0.01 is subtle)"},
                "humanize_velocity": {"type": "number", "description": "random velocity variation 0..1"},
                "seed": {"type": "integer"},
                "arp": {"description": "transform: turn chords into arpeggios: \"up\" | \"down\" | \"updown\" | \"random\" | \"played\" or {mode, rate: \"1/16\", octaves, gate}", "type": ["string", "object"]},
                "strum": {"type": "number", "description": "transform: delay between the notes of a chord, beats (0.02-0.05 = a guitar strum); strum_dir down|up|alt"},
                "strum_dir": {"type": "string", "enum": ["down", "up", "alt"]},
                "ratchet": {"type": "integer", "description": "transform: split every note into n fast repeats (rolls, tremolo)"},
                "thin": {"type": "number", "description": "transform: keep each note with this probability 0..1"},
                "swing": {"type": "number", "description": "transform: swing only this part, 0..1"},
                "legato": {"type": "boolean", "description": "transform: every note lasts until the next one"},
                "pedal": {"type": "boolean", "description": "transform: notes ring to the end of their bar (piano sustain pedal)"},
                "octave_double": {"type": "integer", "description": "transform: add a copy of the part this many semitones away (12 or -12)"},
                "voicing": {"type": "string", "enum": ["drop2", "spread"], "description": "transform: re-voice chords"},
                "velocity_ramp": {"type": "array", "items": {"type": "number"}, "description": "transform: [from, to] velocity multipliers across the pattern (build-ups)"},
                "vibrato": {"type": "number", "description": "transform: vibrato depth in cents on notes of at least min_beats"},
                "slide": {"type": "number", "description": "transform: slide into those notes from this many semitones (-2 = from below)"},
                "shape": {"type": "string", "enum": ["cresc", "dim", "none"], "description": "transform: swell or fade inside those notes"},
                "min_beats": {"type": "number", "description": "transform: shortest note that gets vibrato / slide / shape (default 1)"}
            }, "required": ["action"]}
        },
        {
            "name": "music_song",
            "description": "Arrangement (playlist). action: set {sequence:[\"intro*2\", \"verse+drums_a*4\", {pattern, repeat, transpose, channels}]} places patterns one after another ('a+b' layers them; shorter layers loop) - or set {clips:[{pattern, bar, repeat?, transpose?, channels?}]} for free placement | add {pattern, bar, repeat?, transpose?, channels?} | remove {pattern?, bar?} | clear | view (timeline: which pattern and how many notes per channel in every bar). Bars are 1-based.",
            "inputSchema": {"type": "object", "properties": {
                "action": {"type": "string", "enum": ["set", "add", "remove", "clear", "view"]},
                "project_id": pid,
                "sequence": {"type": "array", "description": "patterns in playing order", "items": {"type": ["string", "object"]}},
                "clips": {"type": "array", "items": {"type": "object"}},
                "pattern": {"type": "string"},
                "bar": {"type": "number", "description": "1-based start bar"},
                "repeat": {"type": "integer"},
                "transpose": {"type": "integer"},
                "channels": {"type": ["array", "string"], "items": {"type": "string"}, "description": "play only these channels of the pattern"}
            }, "required": ["action"]}
        },
        {
            "name": "music_mixer",
            "description": "Mixer. action: get | set {strip, volume?, pan?, mute?, solo?, sends?, output?} (strip = channel, bus or 'master'; a list of strips sets all of them; a bus output may be another bus) | add_bus {name, fx?, volume?, output?} | remove_bus {name} | add_fx {strip, fx, index?} | set_fx {strip, index|fx, params?, preset?, bypass?} | remove_fx {strip, index|fx} | catalog {fx?}. Effects: amp, eq, compressor, multiband, limiter, transient, gate, sidechain (source=<channel> ducks this strip), duck, reverb, shimmer, convolver (file=<impulse response>), delay, chorus, phaser, flanger, tremolo, autopan, wah, filter, drive, tape, vinyl, bitcrush, exciter, pitch, reverse, stutter, stereo. Volumes are dB. fx index is 1-based.",
            "inputSchema": {"type": "object", "properties": {
                "action": {"type": "string", "enum": ["get", "set", "add_bus", "remove_bus", "add_fx", "set_fx", "remove_fx", "catalog"]},
                "project_id": pid,
                "strip": {"type": ["string", "array"], "items": {"type": "string"}, "description": "channel name, bus name or 'master'"},
                "name": {"type": "string", "description": "bus name (add_bus / remove_bus)"},
                "volume": {"type": "number", "description": "dB"},
                "pan": {"type": "number"},
                "mute": {"type": "boolean"},
                "solo": {"type": "boolean"},
                "sends": {"type": "object", "description": "{bus: dB}; null removes a send"},
                "output": {"type": "string"},
                "fx": {"description": "add_fx: \"kind\", \"kind:preset\", {kind, preset?, <param>: value, source?: channel (sidechain), file?: impulse response (convolver)} or a list. set_fx / remove_fx / catalog: the fx kind.", "type": ["string", "object", "array"]},
                "index": {"type": "integer", "description": "1-based position in the chain"},
                "preset": {"type": "string"},
                "params": {"type": "object"},
                "bypass": {"type": "boolean"}
            }, "required": ["action"]}
        },
        {
            "name": "music_automation",
            "description": "Automate a parameter over the song. action: set {target, points:[[bar, value], ...]} | remove {target} | clear | list. Targets: '<strip>.volume' (dB), '<strip>.pan', '<channel>.<instrument param>' (e.g. 'lead.cutoff'), '<strip>.<fx kind>.<param>' or '<strip>.fx<N>.<param>' (e.g. 'master.filter.cutoff'), '<channel>.send.<bus>' (send level in dB: reverb or delay throws; the send must exist). Linear between points, bars are 1-based and may be fractional.",
            "inputSchema": {"type": "object", "properties": {
                "action": {"type": "string", "enum": ["set", "remove", "clear", "list"]},
                "project_id": pid,
                "target": {"type": "string"},
                "points": {"type": "array", "items": {"type": "array", "items": {"type": "number"}}}
            }, "required": ["action"]}
        },
        {
            "name": "music_analyze",
            "description": "Render in memory and describe the sound: LUFS, peak, clipping, stereo correlation, spectrum share per band, RMS per bar, a bars x frequency heatmap, level of every channel, and hints about problems. Use from_bar/to_bar for a section and channels=[...] to listen to some channels alone. image=<path.png> also writes a waveform + spectrogram picture. reference=<audio file> adds a comparison with a finished recording (tone per band, loudness, dynamics, stereo width).",
            "inputSchema": {"type": "object", "properties": {
                "project_id": pid,
                "reference": {"type": "string", "description": "a finished recording to compare with (WAV / FLAC; MP3 and others need ffmpeg)"},
                "from_bar": {"type": "number"},
                "to_bar": {"type": "number", "description": "last bar to include"},
                "channels": {"type": ["array", "string"], "items": {"type": "string"}, "description": "only these channels (solo)"},
                "image": {"type": ["string", "boolean"], "description": "PNG path (or true for a temp file)"},
                "inline_image": {"type": "boolean", "description": "also return the PNG as an image block"},
                "tail": {"type": "number", "description": "max seconds of reverb tail after the end (default 6)"}
            }}
        },
        {
            "name": "music_render",
            "description": "Render the song (or a bar range) to a WAV file; returns loudness stats and hints. Options: bits 16|24|32, normalize=<peak dBFS, e.g. -1>, stems=true (one file per channel), mp3=true (needs ffmpeg), image=<png>, channels=[...] solo, from_bar/to_bar, tail, full=true for the complete analysis.",
            "inputSchema": {"type": "object", "properties": {
                "project_id": pid,
                "path": {"type": "string", "description": "output .wav path"},
                "bits": {"type": "integer", "enum": [16, 24, 32]},
                "normalize": {"type": "number", "description": "target peak, dBFS (<= 0)"},
                "stems": {"type": "boolean"},
                "mp3": {"type": "boolean"},
                "from_bar": {"type": "number"},
                "to_bar": {"type": "number"},
                "channels": {"type": ["array", "string"], "items": {"type": "string"}},
                "tail": {"type": "number"},
                "sample_rate": {"type": "integer"},
                "image": {"type": ["string", "boolean"]},
                "inline_image": {"type": "boolean"},
                "reference": {"type": "string", "description": "a finished recording to compare the result with"},
                "full": {"type": "boolean"}
            }, "required": ["path"]}
        },
        {
            "name": "music_sample",
            "description": "Project-only sounds. action: design {name, recipe} synthesizes a sound from layers (kicks, snares, hats, risers, impacts, lasers, tones) | bounce {name, channels?, from_bar?, to_bar?, tail?, master?} renders part of the song into a sample | import {name, file} | edit {name, to?, trim:[s,s], speed, pitch, reverse, fade:[in_s,out_s], gain, normalize} (to = edit a copy) | get {name} | export {name, path} | remove {name} | list | help (recipe format and examples). The reply describes the sound (length, peak, where its energy is). Play samples with music_channel instrument=sampler (sample=<name>), kit (kit={kick: <name>}) or granular.",
            "inputSchema": {"type": "object", "properties": {
                "action": {"type": "string", "enum": ["design", "bounce", "import", "edit", "get", "export", "remove", "list", "help"]},
                "project_id": pid,
                "name": {"type": "string", "description": "sample name: letters, digits, _ -"},
                "recipe": {"type": "object", "description": "{length: seconds, seed?, layers: [{wave: sine|triangle|saw|square|noise|pink, freq: Hz or \"A2\", pitch_from?, pitch_to?, pitch_time?, voices?, detune?, fm_ratio?, fm_amount?, fm_decay?, delay?, attack?, hold?, decay?, sustain?, filter?: lp|hp|bp, cutoff?, cutoff_to?, sweep_time?, resonance?, level?, pan?}], drive?, fx?: [effects], fade_in?, fade_out?, reverse?, normalize?}"},
                "file": {"type": "string", "description": "import: WAV / FLAC path"},
                "to": {"type": "string", "description": "edit: write the result under this new name and keep the original"},
                "channels": {"type": ["array", "string"], "items": {"type": "string"}, "description": "bounce: only these channels"},
                "from_bar": {"type": "number"},
                "to_bar": {"type": "number"},
                "tail": {"type": "number", "description": "bounce: seconds of ring-out to keep (default 4)"},
                "master": {"type": "boolean", "description": "bounce: keep the master effects in the sample (default false)"},
                "trim": {"type": "array", "items": {"type": "number"}, "description": "edit: [start_s, end_s]"},
                "speed": {"type": "number", "description": "edit: 2 = twice as fast and an octave up"},
                "pitch": {"type": "number", "description": "edit: semitones (changes the length too)"},
                "reverse": {"type": "boolean"},
                "fade": {"type": "array", "items": {"type": "number"}, "description": "edit: [fade_in_s, fade_out_s]"},
                "gain": {"type": "number", "description": "edit: dB"},
                "normalize": {"type": "number", "description": "edit: peak in dBFS"},
                "path": {"type": "string", "description": "export: output .wav"}
            }, "required": ["action"]}
        },
        {
            "name": "music_theory",
            "description": "Music theory helper (no project needed). action: scale {key:'D minor', octave?} -> notes and triads | chord {chord:'A3:min7'} -> notes | progression {key:'D minor', numerals:'i VI III VII', octave?} -> chord tokens ready for melody notation.",
            "inputSchema": {"type": "object", "properties": {
                "action": {"type": "string", "enum": ["scale", "chord", "progression"]},
                "key": {"type": "string", "description": "'D minor', 'F# major', 'E phrygian', 'A pentatonic_minor' ..."},
                "chord": {"type": "string"},
                "numerals": {"type": "string", "description": "space separated: i VI III VII, bVII, V7, ii5 ..."},
                "octave": {"type": "integer", "description": "octave of the tonic (default 3)"}
            }, "required": ["action"]}
        },
        {
            "name": "music_batch",
            "description": "Run several tool calls in one round trip, in order. calls: [{tool:'music_channel', args:{...}}, ...]. Stops at the first error (earlier calls stay applied) and reports which call failed. A project created inside the batch is used by the following calls.",
            "inputSchema": {"type": "object", "properties": {
                "project_id": pid,
                "calls": {"type": "array", "items": {"type": "object", "properties": {"tool": {"type": "string"}, "args": {"type": "object"}}, "required": ["tool"]}}
            }, "required": ["calls"]}
        }
    ])
}
