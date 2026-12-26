# KTX2 + Basis Universal GPU Texture Compression & Sub-100 MB Web Arcade Asset Budgets

- **Slug**: `ktx2-basis-universal-web-arcade-asset-budgets`
- **Category**: `topics-concepts`
- **Lane**: `lane-1 (games-and-engines)`
- **Status**: `r2` (Deep Research)
- **Last Researched**: `2026-12-26`
- **Next Refresh**: `2027-03-26`
- **Tracking**: `Refs #20785`, `Refs #28437`
- **Related Items**:
  - [Mobile & Browser WebGPU Arcade Distribution (2026)](./mobile-webgpu-browser-arcade-distribution-2026.md)
  - [Babylon.js & PlayCanvas Native WebGPU Engines](../software-tools/babylonjs-playcanvas-native-webgpu-engines.md)
  - [Latency Ladder](../crosscutting/latency-ladder.md)

## 1. Architecture & Evolution

Browser and mobile WebGPU/WebGL2 games face two distinct bottlenecks: **network transfer size** (casual arcade players abandon loading screens well before `100–200 MB`) and **GPU VRAM ceilings** (where PNG, JPEG, or WebP images decompress into full `4`-byte-per-pixel `RGBA8` bitmaps in GPU memory, frequently triggering iOS Safari tab termination) ([KTX2 Texture Compression Guide, Nov 2026](https://threejsresources.com/guides/ktx2-texture-compression), [WebGPU Browser Indie Games 2026](https://www.strayspark.studio/blog/webgpu-browser-indie-games-2026)).

**Khronos KTX 2.0 (`.ktx2`)** paired with **Basis Universal** (`KHR_texture_basisu` in glTF/GLB) solves the hardware fragmentation problem—where desktop GPUs expect `BC1–BC7` and mobile/Apple Silicon GPUs expect `ASTC`/`ETC2`—by shipping a single universal supercompressed container that a lightweight **WebAssembly transcoder** (running inside a Web Worker) converts on the fly into the device's native GPU block format without ever expanding to uncompressed `RGBA8` in VRAM ([Mint.gg KTX2 Guide, Dec 2026](https://mint.gg/guides/what-is-a-ktx2-file), [Khronos Basis-Universal-Transcoders](https://github.com/KhronosGroup/Basis-Universal-Transcoders)).

- **In-Place Block Transcoding**: Because `UASTC`, `ASTC 4×4`, and `BC7` all use `16` bytes per `4×4` pixel block (`nBlocks = ((w + 3) >> 2) * ((h + 3) >> 2)`), Khronos's specialized Wasm transcoders (`uastc_bc7.wasm`, `uastc_astc.wasm`) overwrite compressed blocks **in place** inside a single `WebAssembly.Memory` buffer (reserving page `0` of `65,536` bytes for internal state), eliminating decode-time RAM spikes ([Khronos Basis-Universal-Transcoders](https://github.com/KhronosGroup/Basis-Universal-Transcoders)).
- **Ecosystem Maturity (2026)**: `KhronosGroup/KTX-Software` (`ktx create`, `ktx validate --gltf-basisu`, `ktx info`) provides deterministic CLI encoding, and as of **`three.js r185`** (July 1, 2026), `KTX2Loader` automatically locates its bundled Basis Wasm transcoder files without manual `setTranscoderPath` boilerplate ([Mint.gg KTX2 Guide, Dec 2026](https://mint.gg/guides/what-is-a-ktx2-file)).

## 2. Mode Comparison: `ETC1S` vs. `UASTC + Zstd` vs. Lossless `PNG`/`WebP`

| Dimension                          | `ETC1S` (`--encode basis-lz`)                                                             | `UASTC` (`--encode uastc --zstd`)                                              | `PNG` / `WebP` (2D / Uncompressed GPU)                                                      |
| :--------------------------------- | :---------------------------------------------------------------------------------------- | :----------------------------------------------------------------------------- | :------------------------------------------------------------------------------------------ |
| **GPU VRAM (Opaque)**              | `~0.5 B/px` (`BC1`/`ETC1`); **`8×` smaller** than `RGBA8`                                 | `~1.0 B/px` (`BC7`/`ASTC 4×4`); **`4×` smaller** than `RGBA8`                  | `4.0 B/px` (`RGBA8` after browser decode)                                                   |
| **VRAM for `2048×2048` + Mipmaps** | `~2.8 MB`                                                                                 | `~5.6 MB`                                                                      | `~22 MB`                                                                                    |
| **Transfer Size**                  | Smallest (often smaller than JPEG; e.g., `3,017 B` vs `8,077 B` PNG on a `512×512` crate) | Medium (requires `--zstd` supercompression)                                    | Small on wire (`WebP`/indexed `PNG`), zero VRAM savings                                     |
| **Visual Fidelity**                | Visible block artifacts on gradients, normals, crisp edges, and fine text                 | High fidelity; preserves normal maps, PBR roughness/metallic, hero art, and UI | Lossless (`PNG`) or crisp 2D (`WebP`); zero 4×4 block bleeding                              |
| **Best Use Cases**                 | Base color/albedo with flat areas, ambient occlusion, large 3D environments               | Normal maps, metallic-roughness, hero sprites, detailed UI/text                | Crisp low-res **pixel art** (`16×16`–`64×64` sprites), bitmap fonts, `< 512×512` 2D atlases |

_Worked 3D Asset Budget Example_: A 3D asset with four `2048×2048` PBR maps consumes **`~90 MB`** of GPU VRAM when shipped as PNG/WebP (`4 × ~22 MB`), versus **`~17 MB`** when encoded as KTX2 (`2 × 2.8 MB` ETC1S color/occlusion + `2 × 5.6 MB` UASTC normal/metal-rough) ([KTX2 Texture Compression Guide, Nov 2026](https://threejsresources.com/guides/ktx2-texture-compression)).

## 3. Mechanics, Encoding Rules & Failure Modes

- **Multiple-of-4 & Power-of-Two Dimensions**: `KHR_texture_basisu` requires texture width and height to be multiples of `4` (Khronos recommends power-of-two dimensions such as `512`, `1024`, or `2048` for clean mipmap chains) ([Mint.gg KTX2 Guide](https://mint.gg/guides/what-is-a-ktx2-file)).
- **Color-Space Misconfiguration Hazard**: Encoding linear data textures (normal, metallic-roughness, occlusion) without `--assign-tf linear --assign-primaries none` causes `ktx create` to treat 8-bit PNG inputs as `sRGB` and apply gamma conversion, silently corrupting lighting and normals. Conversely, base color/emissive maps must use `_SRGB` with `--assign-tf srgb` ([Mint.gg KTX2 Guide](https://mint.gg/guides/what-is-a-ktx2-file)).
- **Pixel-Art & Crisp UI Font Caveat**: Block-based compression (`4×4` cells) in `ETC1S`—and even `UASTC` at aggressive RDO levels—introduces color-bleeding halos across hard 1-pixel palette boundaries in retro pixel-art sprites and 1-bit/bitmap arcade fonts. For the 298-game ROC Arcade catalog's lightweight 2D pixel-art games, **indexed/lossless PNG or procedural vector/canvas rendering** beats KTX2 in both visual sharpness and zero transcoder startup overhead; reserve KTX2 for high-resolution `>= 1024×1024` 2D HD atlases, WebGPU 3D titles, and multi-model scenes.
- **Silent Fallback to Uncompressed `RGBA8`**: If `KTX2Loader.detectSupport(renderer)` is omitted or a legacy device lacks `BC7`/`ASTC`/`ETC2`, loaders fall back to software-decoded `RGBA8`, erasing all VRAM savings and spiking startup latency ([KTX2 Texture Compression Guide](https://threejsresources.com/guides/ktx2-texture-compression)).
- **Transcoder 404 / MIME Mismatch**: Hosting `basis_transcoder.wasm` with a wrong path or non-`application/wasm` MIME type causes `WebAssembly.instantiateStreaming` failures (returning HTML 404 pages parsed as unexpected tokens).

## 4. Cross-Platform, Wasm & Android Implications

- **Wasm & Web Workers**: Always run Basis Wasm transcoding inside a dedicated Web Worker pool (never the main thread) so `16.6 ms` 60 Hz arcade frame budgets stay hitch-free during level transitions. Pair KTX2 with **Meshopt/Draco** for 3D geometry and procedural audio (`id-audio-mml` / WebAudio) to keep rich browser WebGPU games well under `5–15 MB` initial transfer.
- **iOS Safari & Mobile Chrome**: KTX2's `4×`–`8×` GPU memory reduction is the single highest-leverage defense against iOS Safari Jetsam tab kills on memory-constrained iPhones; on Android Chrome (Vulkan/OpenGL ES), `ASTC 4×4` native transcoding avoids software decompression and cuts GPU upload hitches.

## 5. Fact vs. Vendor Claim vs. Speculation

- **Verified Facts**: `ETC1S` (`~0.5 B/px`, `8×` VRAM reduction) and `UASTC` (`~1.0 B/px`, `4×` VRAM reduction) math (`~2.8 MB` / `~5.6 MB` vs. `~22 MB` for `2048×2048` + mipmaps; `~17 MB` vs. `~90 MB` for 4 PBR maps), `three.js r185` (Jul 1, 2026) auto-located transcoder, `ktx create`/`ktx validate --gltf-basisu` color-space rules, and Khronos in-place `16`-byte `4×4` block Wasm transcoding (`WebAssembly.Memory` page `0` reserved) are verified from `mint.gg/guides/what-is-a-ktx2-file`, `threejsresources.com/guides/ktx2-texture-compression`, and `github.com/KhronosGroup/Basis-Universal-Transcoders`.
- **Vendor / Industry Claims**: Player drop-off thresholds (`100–200 MB` ceiling) reflect indie web-publishing heuristics (`strayspark.studio`).
- **Speculation / Pending In-Repo Measurement**: Exact Worker startup + transcode milliseconds for a `2048×2048` `UASTC+Zstd` atlas on mid-range Android Chrome vs. iOS Safari 18.2+ should be measured in Launchpad's CI perf harness when the first 3D WebGPU arcade title lands.

## 6. Concrete Relevance to `developing-today/code` (`id`, Roc, Launchpad, Super, Fleet)

- **ROC Arcade (`#28437`)**: Keep the 298-game instant-play 2D pixel-art catalog on `< 250 KB` Canvas2D/WebGL2 with crisp lossless indexed PNGs or procedural art (zero Basis Wasm transcoder tax). Adopt **KTX2 (`ETC1S` albedo + `UASTC+Zstd` normals/UI)** strictly for HD/3D WebGPU arcade titles exceeding `1024×1024` sprite atlases or multi-texture 3D scenes.
- **Launchpad**: Enforce a CI asset-budget gate (`ktx validate --gltf-basisu`, texture dimension multiple-of-4 check, and hard per-title transfer ceiling) and serve `basis_transcoder.wasm` from immutable Cloudflare R2 with `Content-Type: application/wasm` and long-lived cache headers.
- **`id`, `Super` & `Fleet`**: Store immutable KTX2 assets in Cloudflare R2 keyed by content hash so `Fleet` edge caches serve a single universal asset across desktop (`BC7`) and Android/iOS (`ASTC`) clients without maintaining per-GPU texture variants.

## 7. Primary Citations

- [KhronosGroup — `Basis-Universal-Transcoders` (In-Place Wasm `UASTC` → `ASTC`/`BC7` Spec)](https://github.com/KhronosGroup/Basis-Universal-Transcoders)
- [Mint.gg — What Is a KTX2 File: Basis `ETC1S`, `UASTC` & glTF (`KTX-Software`, `three.js r185`, Dec 7, 2026)](https://mint.gg/guides/what-is-a-ktx2-file)
- [Three.js Resources — KTX2 Texture Compression: Basis `ETC1S` vs. `UASTC` & VRAM Math (Nov 27, 2026)](https://threejsresources.com/guides/ktx2-texture-compression)
- [StraySpark Studio — WebGPU and the Return of Browser-Based Indie Games in 2026](https://www.strayspark.studio/blog/webgpu-browser-indie-games-2026)
