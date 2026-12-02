# Sound libraries used by this project

The audio files themselves are not committed (see `.gitignore`); this file records where they come
from and under which terms. Music rendered with the CC-BY libraries must credit their authors —
copy the relevant lines below into the track's description.

| folder / file | what | author | licence | source |
|---|---|---|---|---|
| `MuldjordKit/` | multi-microphone rock/metal drum kit (Tama Superstar), SFZ + FLAC, 347 MB | Lars Muldjord / DrumGizmo team; SFZ mapping by kinwie | CC-BY-4.0 | https://github.com/sfzinstruments/DrumGizmo.MuldjordKit |
| `Salamander/` | Salamander Grand Piano V3 (Yamaha C5, 16 velocity layers), SFZ + WAV 44.1 kHz/16-bit, 489 MB packed | Alexander Holm | CC-BY-3.0 | https://archive.org/details/SalamanderGrandPianoV3 |
| `UnrealInstruments/UI_METAL-GTX/` | METAL-GTX: electric guitar recorded direct, many articulations, a different take on each stereo side, SFZ + FLAC, 1.3 GB | Unreal Instruments | free; no credit required; the samples may not be modified or redistributed (see the Japanese readme inside the folder) | https://sfzinstruments.github.io/guitars/metal_gtx/ |
| `UnrealInstruments/Ui_Standard_Bass_V2/` | Standard Bass V2: electric bass recorded direct, SFZ + FLAC, 244 MB | Unreal Instruments | same terms | https://sfzinstruments.github.io/basses/standard_bass/ |
| `MTG_SoloSax/` | MTG Solo Saxophones: soprano, alto, tenor and baritone, 2-3 velocity layers, round robins, SFZ + FLAC, 108 MB | samples by the Music Technology Group, Universitat Pompeu Fabra (freesound.org/people/MTG); SFZ by kinwie | CC-BY-4.0 | https://github.com/sfzinstruments/MTG.SoloSax |
| `Weresax/` | alto saxophone, two dynamics, two microphones, SFZ + WAV, 195 MB | Karoryfer Samples | CC0 | https://github.com/sfzinstruments/karoryfer.weresax |
| `WarTuba/` | solo tuba and tuba trio: staccatissimo, staccato, sustain, SFZ + WAV, 138 MB | Karoryfer Samples | CC0 | https://github.com/sfzinstruments/karoryfer.war-tuba |
| `Kay5StringBanjo/` | FlameStudios Kay 5-string banjo, SFZ + FLAC, 406 MB | Gary Campion (FlameStudios); SFZ conversion by S. Christian Collins | GPL-3.0 (see `LICENSE.txt` in the folder) | https://github.com/sfzinstruments/FlameStudios.Kay5StringBanjo |
| `VSCO2CE/` | VS Chamber Orchestra: Community Edition — strings (sections and solo), brass, woodwinds, harp, timpani, mallets, organ, upright piano, percussion; 75 SFZ patches + WAV, 3.1 GB | recorded by Sam Gossner and Simon Dalzell (Versilian Studios); sample cutting by Elan Hickler | CC0 | https://github.com/sgossner/VSCO-2-CE (branch `SFZ`) |
| `VirtuosityDrums/` | Virtuosity Drums: contemporary jazz kit played with sticks, several microphones, SFZ + FLAC | Versilian Studios / Virtuosity Musical Instruments, performed by Austin McMahon; SFZ by Karoryfer Samples | CC0 | https://github.com/sfzinstruments/virtuosity_drums |
| `impulses/emt140/` | 15 impulse responses of an EMT 140 plate reverb (bright / medium / dark, five decay settings each), WAV, 20 MB | Greg Hopkins | Creative Commons Attribution | https://github.com/oramics/sampled/tree/master/IR/EMT140-Plate |
| `impulses/voxengo/` | 38 modelled reverb impulse responses (halls, rooms, a church, a parking garage, four "Direct Cabinet" speaker models), WAV 44.1 kHz/16-bit, 14 MB | Aleksey Vaneev (Voxengo), made with Impulse Modeler | free for any use including commercial; no resale; redistribution only complete and with `license.txt` | https://www.voxengo.com/impulses/ |
| `MuseScore_General.sf2` | General MIDI SoundFont, 216 MB | S. Christian Collins, Frank Wen, Michael Cowgill and others (see `MuseScore_General_License.md`) | MIT | http://ftp.osuosl.org/pub/musescore/soundfont/MuseScore_General/ |

Credit lines:

- Drums: "MuldjordKit" by Lars Muldjord / DrumGizmo (CC BY 4.0).
- Piano: "Salamander Grand Piano V3" by Alexander Holm (CC BY 3.0).
- Plate reverb: EMT 140 impulse responses by Greg Hopkins (CC BY).
- Saxophones: "MTG Solo Saxophones", samples by MTG (Universitat Pompeu Fabra), SFZ by kinwie (CC BY 4.0).

## Installing

`scripts/fetch_sounds.sh` (Linux, macOS, Git Bash) and `scripts/fetch_sounds.ps1` (Windows) download
every library above except the two Unreal Instruments ones into this folder:

```
scripts/fetch_sounds.sh                # recommended: soundfont drums piano impulses (~1.1 GB)
scripts/fetch_sounds.sh all            # everything (~7 GB on disk)
scripts/fetch_sounds.sh --list         # names: soundfont drums piano impulses orchestra sax tuba banjo jazzdrums
```

## Manual downloads

METAL-GTX (electric guitar) and Standard Bass V2 (electric bass) by Unreal Instruments are free but
may not be redistributed, and the author hosts them as RAR archives on Google Drive, which often
answers "quota exceeded" to scripted downloads. Download them in a browser from the pages linked in
the table, then unpack each archive inside `sounds/UnrealInstruments/`:

- Windows 10/11: `C:\Windows\System32	ar.exe -xf <archive>.rar` (that tar could not unpack three
  files - two demo MIDI files and `Picking_Noise9_Mono.flac`; nothing else is affected), or 7-Zip;
- Linux / macOS: `unrar x <archive>.rar`, `7z x <archive>.rar` or `bsdtar -xf <archive>.rar`.

The result must be `sounds/UnrealInstruments/UI_METAL-GTX/Programs/01-METAL-GTX Full.sfz` and
`sounds/UnrealInstruments/Ui_Standard_Bass_V2/Standard_Bass_V2_KSOP/#Standard_Bass_V2_KSOP.sfz`.
Without them, use the SoundFont guitars (`instrument: "soundfont"`, `preset: "distortion_guitar"`,
`"bass_finger"`...) — the examples `rise_again.json` and `kalinka_rock.json` need the two libraries.
