# Research Library Status Tracker — Lane 1 Batch `b055`

- **Lane**: `games-and-engines` (Lane 1)
- **Batch**: `lane1-b055`
- **Updated**: `2026-12-24`
- **Tracking**: `Refs #20785`, `Refs #28437`

## Completed & Refreshed in `lane1-b055`

| Slug                                                                    | Category                                          | Lane                | Status           | Last Researched | Next Refresh | Related Items                                                                                                                                            | Issue / Tracking             | Key Takeaways                                                                                                                                                                                                                              | Gaps                                                                             |
| ----------------------------------------------------------------------- | ------------------------------------------------- | ------------------- | ---------------- | --------------- | ------------ | -------------------------------------------------------------------------------------------------------------------------------------------------------- | ---------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ | -------------------------------------------------------------------------------- |
| `godot-45-to-46-jolt-libgodot-accesskit-and-android-gabe-2026`          | Open-Source Game Engines & Tooling                | `games-and-engines` | `r2` (refreshed) | `2026-12-24`    | `2027-06-24` | `libgodot-embedding-and-accesskit-patterns-for-roc-arcade-starter`, `godot-48-dec-2026-docks-embedded-2d-edit-texture-streaming-and-android-sdk-refresh` | `Refs #20785`, `Refs #28437` | 4.5 added AccessKit, 20× faster Shader Baker (Metal/D3D12), stencil buffers, release backtraces; 4.6 made Jolt & D3D12 defaults, added LibGodot desktop embedding & Android mirroring; May 2026 GABE added on-device Android Gradle builds | LibGodot mobile (Android/iOS) timeline; full editor AccessKit completion         |
| `cocos-4-mit-open-source-headless-cli-mcp-and-pink-2026`                | Cross-Platform 2D/3D & Mini-Game Engines          | `games-and-engines` | `r2`             | `2026-12-24`    | `2027-06-24` | `headless-cli-and-mcp-agent-game-authoring-for-roc-arcade-starter`, `dragonruby-gtk-and-heaps-io-2d-arcade-engines-2026`                                 | `Refs #20785`, `Refs #28437` | Jan 4, 2026 full MIT open-sourcing (`cocos/cocos4` + `cocos/cocos-cli`) with Vulkan/Metal GFX, TypeScript API, Full IDE Headless Mode, MCP/Agent-first delivery, and PinK open ecosystem                                                   | Independent WebGPU/Wasm benchmarks; PinK visual feature parity vs. Creator 3.8.x |
| `static-binary-recompilation-n64recomp-xenonrecomp-and-arcade-aot-2026` | Retro Preservation, Emulation & AOT Recompilation | `games-and-engines` | `r2`             | `2026-12-24`    | `2027-06-24` | `static-recompilation-wasm-and-roc-arcade-host-abi-starter`, `sega-model-2-model-3-and-naomi-3d-arcade-hardware-2026`                                    | `Refs #20785`, `Refs #28437` | AOT lifting (`N64Recomp` MIPS->C, `XenonRecomp`/`ReXGlue` PPC->C++/HLSL, `VF2-NX-Modern` i960->57.52 FPS native Switch) eliminates live JIT overhead and unlocks Wasm32 browser ports with zero shipped copyrighted assets                 | Generic jump-table/MMIO recovery across compilers; self-modifying code fallbacks |

## Starter Drafts Added in `lane1-b055`

- `libgodot-embedding-and-accesskit-patterns-for-roc-arcade-starter` (`r1`, refresh `2027-03-24`)
- `headless-cli-and-mcp-agent-game-authoring-for-roc-arcade-starter` (`r1`, refresh `2027-03-24`)
- `static-recompilation-wasm-and-roc-arcade-host-abi-starter` (`r1`, refresh `2027-03-24`)

## Queued for `lane1-b056+`

- `nesmaker-gbdk-2020-and-modern-8bit-homebrew-toolchains-2026` (NES/GB/GBC modern C & visual homebrew pipelines, mapper constraints, ROM verification)
- `psxrecomp-and-browser-wasm-static-recompilation-2026` (PS1 static recompilation, Wasm32 browser ports, RT64/WebGPU rendering bridges)
- `accesskit-and-egui-iced-accessibility-trees-for-game-launchers-2026` (Rust-native accessibility trees for custom arcade shells)
- `playdate-sdk-2x-and-crank-input-micro-console-refresh-2026` (1-bit display, Lua/C ABI, catalog distribution refresh)
