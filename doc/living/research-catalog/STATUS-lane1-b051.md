# Research Library Status — Lane 1 Batch 051 (`games-and-engines`)

- **Lane**: `research-library-lane1` (`games-and-engines`)
- **Batch**: `lane1-b051`
- **Bundle**: `research-library-lane1-b051-v1`
- **Base SHA**: `6c26865e61b0db9550555ebbd07306ae13197124`
- **Completed At**: `2026-12-23`
- **Next Refresh Target**: `2027-06-23`
- **Tracking**: `Refs #20785`, `Refs #28437`

## Completed Items in This Batch

| Slug | Type | Status | Last Researched | Next Refresh | Related | Key Takeaways | Gaps / Follow-Ups |
| :--- | :--- | :--- | :--- | :--- | :--- | :--- | :--- |
| `gb-studio-42-to-432-gbvm-web-midi` | New (`r2` + `r1`) | `completed` | `2026-12-23` | `2027-06-23` | [GB Studio `4.2`–`4.3.2`](./games-and-engines/gb-studio-42-to-432-2025-2026-gbvm-bytecode-web-midi-music-editor-plugin-manager-and-cartridge-authoring-2026.md), [Starter](./games-and-engines/starter-gb-studio-432-gbvm-constraints-and-web-music-tracker-patterns-for-roc-arcade-2026.md), [PICO-8 `0.2.7`](./games-and-engines/pico-8-026-to-027-2024-2026-z8lua-preprocessor-removal-untrusted-cart-security-patch-p8scii-outlines-and-splore-prefetch-2026.md) | `4.2.0` (Feb 2026, 180+ changes) + `4.3.0`–`4.3.2` (Jun 2026) integrated standalone web MIDI tracker (`music.gbstudio.dev`), world-view notes, and expanded plugin previews over GBVM bytecode. | Evaluate Web MIDI chiptune editor format for ROC Arcade browser tooling. |
| `monogame-383-to-385-and-fna` | New (`r2` + `r1`) | `completed` | `2026-12-23` | `2027-06-23` | [MonoGame & FNA](./games-and-engines/monogame-383-to-385-and-fna-2025-2026-nativeaot-dx12-vulkan-milestone-and-xna-indie-preservation-2026.md), [Starter](./games-and-engines/starter-monogame-385-nativeaot-and-xna-fixed-timestep-contracts-for-roc-arcade-2026.md), [LittleJS](./games-and-engines/littlejs-2025-2026-zero-dependency-2d-3d-html5-engine-29kb-tree-shaken-bundles-swept-physics-and-single-file-arcade-2026.md) | MonoGame Foundation shipped `3.8.3`–`3.8.4` (NativeAOT fixes, smaller NuGets, mobile GamePad fixes, compressed textures) and closed `3.8.5` milestone heading into DX12/Vulkan backends; FNA remains gold standard for strict XNA 4.0 preservation. | Track MonoGame DX12/Vulkan preview release and FNA SDL3 adoption timeline. |
| `cemu-24-to-26-may-2026-supply-chain-compromise` | New (`r2` + `r1`) | `completed` | `2026-12-23` | `2027-06-23` | [Cemu & Supply Chain](./games-and-engines/cemu-24-to-26-and-may-2026-github-release-supply-chain-compromise-wii-u-emulation-and-immutable-binary-lessons-2026.md), [Starter](./games-and-engines/starter-cemu-may-2026-release-hijack-and-immutable-provenance-gate-for-roc-arcade-2026.md), [Dolphin `2603`–`2609`](./games-and-engines/dolphin-2603-to-2609-2026-triforce-arcade-mainline-android-vulkan-and-buildbot-security-2026.md) | May 7–8, 2026 TeamPCP hijack replaced Cemu `v2.6` Linux AppImage (19,897 downloads) & Ubuntu zip with Python zipapp backdoors without touching git tag `a6fb0a48...` or CI workflows—proving mutable GitHub release assets require immutable hash/SLSA pinning or Nix from-source builds. | Add automated provenance/hash-pinning requirement to ROC Arcade distribution spec. |

## Newly Queued Items for Next Lane 1 Batch (`lane1-b052`)
- **Godot `4.5`–`4.6` (`2025`–`2026`) Refresh** — Jolt Physics integration, Web/Wasm single-threaded vs. SharedArrayBuffer export, GDExtension Rust (`gdext`), and Android 16 KB compliance.
- **Bevy `0.17`–`0.18` (`2025`–`2026`) Refresh** — `bsn` scene/UI evolution, `wgpu` WebGPU/Android renderer updates, headless deterministic testing, and compile-time DX.
- **MiSTer FPGA & Analogue Pocket (`openFPGA`) `2025`–`2026` Hardware-Accurate Arcade Cores** — deterministic cycle-exact FPGA arcade preservation vs. software emulators and ROC Arcade timing targets.
