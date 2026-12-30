# SDL_shadercross & SPIR-V Shader Transpilation Pipelines

- **Slug**: `sdl-shadercross-spirv-transpilation`
- **Category**: `software-tools`
- **Lane**: `lane-1` (`games-and-engines`)
- **Status**: `starter-draft` (`r1`)
- **Last Researched**: `2026-12-21`
- **Next Refresh**: `2027-01-21`
- **Tracking Refs**: `#20785`, `#28437`
- **Related Items**:
  - [SDL3 GPU API & Cross-Platform Game Rendering](./sdl3-gpu-api-cross-platform-game-rendering.md)
  - [Deterministic Replay Overlays](../topics-concepts/deterministic-replay-overlays.md)

## Overview

[`SDL_shadercross`](https://github.com/libsdl-org/SDL_shadercross) is the companion shader translation library for SDL3's `SDL_GPU` API. It translates **HLSL** or **SPIR-V** into backend-specific shader formats (**SPIR-V** for Vulkan, **DXIL** for Direct3D 12, and **MSL** for Metal) using `SPIRV-Cross` and `DirectXShaderCompiler` (`dxcompiler`), while also reflecting resource binding metadata (uniform buffers, storage buffers, samplers) to match `SDL_GPU`'s descriptor slot conventions.

## Initial Takeaways & Open Questions

- **Offline vs. Runtime Compilation**: Pre-compiling shaders at build time (e.g., via Nix derivations) avoids shipping `dxcompiler` (~30+ MB) in client binaries while keeping runtime shader loading instant.
- **Reflection Parity**: `SDL_shadercross` extracts SPIR-V binding decorations so host code can construct `SDL_GPUShaderCreateInfo` without manually duplicating resource counts.
- **Next Deep-Research Questions**:
  1. Benchmark offline `SDL_shadercross` CLI vs. `naga` (from `wgpu`) for WGSL ↔ SPIR-V ↔ MSL/DXIL fidelity on CRT and integer-scaling shaders.
  2. Document exact Nix packaging for `SDL_shadercross` + `dxcompiler` on Linux/macOS/Windows CI.
  3. Verify `SDL_shadercross` support for WebGPU (`WGSL`) output as SDL3's `"webgpu"` driver matures.
