# Research Library Status Tracker — Lane 1 (Games & Engines) — Batch 012

- **Batch ID:** `research-library-lane1-b012-v1`
- **Lane:** `lane-1 (games-and-engines)`
- **Base Commit:** `66322fc81563cf03714e2569b624b9eb26a09f50` (`origin/main`)
- **Tracking Epics:** `Refs #20785`, `Refs #28437` (ROC Arcade Catalog)
- **Last Updated (UTC):** `2026-12-21T11:15:00Z`
- **Verification:** `compiled_by_producer: false` (`statically_audited_only` — docs-only batch; 0 broken relative links, clean `git diff --cached --check`, clean `git apply --check`)
- **Canonical Game Catalog Note:** Honors `doc/roc-arcade-program/games/` with zero per-game duplication.

## Completed & Added Items (Batch 012)

| slug | category | lane | status | last_researched_at | next_refresh_at | related_items | issue/PR link | key takeaways | gaps |
| :--- | :--- | :--- | :--- | :--- | :--- | :--- | :--- | :--- | :--- |
| `uxn-varvara-16bit-fantasy-computer` | `software-tool` | `lane-1` | `r2-complete` | `2026-12-21` | `2027-03-21` | [`permacomputing-minimal-vm-game-preservation.md`](topics-concepts/permacomputing-minimal-vm-game-preservation.md), [`roc.md`](software-tools/roc.md) | `Refs #20785`, `#28437` | 32-op stack VM + 64 KiB RAM + 16-device event-vector Varvara model compiles to <30 KiB Wasm; clean blueprint for pure deterministic host ABIs. | Benchmark Uxntal vs. Wasm-4 host overhead on low-end Android; evaluate Varvara-like minimal device table for ROC Arcade. |
| `retro-arcade-sound-chips-ym2612-ym2151-nes-apu-synthesis` | `topic-concept` | `lane-1` | `r2-complete` | `2026-12-21` | `2027-03-21` | [`nuked-opn2-ymfm-chip-emulators.md`](software-tools/nuked-opn2-ymfm-chip-emulators.md), [`mml-webaudio-chiptune.md`](software-tools/mml-webaudio-chiptune.md) | `Refs #20785`, `#28437`, `#28807` | Integer clock-divided PSG (NES 2A03) & logarithmic-domain Yamaha FM (`ymfm` BSD-3-Clause) deliver bit-exact chiptune synthesis inside Wasm `AudioWorklet` without browser `OscillatorNode` drift. | Band-limited resampling (`Blip_Buffer`) benchmarks in Wasm; integrating optional 2-op/4-op FM voices into `id-audio-mml`. |
| `arcade-scoring-combo-timers-attract-mode-rank-systems` | `topic-concept` | `lane-1` | `r2-complete` | `2026-12-21` | `2027-03-21` | [`id-leaderboard-v1.md`](protocols-standards/id-leaderboard-v1.md), [`id-run-v1.md`](protocols-standards/id-run-v1.md), [`deterministic-replay-overlays.md`](topics-concepts/deterministic-replay-overlays.md) | `Refs #20785`, `#28437`, `#27664` | Risk-reward chaining, score-gated extends, hard boss timers (anti-milking), transparent rank gauges, and `<2 KiB` deterministic input-driven attract modes define high-replayability arcade design. | Define standard ROC Arcade Caravan (2-min) & attract-mode replay schema under `id-run-v1`. |
| `nuked-opn2-ymfm-chip-emulators` | `software-tool` | `lane-1` | `r1-starter` | `2026-12-21` | `2027-03-21` | [`retro-arcade-sound-chips-ym2612-ym2151-nes-apu-synthesis.md`](topics-concepts/retro-arcade-sound-chips-ym2612-ym2151-nes-apu-synthesis.md) | `Refs #20785`, `#28437` | Contrasts BSD-3-Clause clock-independent `ymfm` against LGPL-2.1+ die-shot-accurate `Nuked-OPN2`. | Wasm binary size, CPU % in `AudioWorklet`, and Rust binding ergonomics. |
| `gbstudio-gbdk2020-gameboy-dev` | `software-tool` | `lane-1` | `r1-starter` | `2026-12-21` | `2027-03-21` | [`uxn-varvara-16bit-fantasy-computer.md`](software-tools/uxn-varvara-16bit-fantasy-computer.md) | `Refs #20785`, `#28437` | Single `.gbsproj` compiles to real `.gb`/`.gbc` ROMs and web players under strict `160x144` / 10-sprites-per-scanline constraints. | GBVM overhead vs. GBDK-2020 C; hUGEDriver tracker integration. |
| `permacomputing-minimal-vm-game-preservation` | `topic-concept` | `lane-1` | `r1-starter` | `2026-12-21` | `2027-03-21` | [`uxn-varvara-16bit-fantasy-computer.md`](software-tools/uxn-varvara-16bit-fantasy-computer.md) | `Refs #20785`, `#28437` | Minimal VMs (Uxn, CHIP-8/XO-CHIP, BytePusher) enable decades-long game preservation with tiny re-implementable hosts. | Formal complexity comparison vs. Wasm MVP; archival packaging checklist for ROC Arcade. |

## Recursively Queued Next-Batch Candidates (Lane 1)

- `nuked-opn2-ymfm-chip-emulators` (upgrade `r1` → `r2` with Wasm `AudioWorklet` benchmarks & Rust FFI)
- `gbstudio-gbdk2020-gameboy-dev` (upgrade `r1` → `r2` with GBVM, hUGEDriver & tile/sprite budget lessons)
- `permacomputing-minimal-vm-game-preservation` (upgrade `r1` → `r2` comparing CHIP-8/XO-CHIP, Uxn, and Wasm MVP)
- `vgm-audio-register-log-format` (new `r1`/`r2` — VGM cycle-accurate sound-chip register playback format)
- `caravan-mode-score-attack-arcade-design` (new `r1`/`r2` — 2-minute/5-minute fixed-time score-attack design for mobile & web leaderboards)
