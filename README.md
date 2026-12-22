# Digital-RS

An independent, native Rust rewrite of the [Digital](https://github.com/hneemann/Digital) logic
designer and simulator — same file formats, component library, analysis/synthesis tools and test
framework, with a fully redesigned GPUI interface and four hand-tuned themes.

> Status: **M0 (kickoff)** — workspace scaffolding, parity audit, design system, surpass plan
> and the canvas rendering spike are in place. Feature crates land through milestones M1–M4 (see
> `docs/PROJECT.md`).
>
> **Functional parity is the floor, not the ceiling.** The 146-item audit defines what must
> never be missing; [`docs/design/surpass.md`](docs/design/surpass.md) documents verified
> weaknesses in the original Java/Swing implementation and sets measurable Rust/GPUI surpass
> targets (SUP-01…18) for performance, reliability, diagnostics and ergonomics — without
> breaking `.dig`, CLI or test-vector semantics.

## License

GPL-3.0-or-later. See [LICENSE](LICENSE) and [NOTICE](NOTICE).

This project is based on Digital by Helmut Neemann and contributors (GPL-3.0). The only intentional
incompatibility: Java-component JARs are replaced by a **WASM plugin ABI** (see the parity matrix
in `docs/parity/`).

## Repository layout

| Path | Purpose |
| --- | --- |
| `crates/scene` | Platform-independent 2D schematic scene, camera, culling and draw-list builder |
| `crates/app` | GPUI 0.3 desktop shell (current rendering spike, being split into modules) |
| `docs/parity/` | Feature audit, component inventory, shortcuts, test corpus and CLI notes (generated from Digital master `d4f2825`) |
| `docs/design/` | Design brief, theme tokens, mockups and the surpass plan (`surpass.md`) |
| `.opencode/skills/` | Project-local design skills (Taste Skill, pinned upstream) |
| `scripts/` | Dev environment helpers |

Planned crates: `digital-core`, `digital-components`, `digital-analysis`, `digital-fsm`,
`digital-hdl`, `digital-formats`, `digital-scene`, `digital-ui`, `digital-cli`, `digital-app`,
`digital-plugin-host`.

## Prerequisites (Windows)

- Rust stable **x86_64-pc-windows-gnu** toolchain (the repo's `.cargo/config.toml` uses `rust-lld`
  and the rsproxy mirror configured for this network).
- `fxc.exe` + `d3dcompiler_47.dll` for GPUI's D3D11 HLSL build step:
  run `powershell -ExecutionPolicy Bypass -File scripts/fetch-fxc.ps1` (places them in
  `.tools/fxc/`, which is git-ignored).
- The repo expects the Cargo target directory on a roomy drive:
  `. .\scripts\dev.ps1` sets `CARGO_TARGET_DIR=E:\digital-rs-target`.

## Build & run

```powershell
. .\scripts\dev.ps1
cargo build -p digital-rs
cargo run -p digital-rs --release
cargo test
```

## Design references

The design system is documented in `docs/design/`. Four themes are supported and switchable live:

| Theme | Mood | Ground | Ink | Accent |
| --- | --- | --- | --- | --- |
| 墨线 Inkline | light, paper & ink | warm paper | near-black ink | vermillion seal red |
| 石墨 Graphite | dark, neutral | charcoal | off-white | copper |
| 蓝图 Blueprint | light, cyanotype | blueprint white/blue | blueprint ink | cyan-blue |
| 荧光 Phosphor | dark, CRT | deep green-black | phosphor green | bright green |

Exact tokens live in `docs/design/tokens.*` and are mirrored in `digital-ui`.

## Reference material (not committed)

- `D:\digital-ref\Digital` — Digital master source at `d4f2825`
- `D:\digital-ref\Digital-v0.31\Digital` — v0.31 release (JAR, 189 example `.dig` files, docs)

## CI & packaging

Current release scope is **Windows only** (decided 2026-12-22): GitHub Actions
(`.github/workflows/ci.yml`) builds and tests on `windows-latest`, and packaging is a Windows
NSIS installer + portable zip (per-user, no admin rights). macOS/Linux packaging and CI are
deferred until further notice; the code keeps cross-platform boundaries (config dir and paths
abstracted, no hard-coded business paths) so they can be resumed later.
