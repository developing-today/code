# Research Library Status Tracker — Lane 1 Batch `b057`

- **Lane**: `games-and-engines` (Lane 1)
- **Batch**: `lane1-b057`
- **Updated**: `2026-12-24`
- **Tracking**: `Refs #20785`, `Refs #28437`

## Completed & Refreshed in `lane1-b057`

| Slug | Category | Lane | Status | Last Researched | Next Refresh | Related Items | Issue / Tracking | Key Takeaways | Gaps |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| `egui-035-to-0381-accesskit-egui-mcp-skrifa-and-embedded-view-for-launchers-2026` | Game Launchers, Immediate-Mode UI & Accessibility Tooling | `games-and-engines` | `r2` | `2026-12-24` | `2027-06-24` | `egui-038-embedded-view-and-egui-mcp-ci-for-roc-arcade-starter`, `libgodot-embedding-and-accesskit-patterns-for-roc-arcade-starter`, `godot-45-to-46-jolt-libgodot-accesskit-and-android-gabe-2026` | `Refs #20785`, `Refs #28437` | `egui 0.35`–`0.38.1` added AccessKit semantic APIs, `egui_inspection`/`egui_mcp` live tree inspection (port `5719`), `EmbeddedView` (`Shape::Clear`) native viewport compositing, `Skrifa`+`vello_cpu` hinted text, and optional `default_fonts` for lean Wasm builds | Live variable-font PR merge; `EmbeddedView` Wayland/macOS/Web z-order edge cases |
| `retroarch-and-rcheevos-121-rc-client-rvz-hashing-scrgb-hdr-and-cloudsync-2026` | Retro Emulation Frontends, Achievements & CRT/HDR Rendering | `games-and-engines` | `r2` (refreshed) | `2026-12-24` | `2027-06-24` | `rcheevos-rc-client-and-hdr-scanline-patterns-for-roc-arcade-starter`, `retroachievements-and-rcheevos-2025-2026-declarative-memory-triggers-array-vm-hardcore-mode-and-custom-hosts-2026`, `rcheevos-style-declarative-achievements-and-leaderboards-for-roc-arcade` | `Refs #20785`, `Refs #28437` | `rcheevos 12.1` standardizes on callback-driven `rc_client` + custom `rc_hash` handlers (ZIP/CHD/RVZ); RetroArch added `scRGB` (HDR16), fast single-pass HDR scanlines, `--cloudsync` conflict resolution, kiosk mode & Geolith Neo Geo core | `rcheevos` Rust FFI wrapper ergonomics; single-pass HDR scanline shader port to WGSL |
| `gbdk-2020-44-sdcc-rgbds-and-gb-studio-homebrew-toolchains-2026` | Retro Consoles, Constrained Toolchains & Homebrew Authoring | `games-and-engines` | `r2` | `2026-12-24` | `2027-06-24` | `rom-bank-budgeting-and-log-diff-testing-for-roc-arcade-starter`, `gb-studio-42-to-432-2025-2026-gbvm-bytecode-web-midi-music-editor-plugin-manager-and-cartridge-authoring-2026`, `starter-gb-studio-432-gbvm-constraints-and-web-music-tracker-patterns-for-roc-arcade-2026` | `Refs #20785`, `Refs #28437` | GBDK-2020 `4.4.0` added Linux ARM builds (unblocking GB Studio on Pi); modern GB dev pairs RGBDS/GBDK-2020/GB Studio with `romusage` bank budgeting, `hUGETracker`/`CBT-FX` audio, and Game Boy Doctor log-diffing against SameBoy/Mooneye GB | GBDK-2020 `4.5`/SDCC next-gen code-size benchmarks; `Rust-GB` LLVM SM83 viability |

## Starter Drafts Added in `lane1-b057`

- `egui-038-embedded-view-and-egui-mcp-ci-for-roc-arcade-starter` (`r1`, refresh `2027-03-24`)
- `rcheevos-rc-client-and-hdr-scanline-patterns-for-roc-arcade-starter` (`r1`, refresh `2027-03-24`)
- `rom-bank-budgeting-and-log-diff-testing-for-roc-arcade-starter` (`r1`, refresh `2027-03-24`)

## Queued for `lane1-b058+`

- `openfpga-jotego-jtmidres-and-mister-pi-arcade-cores-late-2026` (JOTEGO late-2026 openFPGA arcade cores like `jtmidres` & MiSTer Pi / SuperStation One preservation workflows)
- `pico-8-picotron-and-tic-80-2026-fantasy-console-update` (Picotron workstation maturity vs. PICO-8 & TIC-80 Wasm/cartridge constraints)
- `bevy-017-018-bsn-scenes-and-webgpu-arcade-prototypes-2026` (Bevy late-2026 scene system, UI/AccessKit, and Wasm/WebGPU bundle footprint)
- `ggpo-ggrs-and-rollback-netcode-determinism-in-wasm-2026` (Fixed-point / deterministic floating-point rollback netcode for browser & native arcade multiplayer)
