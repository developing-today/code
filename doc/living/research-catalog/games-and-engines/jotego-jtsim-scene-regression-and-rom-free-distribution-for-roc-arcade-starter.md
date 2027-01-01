# JOTEGO `jtsim` Scene Regression & ROM-Free Distribution Patterns for Arcade Catalogs

- **Slug**: `jotego-jtsim-scene-regression-and-rom-free-distribution-for-roc-arcade-starter`
- **Category**: Arcade Catalog Governance & Automated Verification
- **Lane**: `games-and-engines` (Lane 1)
- **Status**: `r2` (complete)
- **Last Researched**: `2026-12-24`
- **Next Refresh**: `2027-06-24`
- **Related Items**:
  - [JOTEGO jtcores (1,250+ Titles, Sep 2026): Multi-Target FPGA Preservation, jtsim Scene Verification & KiCAD PCB Schematics](./jotego-jtcores-1250-titles-jtsim-scenes-and-kicad-pcb-preservation-2026.md)
  - [JOTEGO jtcores, JTFRAME, SuperStation One & Analogue Pocket openFPGA Arcade (2026)](./jotego-jtcores-jtframe-superstation-one-and-analogue-pocket-openfpga-arcade-2026.md)
  - [JOTEGO JTFRAME, jtsim Scene Verification & MRA Catalog Patterns for ROC Arcade](./jotego-jtframe-jtsim-scene-verification-and-mra-catalog-patterns-for-roc-arcade.md)
  - [ROC Arcade Program Census](../../../roc-arcade-program/CENSUS.md)
  - [ROC Arcade Program Requirements](../../../roc-arcade-program/REQUIREMENTS.md)
- **Tracking**: `Refs #20785`, `Refs #28437`

## 1. Executive Summary

JOTEGO's **`jtcores`** repository demonstrates how a single engineering pipeline can sustain **1,250+ arcade titles** (as of September 2026) across multiple FPGA targets while keeping catalog metadata, automated regression testing, and copyrighted ROM assets strictly separated ([jotego/jtcores](https://github.com/jotego/jtcores), [jtframe.md](https://github.com/jotego/jtcores/blob/master/modules/jtframe/doc/jtframe.md)). Rather than hand-maintaining game tables or bundling proprietary ROM binaries, **`jtframe`** generates platform manifests (`.mra`, Pocket JSON, `.rom` metadata, and the release `jtbin/game_list`) directly from declarative per-core configuration files (`cfg/macros.def`, `cfg/mem.yaml`, `cfg/mmr.yaml`, `cfg/files.yaml`, `cfg/mame2mra.toml`), while **`jtsim`** pairs deterministic `.cab` cabinet input scripts with golden frame/audio regression harnesses (`cfg/reg.yaml`, `run_regression.sh`) and a `JTFRAME_ROMLESS` mode for clean-room test cores ([sim.md](https://github.com/jotego/jtcores/blob/master/modules/jtframe/doc/sim.md)).

## 2. Architecture & Declarative Pipeline

`jtframe` separates _what a game core needs_ (`cores/<core>/cfg/*`) from _how a target platform wraps and builds it_ (`$JTFRAME/target/<target>/*`):

| Layer                   | Source Artifact                                  | Generated Output                                               | Governance Guarantee                                                       |
| ----------------------- | ------------------------------------------------ | -------------------------------------------------------------- | -------------------------------------------------------------------------- |
| Macro & Target Config   | `cfg/macros.def` + `--target=<target>`           | `core.def`, `defmacros.h`, `.qpf`/`.qsf`, `cfgstr`             | Single source of truth across synthesis (`jtcore`) and Verilator (`jtsim`) |
| Memory & Registers      | `cfg/mem.yaml`, `cfg/mmr.yaml`, `cfg/files.yaml` | Memory RTL, MMR Verilog modules, `filtered.f`                  | Identical file lists and register layouts between hardware and simulation  |
| Catalog & ROM Metadata  | `cfg/mame2mra.toml` + `mame.xml`                 | `.mra`, Pocket JSON, `jtbin/game_list`                         | Human-readable lists and downloadable indexes are strictly source-derived  |
| Scene & Regression Spec | `*.cab`, `cfg/reg.yaml`, `cfg/cheat.yaml`        | `frames/frame_%05d.png`, `test.wav`, `scenes/<frame>/dump.bin` | Deterministic per-frame replay validated against manual golden references  |

## 3. History & Evolution

1. **Multi-target consolidation (`jtframe`)**: Early FPGA arcade cores maintained separate Quartus projects and file lists per board (MiST, MiSTer, SiDi, Analogue Pocket). `jtframe` unified them under YAML file lists and template expansion (`jtframe parse`, `jtframe cfgstr`, `jtframe files`).
2. **ROM-free legal hygiene**: `jtcores` explicitly prohibits distributing compiled core binaries alongside copyrighted ROMs; MRA files describe checksums, byte-swaps, and offsets so end users supply their own ROM sets (`jtframe mra`, `jtframe mra2rom`) ([jotego/jtcores](https://github.com/jotego/jtcores), [Issue #614](https://github.com/jotego/jtcores/issues/614)).
3. **Cabinet script & scene-dump standardization (2025–2026)**: Recent `sim.md` updates (commit `78f3ece`, December 2026) standardized 0-based `.cab` frame numbering (`line 0` = reset frame, `line N` = video frame `N` saved as `frames/frame_%05d.png`), `CAB line 1 active from frame <n>` offset diagnostics, `capture N` periodic hardware capture scheduling (`N, N+100, N+200...`), and `JTFRAME_ROMLESS` for ROM-free test cores ([sim.md](https://github.com/jotego/jtcores/blob/master/modules/jtframe/doc/sim.md)).

## 4. Mechanics, Protocols & State Models

### 4.1 Deterministic `.cab` Cabinet Input State Machine

- **Pre-flight validation**: `jtsim file.cab` validates the entire script before launching Verilator.
- **Frame-locked application**: One expanded line is applied per video frame at the rising edge of `LVBL` after vertical-blank processing completes.
- **DSL primitives**: Optional frame repeat counts, button tokens (`coin`, `1p`, `up`, `b1`; player two uses `2` prefix such as `2coin`, `2b1`), `loop`/`repeat` blocks, `=frame` absolute waits (`=4000` produces 4,001 lines), `dipsw=<hex-value>` overrides, `tracing_on` (equivalent to `jtsim -w <frame>`), and `cheat=<name>` (resolves SDRAM byte writes in `cfg/cheat.yaml` keyed by MAME setname/machine and rejects cross-target cheats).
- **Scene checkpointing (`dump` & `-s <scene>`)**: A `dump` action triggers an IOCTL state dump into `scenes/<frame>/dump.bin`, which can be replayed directly via `jtsim -s <frame>` (storing private scene data under `$JOTEGO/scenes/<core>/<setname>` via a local `scenes` symlink) ([jtframe/README.md](https://github.com/jotego/jtcores/blob/master/modules/jtframe/README.md)).

### 4.2 Regression Harness (`run_regression.sh` & `reg.yaml`)

- `<core>/cfg/reg.yaml` enumerates active setnames and hyphenated option variants (e.g., `1942-flip`); omitted setnames are skipped by CI.
- Running `run_regression.sh --check --push` reads ROMs from `$MAME/`, compares generated `frames/` and `test.wav` against `$REGRUNS/<core>/<setname>/valid/{frames.zip,audio.zip}`, and copies mismatches to `{not_checked,fail}/`. Golden reference frames and audio must always be promoted to `valid/` manually.
- `JTFRAME_ROMLESS` in `cfg/macros.def` lets clean-room or synthetic test cores generate an empty local `rom.bin`, decoupling simulator verification from MAME ROM sets.

## 5. Benchmarks & Performance

Primary simulator timing measurements from `jtcores/modules/jtframe/doc/sim.md` on the **Roc'n Rope** core (10 frames plus ROM loading):

| Simulator                  | Version     | VCD / No Video | No VCD / Video | No VCD / No Video | Notes                                                                                                      |
| -------------------------- | ----------- | -------------- | -------------- | ----------------- | ---------------------------------------------------------------------------------------------------------- |
| **Verilator**              | 4.224       | `0'30"`        | `0'12"`        | —                 | Simulates `jtgame` top only; no 4-state logic; `make -j` parallel builds unless `JTFRAME_SIM_REGRESSION=1` |
| **Icarus Verilog**         | 12.0        | —              | —              | `15'50"`          | Full Verilog simulation                                                                                    |
| **ModelSim Intel Starter** | vsim 2020.1 | `17'`          | `16'`          | `16'`             | Supports mixed VHDL/Verilog                                                                                |

**ROM-load acceleration**: Full SDRAM download simulation runs at `1/270 ns` (`3.7 MHz` simulated vs. `1.2 MHz` / `800 ns` measured on MiSTer), so developers cache `sdram_bank?.bin` once via `jtsim -load -d NOMAIN -q` or `jtutil sdram`, then iterate directly against pre-loaded banks ([sim.md](https://github.com/jotego/jtcores/blob/master/modules/jtframe/doc/sim.md)).

## 6. Trade-Offs & Failure Modes

- **Frame-offset drift**: Cores whose reset latency differs from the canonical 0-based rule emit `CAB line 1 active from frame <n>` (`n != 1`), shifting PNG captures by `n - 1` frames; `-load` also shifts frame indices by ROM download duration.
- **2-state vs. 4-state blind spots**: Verilator's ~80× speedup (`0'12"` vs. `15'50"`) drops X/Z 4-state propagation and skips full board-wrapper (`sys/`) simulation (MiSTer `sys` files require manual edits to simulate).
- **Golden reference maintenance**: Manual promotion to `$REGRUNS/.../valid/` prevents accidental rubber-stamping of regressions, but raises review cost when intentional rendering or audio fixes alter outputs across dozens of variants.
- **ROM-hack & patch hygiene**: Embedding original ROM bytes in patch definitions risks copyright contamination; JOTEGO favors external IPS/patch references in MRA metadata rather than redistributing patched binaries ([Issue #614](https://github.com/jotego/jtcores/issues/614)).

## 7. Cross-Platform, Wasm & Android Implications

- **Clean-room binary separation**: Separating declarative game manifests from user-supplied or clean-room assets maps directly to browser/Wasm and Android app-store distribution policies (zero copyrighted third-party ROMs inside bundles).
- **Deterministic headless replay**: A pure frame-indexed input script (`.cab` equivalent) plus deterministic RNG/tick stepping lets the exact same golden scene fixture execute in native Rust/Roc CI, headless browser/Wasm, and Android instrumentation without GPU-driver non-determinism.
- **Orientation & viewport normalization**: Verilator rotates vertical cores by default unless `-norotate` is passed; cross-platform visual golden tests must similarly pin canvas orientation, DPR (`1.0`), and pixel format before hashing frames.

## 8. Evidence Classification

### Verified Facts

- `jtcores` lists 1,250+ supported titles as of September 2026, auto-generates `jtbin/game_list` from source on every release, and prohibits bundling compiled cores with copyrighted ROMs ([jotego/jtcores](https://github.com/jotego/jtcores)).
- `jtsim` validates `.cab` scripts pre-run, applies inputs at rising `LVBL`, numbers lines from 0 (`=4000` → 4,001 lines), supports `dump`, `capture N`, `dipsw=`, `cheat=` (`cfg/cheat.yaml`), and `JTFRAME_ROMLESS`, and runs `run_regression.sh --check --push` against `$REGRUNS/<core>/<setname>/valid/` ([sim.md](https://github.com/jotego/jtcores/blob/master/modules/jtframe/doc/sim.md)).
- Roc'n Rope 10-frame + ROM-load timings in `sim.md` are `0'12"` (Verilator no-VCD/video), `0'30"` (Verilator VCD/no-video), `15'50"` (Icarus Verilog), and `16'`–`17'` (ModelSim).

### Vendor / Project Claims

- JOTEGO's README states that all JT cores follow the `JTFRAME` methodology and that `JTFRAME` supports additional FPGA platforms beyond those published in `JTBIN` ([jtframe/README.md](https://github.com/jotego/jtcores/blob/master/modules/jtframe/README.md)).

### Speculation & Open Design Questions

- Whether per-frame PNG hashing in ROC Arcade CI should use exact SHA-256 pixel digests (strictest for pure software/canvas renderers) or perceptual SSIM thresholds when WebGPU/Android hardware rasterizers are involved remains an open engineering trade-off.

## 9. Primary Citations

1. [jotego/jtcores README](https://github.com/jotego/jtcores) — 1,250+ titles (Sep 2026), source-derived `jtbin/game_list`, ROM-free distribution policy, GPLv3, `JTKICAD`.
2. [jotego/jtcores `modules/jtframe/doc/sim.md`](https://github.com/jotego/jtcores/blob/master/modules/jtframe/doc/sim.md) — `jtsim`, `.cab` frame numbering, `capture N`, `dump`, `JTFRAME_ROMLESS`, simulator benchmarks, `reg.yaml` & `run_regression.sh`.
3. [jotego/jtcores `modules/jtframe/doc/jtframe.md`](https://github.com/jotego/jtcores/blob/master/modules/jtframe/doc/jtframe.md) — `jtframe` synthesis/simulation/MRA generators (`cfgstr`, `mem`, `mmr`, `files`, `mra`, `mra2rom`).
4. [jotego/jtcores `modules/jtframe/README.md`](https://github.com/jotego/jtcores/blob/master/modules/jtframe/README.md) — `$JOTEGO/scenes/<core>/<setname>` layout and shared Go build cache.
5. [jotego/jtcores Issue #614](https://github.com/jotego/jtcores/issues/614) — ROM-hack copyright hygiene and external IPS patch references in MRA metadata.

## Supplemental: Relevance to `developing-today/code`

- **ROC Arcade (`doc/roc-arcade-program/`, `#28437`)**: Enforce that `CENSUS.md` and `CENSUS.json` are strictly generated from per-cartridge `app.toml` manifests (mirroring `jtbin/game_list`), and adopt a declarative `.cab`-style deterministic input replay fixture (`scenes/<scene>.json` or `.cab`) + `reg.yaml`-style manifest for every cartridge so CI validates frame/state determinism without manual playtesting.
- **Roc (`pkgs/id/apps/*/core/App.roc`)**: Because pure Roc `App.roc` game cores are inherently `JTFRAME_ROMLESS` (clean-room logic with zero external ROM blobs), golden scene tests can replay frame-indexed input scripts directly against `step(model, input)` and assert exact state/frame digests in milliseconds.
- **`id` & Super**: Content-addressed cartridge bundles in `id` can ship declarative manifest + clean-room assets only, while Super's host shell can support deterministic replay/checkpoint dumps (`dump` equivalent) for bug reports and spectator verification.
- **Launchpad (Android) & Fleet**: Launchpad can verify downloaded cartridge manifests against source-derived catalog indexes before mounting, and Fleet CI workers can run headless golden-scene regressions in parallel (analogous to `jtsim` + `run_regression.sh --check`) with manual golden-frame promotion gates.

## Living Roc Host ABI Cross-Reference

Scene-regression harnesses and ROM-free Roc Arcade starter builds under `pkgs/id/` run over host platforms implementing the living Roc host ABI contracts audited at `a3293598e282`:

- **World sandbox (`roc-world`):** [`pkgs/id/examples/roc-world/ABI.md`](../../../../pkgs/id/examples/roc-world/ABI.md) (16 `plaza_*` Wasm exports + linear `memory` + optional Roc Wasm32 linker stack globals trio `__stack_pointer`/`__stack_low`/`__stack_high`; `plaza_abi_version() -> 1`, `plaza_compiler_dialect_version() -> 1` for `roc-v1`, `plaza_state_codec_version() -> 1` for `utf8-text-v1`; 8 `roc_*` callbacks in `platform.roc`), matching [`pkgs/id/crates/id-worlds/src/sandbox.rs`](../../../../pkgs/id/crates/id-worlds/src/sandbox.rs).
- **Browser Wasm (`roc-web-wasm`):** [`pkgs/id/examples/roc-web-wasm/ABI.md`](../../../../pkgs/id/examples/roc-web-wasm/ABI.md) (14 `web_*` Wasm exports + linear `memory`; `web_abi_version() -> 1`; 8 `roc_*` callbacks in `platform.roc`).
- **Stdio host (`roc-stdio`):** [`pkgs/id/examples/roc-stdio/platform.roc`](../../../../pkgs/id/examples/roc-stdio/platform.roc) (3 `roc_*` callbacks: `roc_init`, `roc_update`, `roc_view` on `x64musl` and `arm64musl`).
