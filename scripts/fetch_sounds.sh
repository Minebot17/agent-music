#!/usr/bin/env bash
# Download the free sound libraries agent-music plays into ./sounds.
#
#   scripts/fetch_sounds.sh                 # recommended set: soundfont drums piano impulses (~1.1 GB download)
#   scripts/fetch_sounds.sh orchestra sax   # pick libraries by name
#   scripts/fetch_sounds.sh all             # everything that can be downloaded by a script (~7 GB on disk)
#   scripts/fetch_sounds.sh --list          # what is available
#   scripts/fetch_sounds.sh --dry-run all   # print the commands only
#
# Needs git, curl, tar (with bzip2) and unzip (or python3). SOUNDS_DIR=<folder> installs elsewhere
# (the engine looks in ./sounds and in sounds/ next to its build). Libraries already present are
# skipped. Sources and licences: sounds/CREDITS.md. The METAL-GTX guitar and Standard Bass libraries
# cannot be fetched by a script; see sounds/CREDITS.md for the manual steps.
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
SOUNDS="${SOUNDS_DIR:-$ROOT/sounds}"
DRY=0

LIBS="soundfont drums piano impulses orchestra sax tuba banjo jazzdrums"
DEFAULT="soundfont drums piano impulses"

describe() {
  case "$1" in
    soundfont) echo "MuseScore General SoundFont - 309 General MIDI instruments (MIT, 216 MB)" ;;
    drums)     echo "MuldjordKit - multi-microphone rock drum kit (CC-BY-4.0, 347 MB)" ;;
    piano)     echo "Salamander Grand Piano V3 (CC-BY-3.0, 489 MB download, 1.2 GB unpacked)" ;;
    impulses)  echo "EMT 140 plate (CC-BY) + Voxengo halls and rooms - impulse responses for the convolver (34 MB)" ;;
    orchestra) echo "VSCO-2 CE chamber orchestra - strings, brass, woodwinds, harp, timpani, mallets (CC0, 3.1 GB)" ;;
    sax)       echo "MTG Solo Saxophones (CC-BY-4.0, 108 MB) + Weresax alto (CC0, 195 MB)" ;;
    tuba)      echo "War Tuba - solo tuba and tuba trio (CC0, 138 MB)" ;;
    banjo)     echo "FlameStudios Kay 5-string banjo (GPL-3.0, 406 MB)" ;;
    jazzdrums) echo "Virtuosity Drums - jazz kit played with sticks (CC0, 1.2 GB)" ;;
  esac
}

run() {
  echo "+ $*"
  if [ "$DRY" = 0 ]; then "$@"; fi
}

have() { [ -e "$SOUNDS/$1" ] && { echo "  already installed: sounds/$1"; return 0; }; return 1; }

clone() { # clone <repo url> <folder> [branch]
  local url="$1" dir="$SOUNDS/$2" branch="${3:-}"
  have "$2" && return 0
  if [ -n "$branch" ]; then
    run git -c core.autocrlf=false clone --depth 1 --branch "$branch" "$url" "$dir"
  else
    run git -c core.autocrlf=false clone --depth 1 "$url" "$dir"
  fi
  run rm -rf "$dir/.git"
}

download() { # download <url> <file>
  run curl -fL --retry 3 -o "$2" "$1"
}

unzip_to() { # unzip_to <zip> <folder>
  if command -v unzip >/dev/null 2>&1; then
    run unzip -q -o "$1" -d "$2"
  else
    run python3 -m zipfile -e "$1" "$2"
  fi
}

fetch() {
  echo "== $1: $(describe "$1")"
  case "$1" in
    soundfont)
      have MuseScore_General.sf2 && return 0
      download "http://ftp.osuosl.org/pub/musescore/soundfont/MuseScore_General/MuseScore_General.sf2" "$SOUNDS/MuseScore_General.sf2"
      [ -e "$SOUNDS/MuseScore_General_License.md" ] || download "http://ftp.osuosl.org/pub/musescore/soundfont/MuseScore_General/MuseScore_General_License.md" "$SOUNDS/MuseScore_General_License.md"
      ;;
    drums)
      clone https://github.com/sfzinstruments/DrumGizmo.MuldjordKit.git MuldjordKit ;;
    piano)
      have Salamander && return 0
      local tmp="$SOUNDS/.salamander.tar.bz2"
      download "https://archive.org/download/SalamanderGrandPianoV3/SalamanderGrandPianoV3_44.1khz16bit.tar.bz2" "$tmp"
      run mkdir -p "$SOUNDS/Salamander"
      run tar -xjf "$tmp" -C "$SOUNDS/Salamander"
      run rm -f "$tmp"
      ;;
    impulses)
      local emt="$SOUNDS/impulses/emt140"
      if ! have impulses/emt140; then
        run mkdir -p "$emt"
        for tone in bright medium dark; do
          for n in 1 2 3 4 5; do
            download "https://raw.githubusercontent.com/oramics/sampled/master/IR/EMT140-Plate/samples/emt_140_${tone}_${n}.wav" "$emt/emt_140_${tone}_${n}.wav"
          done
        done
      fi
      if ! have impulses/voxengo; then
        local zip="$SOUNDS/.voxengo.zip" tmpdir="$SOUNDS/.voxengo"
        download "https://www.voxengo.com/files/impulses/IMreverbs.zip" "$zip"
        unzip_to "$zip" "$tmpdir"
        run mkdir -p "$SOUNDS/impulses/voxengo"
        if [ "$DRY" = 0 ]; then
          find "$tmpdir" -type f \( -iname '*.wav' -o -iname 'license*' \) -exec mv -f {} "$SOUNDS/impulses/voxengo/" \;
        else
          echo "+ move the .wav files and license.txt from $tmpdir to $SOUNDS/impulses/voxengo"
        fi
        run rm -rf "$zip" "$tmpdir"
      fi
      ;;
    orchestra)
      clone https://github.com/sgossner/VSCO-2-CE.git VSCO2CE SFZ ;;
    sax)
      clone https://github.com/sfzinstruments/MTG.SoloSax.git MTG_SoloSax
      clone https://github.com/sfzinstruments/karoryfer.weresax.git Weresax
      ;;
    tuba)
      clone https://github.com/sfzinstruments/karoryfer.war-tuba.git WarTuba ;;
    banjo)
      clone https://github.com/sfzinstruments/FlameStudios.Kay5StringBanjo.git Kay5StringBanjo ;;
    jazzdrums)
      clone https://github.com/sfzinstruments/virtuosity_drums.git VirtuosityDrums ;;
    *)
      echo "unknown library '$1' (choose from: $LIBS, all)" >&2
      exit 2 ;;
  esac
}

want=()
for a in "$@"; do
  case "$a" in
    --dry-run|-n) DRY=1 ;;
    --list|-l)
      for l in $LIBS; do printf '  %-10s %s\n' "$l" "$(describe "$l")"; done
      echo "  (no arguments = $DEFAULT; 'all' = every library above)"
      exit 0 ;;
    -h|--help) sed -n '2,14p' "$0"; exit 0 ;;
    all) want+=($LIBS) ;;
    *) want+=("$a") ;;
  esac
done
[ ${#want[@]} -eq 0 ] && want=($DEFAULT)

run mkdir -p "$SOUNDS"
for l in "${want[@]}"; do fetch "$l"; done

cat <<EOF

Done. Installed libraries are in $SOUNDS.
Electric guitar and bass (METAL-GTX, Standard Bass V2 by Unreal Instruments) must be downloaded by hand:
see "Manual downloads" in sounds/CREDITS.md. Check what the engine sees with:
  agent-music run examples/list_sounds.json
EOF
