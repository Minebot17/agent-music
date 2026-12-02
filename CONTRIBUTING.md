# Contributing

Thanks for your interest! Bug reports, sound-quality feedback, new instruments and effects, docs
fixes and example pieces are all welcome.

## Reporting a problem

Open an issue with:

- your OS and how you run the server (which MCP client, or `agent-music run`);
- the smallest calls file (`[{"tool": ..., "args": {...}}, ...]`) that shows the problem — the
  calls the agent made are usually in its transcript, and `music_project save` writes the project;
- what you expected and what happened (the reply, the error, or what the render sounds like).

Musical feedback ("the snare preset sounds thin", "this SFZ library plays the wrong articulation")
is just as useful as crash reports — the engine was tuned by measurement and a few pairs of ears.

## Building and testing

```bash
cargo build --release
cargo test --release
target/release/agent-music run examples/quickstart.json          # smoke test, needs no sounds
python scripts/mcp_client.py examples/quickstart.json --batch    # the same over MCP stdio
```

CI builds and runs these on Linux, Windows and macOS for every push and pull request.

On Windows, `cargo build` cannot replace `agent-music.exe` while an MCP client runs it; close the
session first or build into another folder with `--target-dir`.

## Code map

| file | what lives there |
|---|---|
| `src/main.rs` | MCP stdio loop, project registry (one worker thread per project), CLI |
| `src/schema.rs` | tool schemas and the server instructions agents read on connect |
| `src/tools.rs` | tool handlers, text views, undo |
| `src/notation.rs`, `src/modify.rs` | note parsers, scales and chords; note modifiers, Euclidean rhythms |
| `src/project.rs` | the data model (serde structs; a project file is JSON) |
| `src/render.rs` | scheduler and the chunked parallel render pipeline |
| `src/inst/` | instruments: one file each |
| `src/fx.rs`, `src/fx2.rs`, `src/conv.rs` | effects |
| `src/params.rs` | table-driven parameters: validation, catalogs, presets, automation targets |
| `src/analyze.rs` | loudness, spectrum, hints, reference comparison, PNG |

Instruments and effects describe their parameters in static tables (`Kind` with `params` and
`presets`); validation, the `catalog` replies and automation targets all come from those tables, so
a new parameter only needs an entry there and code that reads it.

## Guidelines

- **Keep the agent in mind.** Every reply should tell the agent what happened and what to do next;
  errors list the valid names or ranges; nothing is silently clamped.
- **Determinism.** The same project must render bit-identical audio on any number of threads — no
  `thread_rng`, no time-dependent state; use the seeded `dsp::Rng`.
- **Memory and speed.** Do not load whole sample libraries; render in chunks; measure with the
  examples (`music_analyze` reports render time and × realtime).
- **Few dependencies.** The binary depends on serde, rayon, png and claxon; please discuss new
  crates in an issue first.
- **Docs.** When behaviour visible to an agent changes, update `src/schema.rs` and the skill
  references in `.claude/skills/agent-music/` in the same pull request.
- **Sounds.** Do not commit audio libraries. A new library goes into `sounds/CREDITS.md` (author,
  licence, source) and, if it is freely downloadable, into `scripts/fetch_sounds.sh` and `.ps1`.
- **Music.** Example pieces must be original or arrangements of public-domain tunes.

By contributing you agree that your contribution is licensed under the [MIT License](LICENSE).
