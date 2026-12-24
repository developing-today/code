# Research Library Status Tracker — Lane 1 Batch `b056`

- **Lane**: `games-and-engines` (Lane 1)
- **Batch**: `lane1-b056`
- **Updated**: `2026-12-24`
- **Tracking**: `Refs #20785`, `Refs #28437`

## Completed & Refreshed in `lane1-b056`

| Slug                                                                        | Category                                              | Lane                | Status           | Last Researched | Next Refresh | Related Items                                                                                                                                                                             | Issue / Tracking             | Key Takeaways                                                                                                                                                                                                                                         | Gaps                                                                             |
| --------------------------------------------------------------------------- | ----------------------------------------------------- | ------------------- | ---------------- | --------------- | ------------ | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ---------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | -------------------------------------------------------------------------------- |
| `psxrecomp-and-wasm-first-static-recompilation-repsiman-and-ps2recomp-2026` | Retro Preservation, AOT Recompilation & Wasm Runtimes | `games-and-engines` | `r2`             | `2026-12-24`    | `2027-06-24` | `wasm-first-pwa-cartridge-delivery-from-repsiman-for-roc-arcade-starter`, `static-binary-recompilation-n64recomp-xenonrecomp-and-arcade-aot-2026`                                         | `Refs #20785`, `Refs #28437` | July 2026 _Pepsiman Recompiled_ (`RepsiMan`) proved Wasm/PWA-first static recompilation at 60 FPS via `PSXRecomp`; by Dec 2026 PS1 reached 7+ ports (Spyro trilogy, SotN) alongside `PS2Recomp` and 25 Android builds across 176 cross-system recomps | Large multi-overlay PS1 RPGs (FF7, MGS); 30+ min local build times on handhelds  |
| `llvm-mos-modern-c-cpp23-6502-and-nes-homebrew-toolchains-2026`             | Retro Homebrew Toolchains & Constrained Systems       | `games-and-engines` | `r2`             | `2026-12-24`    | `2027-06-24` | `nes-nmi-dirty-flag-and-9byte-entity-table-patterns-for-roc-arcade-starter`, `famistudio-44-to-455-2025-2026-nes-chiptune-daw-sound-engine-dpcm-bank-switching-vgm-and-android-16kb-2026` | `Refs #20785`, `Refs #28437` | `llvm-mos` formalizes 16 two-byte zero-page imaginary registers to run C/C++23 at 60 FPS on NES (_Celeste NES Demake_, _Famidash_ on `UNROM-512`), paired with Mesen 2.1+ debugging and strict NMI dirty-flag/data-table habits                       | Zero-page contention with assembly sound drivers; out-of-tree LLVM rebase burden |
| `playdate-sdk-30-to-312-season-three-and-1bit-crank-contract-refresh-2026`  | Indie Handheld Consoles & Constrained Platforms       | `games-and-engines` | `r2` (refreshed) | `2026-12-24`    | `2027-06-24` | `playdate-os3-folders-and-tls-cert-expiry-lessons-for-roc-arcade-starter`, `tic-80-and-playdate-constrained-fantasy-and-handheld-arcade-contracts-2026`                                   | `Refs #20785`, `Refs #28437` | Playdate OS 3.0 re-architected library storage/folders for hundreds of games (1,300+ ecosystem); SDK `3.1.2` (Sep 2026), Season Three (Oct 2026), \$199 price cut (Dec 16, 2026); Oct 15, 2026 TLS cert expiry stranded OS `< 3.0.5` off Wi-Fi OTA    | Long-term trust-anchor rotation on embedded handhelds without USB recovery       |

## Starter Drafts Added in `lane1-b056`

- `wasm-first-pwa-cartridge-delivery-from-repsiman-for-roc-arcade-starter` (`r1`, refresh `2027-03-24`)
- `nes-nmi-dirty-flag-and-9byte-entity-table-patterns-for-roc-arcade-starter` (`r1`, refresh `2027-03-24`)
- `playdate-os3-folders-and-tls-cert-expiry-lessons-for-roc-arcade-starter` (`r1`, refresh `2027-03-24`)

## Queued for `lane1-b057+`

- `accesskit-and-egui-iced-accessibility-trees-for-game-launchers-2026` (Rust-native accessibility trees for custom arcade shells)
- `gbdk-2020-4x-and-sdcc-game-boy-homebrew-vs-gb-studio-2026` (C/SDCC bank switching, DMG/GBC hardware quirks vs. GBVM)
- `mister-fpga-and-analogue-pocket-openfpga-arcade-cores-2026` (Cycle-exact HDL arcade preservation vs. AOT static recompilation)
- `retroachievements-rcheevos-and-deterministic-memory-inspection-2026` (Sandboxed memory-trigger achievement contracts for ROC Arcade)
