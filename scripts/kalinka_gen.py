"""Writes examples/kalinka_rock.json: a folk-metal arrangement of "Kalinka" (Ivan Larionov, 1860,
public domain) as a list of agent-music tool calls. The mix settings live in MIX below."""
import json

KIT = "MuldjordKit/DrumGizmo/MuldjordKit/Stereo/DrumGizmo MuldjordKit.sfz"
PIANO = "Salamander/SalamanderGrandPianoV3_44.1khz16bit/SalamanderGrandPianoV3.sfz"
GTX = "UnrealInstruments/UI_METAL-GTX/Programs/01-METAL-GTX Full.sfz"
BASS = "UnrealInstruments/Ui_Standard_Bass_V2/Standard_Bass_V2_KSOP/#Standard_Bass_V2_KSOP.sfz"

MIX = dict(drums=-3.5, gtr=-7, bass=-5, lead=-5, mando=0, acc=-1, piano=-1, violin=-2, strings=-6)


def call(tool, **args):
    return {"tool": tool, "args": args}


def bars(*b):
    return " | ".join(b)


def trem(*notes):
    """mandolin tremolo: (pitch, sixteenths) pairs"""
    return " ".join(f"({p}/16)x{n}" for p, n in notes)


calls = [{"_": "Kalinka, rock version. Melody: Ivan Larionov, 1860 (public domain). A minor, 41 bars, the tempo "
               "accelerates through every refrain (tempo_map), last refrain a whole tone up."}]

calls.append(call("music_project", action="create", name="kalinka_rock", bpm=96, time_signature="4/4",
                  tempo_map=[[1, 96], [3, 96], [7, 140], [11, 178], [15, 196], [15.01, 80], [16, 80], [16.01, 104],
                             [22, 104], [28, 114], [28.01, 140], [32, 184], [36, 206], [40, 216]]))
calls.append(call("music_mixer", action="add_bus", name="verb", volume=-2,
                  fx=[{"kind": "reverb", "preset": "hall", "mix": 1, "decay": 2.0, "lowcut": 260}]))

calls += [
    call("music_channel", action="add", name="drums", instrument="sfz", preset="big_drum_kit", sample=KIT, params={"overhead": 6},
         volume=MIX["drums"], fx=["compressor:drums", {"kind": "eq", "hp": 30, "high_gain": 1.5, "high_freq": 9000}],
         sends={"verb": -18}),
    call("music_channel", action="add", name="gtr", instrument="sfz", preset="rhythm_guitar", sample=GTX,
         params={"mute_keyswitch": 20}, volume=MIX["gtr"],
         fx=[{"kind": "amp", "preset": "rhythm", "drive": 0.85, "tight": 210, "bass": 0.15, "mid": 0.1,
              "treble": 0.4, "presence": 0.4, "gate": -48, "level": -14},
             {"kind": "eq", "hp": 90, "mid1_gain": -1, "mid1_freq": 300, "mid2_gain": 3, "mid2_freq": 3000}]),
    call("music_channel", action="add", name="bass", instrument="sfz", preset="bass_guitar", sample=BASS,
         params={"mute_keyswitch": 27}, volume=MIX["bass"],
         fx=[{"kind": "amp", "preset": "bass", "drive": 0.7, "tight": 70, "mid": 0.4, "treble": 0.4, "level": -18},
             {"kind": "eq", "hp": 35, "mid2_gain": 4, "mid2_freq": 1200}, "compressor:bass"]),
    call("music_channel", action="add", name="lead", instrument="sfz", preset="lead_guitar", sample=GTX,
         volume=MIX["lead"],
         fx=[{"kind": "amp", "preset": "lead", "tight": 220, "treble": 0.4, "presence": 0.4},
             {"kind": "delay", "time_ms": 130, "feedback": 0.15, "mix": 0.15}], sends={"verb": -10}),
    call("music_channel", action="add", name="mando", instrument="soundfont", patch="Mandolin",
         volume=MIX["mando"], pan=0.25, sends={"verb": -10}),
    call("music_channel", action="add", name="acc", instrument="soundfont", patch="Accordion",
         volume=MIX["acc"], pan=-0.25, sends={"verb": -12}),
    call("music_channel", action="add", name="piano", instrument="sfz", preset="piano", sample=PIANO,
         params={"width": 0.8}, volume=MIX["piano"], sends={"verb": -9}),
    call("music_channel", action="add", name="violin", instrument="soundfont", preset="violin",
         volume=MIX["violin"], sends={"verb": -6}),
    call("music_channel", action="add", name="strings", instrument="soundfont", preset="strings",
         volume=MIX["strings"], fx=[{"kind": "eq", "hp": 200}], sends={"verb": -6}),
    call("music_mixer", action="add_fx", strip="master",
         fx=[{"kind": "eq", "hp": 28, "high_gain": 1.5, "high_freq": 10000}, "compressor:glue",
             {"kind": "limiter", "gain": 3, "ceiling": -0.8}]),
]

# ---------------------------------------------------------------- intro
calls.append(call("music_pattern", action="set", name="intro", bars=2, tracks={
    "gtr": bars("E2:5/1!", "E2:52*/8 E2:52* E2:52* E2:52* E2:5/4! r/4"),
    "bass": bars("E2/1", "E2/8 E2 E2 E2 E2/4 r/4"),
    "acc": bars("[E4 G#4 B4]/1", "r/1"),
    "drums": bars("[kick crash]/4@120 r/2.", "tom_floor/8@95 tom_floor@102 tom_lo@108 tom_lo@114 [kick snare crash2]/4@127 r/4"),
    "lead": bars("r/1", "r/2. E5/4"),
}))

# ---------------------------------------------------------------- refrain (4 bars, pickup into the next one in its last beat)
CHUG = "E2:5/8! E2:52*/16 E2:52* E2:52*/8 E2:52*"
ACC_E = "r/8 [G#4 B4 D5]/8'"
ACC_A = "r/8 [A4 C5 E5]/8'"


def refrain(last_lead, last_mando, last_gtr, last_bass, last_acc):
    return {
        "lead": bars("D5/4 B4/8 C5 D5/4 B4/8 C5", "D5/4 C5/8 B4 A4/4 E5/8 E5", "D5/8 D5 B4 C5 D5/4 B4/8 C5", last_lead),
        "mando": bars(trem(("D6", 4), ("B5", 2), ("C6", 2), ("D6", 4), ("B5", 2), ("C6", 2)),
                      trem(("D6", 4), ("C6", 2), ("B5", 2), ("A5", 4), ("E6", 2), ("E6", 2)),
                      trem(("D6", 2), ("D6", 2), ("B5", 2), ("C6", 2), ("D6", 4), ("B5", 2), ("C6", 2)),
                      last_mando),
        "gtr": bars(f"{CHUG} {CHUG}", f"{CHUG} A2:5/4! A2:5/8 A2:5", f"{CHUG} {CHUG}", last_gtr),
        "bass": bars("E2/8 E2 B1 B1 E2 E2 B1 B1", "E2/8 E2 B1 B1 A1 A1 E2 E2", "E2/8 E2 B1 B1 E2 E2 B1 B1", last_bass),
        "acc": bars(f"({ACC_E})x4", f"({ACC_E})x2 ({ACC_A})x2", f"({ACC_E})x4", last_acc),
    }


calls.append(call("music_pattern", action="set", name="R", bars=4, tracks=refrain(
    "D5/4 C5/8 B4 A4/4 E5/4",
    trem(("D6", 4), ("C6", 2), ("B5", 2), ("A5", 4), ("E6", 4)),
    f"{CHUG} A2:5/4! E2:5/4",
    "E2/8 E2 B1 B1 A1 A1 E2 E2",
    f"({ACC_E})x2 {ACC_A} r/8 [G#4 B4 E5]/8'")))
# the same, but its last beat leads into the key change (F# is the dominant of B minor)
calls.append(call("music_pattern", action="set", name="R_mod", bars=4, tracks=refrain(
    "D5/4 C5/8 B4 A4/4 F#5/4",
    trem(("D6", 4), ("C6", 2), ("B5", 2), ("A5", 4), ("F#6", 4)),
    f"{CHUG} A2:5/4! F#2:5/4!",
    "E2/8 E2 B1 B1 A1 A1 F#2 F#2",
    f"({ACC_E})x2 {ACC_A} r/8 [A#4 C#5 F#5]/8'")))
# the same, ending on the tonic
calls.append(call("music_pattern", action="set", name="R_last", bars=4, tracks=refrain(
    "D5/4 C5/8 B4 A4/2",
    trem(("D6", 4), ("C6", 2), ("B5", 2), ("A5", 8)),
    f"{CHUG} A2:5/2!",
    "E2/8 E2 B1 B1 A1/2",
    f"({ACC_E})x2 [A4 C5 E5]/2")))

# ---------------------------------------------------------------- drum beats for the refrains
calls.append(call("music_pattern", action="set", name="d_half", bars=4, tracks={"drums": [
    {"kick": "X---------x-----", "snare": "--------X-------", "china": "x---x---x---x---"},
    bars("crash/4 r/2.", "r/1", "r/1", "r/2 snare/16@88 snare@94 snare@100 snare@106 snare@112 snare@118 snare@122 snare@127"),
]}))
calls.append(call("music_pattern", action="set", name="d_rock", bars=4, tracks={"drums": [
    {"kick": "X---x---X---x---", "snare": "----X-------X---", "hat": "x-x-x-x-x-x-x-x-", "crash": "X-------------------------------"},
    bars("r/1", "r/1", "r/1", "r/2. tom_mid/16@108 tom_mid@114 tom_lo@120 tom_floor@127"),
]}))
calls.append(call("music_pattern", action="set", name="d_polka", bars=4, tracks={"drums": [
    {"kick": "X---X---X---X---", "snare": "--X---X---X---X-", "openhat": "x---x---x---x---", "crash": "X-------------------------------"},
    bars("r/1", "r/1", "r/1", "r/2. snare/16@108 snare@114 tom_lo@120 tom_floor@127"),
]}))
calls.append(call("music_pattern", action="set", name="d_blast", bars=4, tracks={"drums": {
    "kick": "X-x-X-x-X-x-X-x-", "snare": "--X---X---X---X-", "china": "x---x---x---x---", "crash": "X---------------"}}))

# ---------------------------------------------------------------- "Ah!" - one held bar before the verse
calls.append(call("music_pattern", action="set", name="ah", bars=1, tracks={
    "lead": "E5/1", "violin": "E5/1", "gtr": "E2:5/1!", "bass": "E2/1", "acc": "[E4 G#4 B4]/1",
    "strings": "[E4 G#4 B4 E5]/1", "drums": "[kick crash crash2]/4@120 r/2.",
}))

# ---------------------------------------------------------------- verse: C major, lyrical, then a power ballad
VERSE = ["E5/4 G5 F5 E5/8 D5", "C5/2 G4", "E5/4 G5 F5 E5/8 D5", "C5/2 G4", "A4/4 A4/8 B4 D5 C5 B4 A4"]
ACC_V = bars("[E4 G4 C5]/2@70 [D4 G4 B4]", "[E4 G4 C5]/1", "[E4 G4 C5]/2 [D4 G4 B4]", "[E4 G4 C5]/1",
             "[E4 A4 C5]/2 [F4 A4 D5]", "[F4 A4 D5]/2 [E4 G#4 B4]")
calls.append(call("music_pattern", action="set", name="v1", bars=6, tracks={
    "violin": bars(*VERSE, "G4/4 F4 E4/2"),
    "lead": bars("r/1", "r/1", "r/1", "r/1", "r/1", "r/2. E5/4"),
    "piano": bars("C3/8@72 G3 C4 E4 G2 D3 G3 B3", "C3 G3 C4 E4 G4 E4 C4 G3", "C3 G3 C4 E4 G2 D3 G3 B3",
                  "C3 G3 C4 E4 G4 E4 C4 G3", "A2 E3 A3 C4 D3 A3 D4 F4", "D3 A3 D4 F4 E3 B3 E4 G#4"),
    "bass": bars("C2/2@60 G1", "C2/1", "C2/2 G1", "C2/1", "A1/2 D2", "D2/2 E2"),
    "acc": ACC_V,
    "drums": {"kick": "5-------4-------", "rim": "----4-------4---", "ride": "4-3-4-3-4-3-4-3-"},
}))
calls.append(call("music_pattern", action="set", name="v2", bars=6, tracks={
    "lead": bars(*VERSE, "G5/4 F5 E5 E5"),
    "gtr": bars("C3:5/2 G2:5", "C3:5/1", "C3:5/2 G2:5", "C3:5/1", "A2:5/2 D3:5", "D3:5/2 (E2:5/8!)x4"),
    "bass": bars("(C2/8)x4 (G1/8)x4", "(C2/8)x8", "(C2/8)x4 (G1/8)x4", "(C2/8)x8", "(A1/8)x4 (D2/8)x4", "(D2/8)x4 (E2/8)x4"),
    "strings": bars("[G4 C5 E5]/2 [G4 B4 D5]", "[G4 C5 E5]/1", "[G4 C5 E5]/2 [G4 B4 D5]", "[G4 C5 E5]/1",
                    "[A4 C5 E5]/2 [A4 D5 F5]", "[A4 D5 F5]/2 [G#4 B4 E5]"),
    "acc": ACC_V,
    "piano": bars("[C3 G3 C4 E4]/2@84 [G2 D3 G3 B3]", "[C3 G3 C4 E4]/1", "[C3 G3 C4 E4]/2 [G2 D3 G3 B3]", "[C3 G3 C4 E4]/1",
                  "[A2 E3 A3 C4]/2 [D3 A3 D4 F4]", "[D3 A3 D4 F4]/2 [E3 B3 E4 G#4]"),
    "drums": [
        {"kick": "X-----x---x-----", "snare": "--------X-------", "ride": "x---x---x---x---"},
        bars("crash/4 r/2.", "r/1", "crash2/4 r/2.", "r/1", "r/1",
             "r/2 snare/16@86 snare@92 snare@98 snare@104 snare@110 snare@116 snare@122 snare@127"),
    ],
}))

# ---------------------------------------------------------------- ending (written in A minor, played a tone up)
calls.append(call("music_pattern", action="set", name="end", bars=2, tracks={
    "gtr": bars("A2:5/4! r E2:5! E2:5!", "A2:5/1!"),
    "bass": bars("A1/4 r E2 E2", "A1/1"),
    "lead": bars("A4/4 r E5 E5", "A5/1"),
    "mando": bars("(A5/16)x4 r/4 (E6/16)x4 (E6/16)x4", "(A6/16)x16"),
    "acc": bars("[A4 C5 E5]/4' r [G#4 B4 E5]' [G#4 B4 E5]'", "[A4 C5 E5]/1"),
    "strings": bars("[A4 C5 E5]/4 r [G#4 B4 E5] [G#4 B4 E5]", "[A4 C5 E5 A5]/1"),
    "drums": bars("[kick crash]/4@127 r [kick snare]@120 [kick snare]@124", "[kick crash crash2 china]/4@127 r/2."),
}))

calls.append(call("music_song", action="set", sequence=[
    "intro",
    {"pattern": "R+d_half", "channels": ["lead", "gtr", "bass", "drums"]},
    {"pattern": "R+d_rock", "channels": ["lead", "gtr", "bass", "acc", "drums"]},
    "R_last+d_polka",
    "ah", "v1", "v2",
    "R+d_rock", "R_mod+d_polka",
    {"pattern": "R_last+d_blast", "transpose": 2},
    {"pattern": "end", "transpose": 2},
]))

calls.append(call("music_project", action="save", path="out/kalinka_rock.amusic"))
calls.append(call("music_render", path="out/kalinka_rock.wav", mp3=True, image="out/kalinka_rock.png", full=True, tail=2.5))

out = '[\n' + ',\n'.join(' ' + json.dumps(c, ensure_ascii=False) for c in calls) + '\n]\n'
open('examples/kalinka_rock.json', 'w', encoding='utf-8', newline='\n').write(out)
print(len(calls), 'calls written')
