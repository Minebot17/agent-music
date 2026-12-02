# Installing agent-music

agent-music is one native binary. You build it from source (about a minute), optionally download
instrument libraries, and register the binary as an MCP server in the client your agent runs in.

- [1. Requirements](#1-requirements)
- [2. Build](#2-build)
- [3. Check that it works](#3-check-that-it-works)
- [4. Sound libraries](#4-sound-libraries)
- [5. Connect an MCP client](#5-connect-an-mcp-client) — Claude Code, Claude Desktop, Cursor, VS Code, Codex CLI, others
- [6. Install the agent skill](#6-install-the-agent-skill)
- [7. Updating](#7-updating)
- [8. Troubleshooting](#8-troubleshooting)

> **Prebuilt binaries.** When a version is tagged, the
> [Releases](https://github.com/Minebot17/agent-music/releases) page carries archives for Windows,
> Linux and macOS with the binary, the examples, the scripts and the skill. Unpack one, put
> libraries into the `sounds/` folder next to the binary and continue at
> [step 3](#3-check-that-it-works). Building from source works everywhere and is described below.

## 1. Requirements

| | required | notes |
|---|---|---|
| [Rust](https://rustup.rs) (stable) | yes | developed with Rust 1.92; any recent stable toolchain should do |
| Git | yes | to clone the repository and the sound libraries |
| C toolchain / linker | yes | the MSVC build tools on Windows, Xcode command-line tools on macOS, `build-essential` on Linux |
| ffmpeg on `PATH` | no | MP3 / M4A export and comparing with MP3 references; WAV and FLAC need nothing |
| Python 3.8+ | no | only for `scripts/mcp_client.py` (drive the server over MCP from a script) |
| disk space | — | 3 MB for the program; 1.1 GB for the recommended sounds, about 7 GB for all of them |

Works on Windows 10/11, macOS (Apple Silicon and Intel) and Linux (x86-64, arm64). No audio
device, GPU or display is used.

### Windows

1. Install the **Visual Studio Build Tools** with the *Desktop development with C++* workload
   (<https://visualstudio.microsoft.com/visual-cpp-build-tools/>) — `rustup` asks for it if missing.
2. Install Rust with `rustup-init.exe` from <https://rustup.rs>, or:
   ```powershell
   winget install Rustlang.Rustup
   ```
3. Git: `winget install Git.Git`. Optional: `winget install Gyan.FFmpeg`, `winget install Python.Python.3.12`.

Open a new terminal afterwards so `cargo` is on `PATH`.

### macOS

```bash
xcode-select --install                                           # compiler and linker
curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh   # Rust
brew install ffmpeg                                              # optional
```

### Linux (Debian / Ubuntu; other distributions have the same packages)

```bash
sudo apt install build-essential git curl bzip2 unzip
curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh
sudo apt install ffmpeg python3                                  # optional
```

## 2. Build

```bash
git clone https://github.com/Minebot17/agent-music.git
cd agent-music
cargo build --release
```

The binary is `target/release/agent-music` (`target\release\agent-music.exe` on Windows), about
2 MB, with no runtime dependencies. You can leave it there — it finds the repository's `sounds/`
folder by itself — or copy it anywhere together with a `sounds/` folder next to it.

## 3. Check that it works

```bash
target/release/agent-music tools                        # prints the 11 tool schemas as JSON
target/release/agent-music run examples/quickstart.json # renders out/quickstart.wav (20 s), no sounds needed
python scripts/mcp_client.py examples/quickstart.json   # the same over real MCP stdio (optional)
```

On Windows PowerShell write `.\target\release\agent-music.exe` instead of
`target/release/agent-music`. The last call of `run` prints the loudness and spectrum of the render;
`out/quickstart.png` shows its waveform and spectrogram.

## 4. Sound libraries

Without libraries you have the synthesizers (`synth`, `fm`, `wavetable`, `granular`), sounds
designed inside a project and synthesized `guitar` / `drums` / `piano` (which sound like a
chiptune). Recorded instruments come from free SFZ libraries and a General MIDI SoundFont, which
are downloaded into `sounds/`:

```bash
scripts/fetch_sounds.sh                  # recommended set: soundfont drums piano impulses (~1.1 GB)
scripts/fetch_sounds.sh orchestra sax    # add libraries by name
scripts/fetch_sounds.sh all              # everything (~7 GB on disk)
scripts/fetch_sounds.sh --list           # what each name contains
```

```powershell
# Windows (PowerShell); the same names work
powershell -ExecutionPolicy Bypass -File scripts\fetch_sounds.ps1
powershell -ExecutionPolicy Bypass -File scripts\fetch_sounds.ps1 orchestra sax
```

| name | library | size | licence |
|---|---|---|---|
| `soundfont` | MuseScore General — 309 General MIDI instruments and drum kits | 216 MB | MIT |
| `drums` | MuldjordKit — rock drum kit, 16 microphones | 347 MB | CC-BY-4.0 |
| `piano` | Salamander Grand Piano V3 — Yamaha C5, 16 velocity layers | 1.2 GB | CC-BY-3.0 |
| `impulses` | EMT 140 plate + Voxengo halls and rooms, for the `convolver` effect | 34 MB | CC-BY / free |
| `orchestra` | VSCO-2 CE — strings, brass, woodwinds, harp, timpani, mallets, organ | 3.1 GB | CC0 |
| `sax` | MTG Solo Saxophones + Weresax | 300 MB | CC-BY-4.0 / CC0 |
| `tuba` | War Tuba | 138 MB | CC0 |
| `banjo` | FlameStudios Kay 5-string banjo | 406 MB | GPL-3.0 |
| `jazzdrums` | Virtuosity Drums — jazz kit | 1.2 GB | CC0 |

The electric guitar and bass libraries the rock examples use (METAL-GTX and Standard Bass V2 by
Unreal Instruments) cannot be downloaded by a script — see
[sounds/CREDITS.md → Manual downloads](../sounds/CREDITS.md#manual-downloads). Any other `.sfz`
library or `.sf2` SoundFont can simply be unpacked into `sounds/`.

Check what the engine finds:

```bash
target/release/agent-music run examples/list_sounds.json
```

> Music rendered with the CC-BY libraries (drums, piano, saxophones, plate reverb) must credit
> their authors. The credit lines are in [sounds/CREDITS.md](../sounds/CREDITS.md).

Where libraries are looked up: `./sounds` in the server's working directory, then a `sounds/`
folder next to the binary or up to four levels above it. `AGENT_MUSIC_SOUNDFONT=<file.sf2>`
chooses the default SoundFont.

## 5. Connect an MCP client

The server speaks MCP over stdio and takes no arguments, so every client needs only the full path
of the binary. Below, replace `/path/to/agent-music` with the folder you cloned. On Windows the
command is `C:\path\to\agent-music\target\release\agent-music.exe`; in JSON write it with forward
slashes (`C:/path/to/agent-music/target/release/agent-music.exe`) or doubled backslashes.

Optional settings go into the client's `env` block: `AGENT_MUSIC_THREADS` (render threads, default
all cores) and `AGENT_MUSIC_SOUNDFONT`.

**Output paths** in tool calls (`out/song.wav`) are relative to the working directory the client
starts the server in. Claude Code starts it in your project folder; other desktop apps may use
their own folder — ask the agent to use absolute paths there.

### Claude Code

```bash
# available in every project
claude mcp add --scope user agent_music -- /path/to/agent-music/target/release/agent-music
```

```powershell
# Windows, from the agent-music folder
claude mcp add --scope user agent_music -- "$PWD\target\release\agent-music.exe"
```

Use `--scope project` instead to write a `.mcp.json` that is shared with a project, or create one
by hand:

```json
{ "mcpServers": { "agent_music": { "command": "/path/to/agent-music/target/release/agent-music" } } }
```

Check with `claude mcp list`, or `/mcp` inside a session. The tools appear as
`mcp__agent_music__music_*`. Start a new session after registering or rebuilding.

### Claude Desktop

Settings → Developer → Edit Config opens `claude_desktop_config.json`
(`%APPDATA%\Claude\` on Windows, `~/Library/Application Support/Claude/` on macOS). Add:

```json
{
  "mcpServers": {
    "agent_music": {
      "command": "/path/to/agent-music/target/release/agent-music",
      "env": { "AGENT_MUSIC_THREADS": "8" }
    }
  }
}
```

Restart Claude Desktop. Ask for absolute output paths, e.g. *"render it to
C:/Users/me/Music/song.wav"*.

### Cursor

`~/.cursor/mcp.json` (all projects) or `.cursor/mcp.json` (one project):

```json
{ "mcpServers": { "agent_music": { "command": "/path/to/agent-music/target/release/agent-music" } } }
```

### VS Code (GitHub Copilot agent mode)

`.vscode/mcp.json` in a workspace, or *MCP: Add Server* from the command palette:

```json
{ "servers": { "agent_music": { "type": "stdio", "command": "/path/to/agent-music/target/release/agent-music" } } }
```

### OpenAI Codex CLI

`~/.codex/config.toml`:

```toml
[mcp_servers.agent_music]
command = "/path/to/agent-music/target/release/agent-music"
```

### Other clients

Gemini CLI (`~/.gemini/settings.json`), Windsurf, Zed, Cline and any other client that launches
stdio servers use the same three facts: transport `stdio`, command = the binary, no arguments.
Several clients and agents may run their own copies at the same time, or share one server: each
agent creates its own project and passes `project_id` on every call.

### Without a client

`agent-music run calls.json` executes a JSON list of tool calls in-process, and
`python scripts/mcp_client.py calls.json` sends them over real MCP stdio — useful for scripts, CI
and for rebuilding a piece from its saved calls. See [GETTING_STARTED.md](GETTING_STARTED.md).

## 6. Install the agent skill

`.claude/skills/agent-music/` is an [Agent Skill](https://platform.claude.com/docs/en/agents-and-tools/agent-skills/overview)
that teaches an agent how to compose with these tools: planning a piece, notation, arranging,
the mix pass, genre notes, and every pitfall met while writing the examples. Inside this repository
Claude Code loads it automatically. To use it in every project, copy it to your personal skills
folder and tell it where the repository is:

```bash
mkdir -p ~/.claude/skills
cp -r .claude/skills/agent-music ~/.claude/skills/
sed -i.bak "s#<repo>#$PWD#g" ~/.claude/skills/agent-music/SKILL.md ~/.claude/skills/agent-music/references/engine.md
rm ~/.claude/skills/agent-music/SKILL.md.bak ~/.claude/skills/agent-music/references/engine.md.bak
```

```powershell
New-Item -ItemType Directory -Force "$HOME\.claude\skills" | Out-Null
Copy-Item -Recurse -Force .claude\skills\agent-music "$HOME\.claude\skills\"
$repo = (Get-Location).Path -replace '\\', '/'
foreach ($f in "SKILL.md", "references\engine.md") {
  $p = "$HOME\.claude\skills\agent-music\$f"
  [IO.File]::WriteAllText($p, ([IO.File]::ReadAllText($p) -replace '<repo>', $repo))   # UTF-8 without BOM
}
```

Other agents can read the same Markdown files: point them at `SKILL.md` and the `references/`
folder, or paste the relevant parts into their instructions.

## 7. Updating

```bash
git pull
cargo build --release
```

A running MCP session keeps the binary it started with; start a new session to get the new tools.
On Windows the build fails with *"Access is denied"* while any client still runs the old
`agent-music.exe` — close those sessions (or end the process in Task Manager) first.

## 8. Troubleshooting

| symptom | what to do |
|---|---|
| the `music_*` tools do not appear | check the path in the client config (run that exact command in a terminal: it should wait silently for input); restart the client or start a new session; in Claude Code run `/mcp` |
| `error: linker 'link.exe' not found` (Windows) | install the Visual Studio Build Tools with *Desktop development with C++* |
| `error: linker 'cc' not found` (Linux / macOS) | `sudo apt install build-essential` / `xcode-select --install` |
| *Access is denied* when rebuilding (Windows) | an MCP client still runs the old binary — close it, then build again |
| `sfz` library or impulse response "not found" | run `agent-music run examples/list_sounds.json` from the repository root; libraries must be in `./sounds` of the working directory or in `sounds/` next to the binary (up to four folders above it) |
| "no SoundFont found" | run `scripts/fetch_sounds.sh soundfont`, put any `.sf2` into `sounds/`, or set `AGENT_MUSIC_SOUNDFONT` |
| `mp3=true` writes `.m4a` | your ffmpeg has no MP3 encoder (no `libmp3lame`); AAC is written instead, WAV is always written |
| "ffmpeg not found on PATH" | install ffmpeg or render WAV only |
| renders land in an unexpected folder | relative output paths follow the server's working directory — use absolute paths |
| a library download stops with "quota exceeded" | only the Unreal Instruments archives (Google Drive) do that; download them in a browser |
| `fetch_sounds.ps1` "cannot be loaded because running scripts is disabled" | run it as `powershell -ExecutionPolicy Bypass -File scripts\fetch_sounds.ps1` |
| rendering uses all CPU cores | set `AGENT_MUSIC_THREADS` or start the server with `--threads N` |
