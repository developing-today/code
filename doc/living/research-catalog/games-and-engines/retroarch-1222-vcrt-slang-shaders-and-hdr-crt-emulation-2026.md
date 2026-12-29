# RetroArch 1.22.2: HDR/scRGB Pipeline Overhaul, Aggressive Slang Caching & Late-2026 Physics CRT Shaders (VCRT)

- **Slug**: `retroarch-1222-vcrt-slang-shaders-and-hdr-crt-emulation-2026`
- **Category**: Retro Emulation Frontends, HDR Display Pipelines & CRT Shader Architecture
- **Lane**: `games-and-engines` (Lane 1)
- **Status**: `r2` (complete)
- **Last Researched**: `2026-12-24`
- **Next Refresh**: `2027-06-24`
- **Related Items**:
  - [RetroArch HDR/scRGB & Slang Shader Pipeline Lessons for ROC Arcade Starter](./retroarch-hdr-slang-shader-pipeline-for-roc-arcade-starter.md)
  - [RetroArch & rcheevos 12.1: rc_client, RVZ Hashing, scRGB HDR & CloudSync (2026)](./retroarch-and-rcheevos-121-rc-client-rvz-hashing-scrgb-hdr-and-cloudsync-2026.md)
  - [RetroArch / Libretro Run-Ahead, Preemptive Frames & Frame Delay Latency Architecture (2026)](./retroarch-libretro-run-ahead-preemptive-frames-and-frame-delay-latency-architecture-2026.md)
- **Tracking**: `Refs #20785`, `Refs #28437`

## 1. Executive Summary

By December **2026**, **RetroArch `1.22.2`** and its upstream Slang/HDR pipeline consolidated a major display-pipeline rewrite across **D3D11, D3D12, and Vulkan**: replacing luminance-based inverse tone mapping with **RGB maxing** for full-spectrum SDR-to-HDR remapping, adding **scRGB (HDR16)** output, exposing HDR menu settings directly as shader uniforms, shipping a **fast single-pass HDR scanline simulation**, and enabling **aggressive shader caching** in the Slang backend ([RetroArch/CHANGES.md](https://github.com/libretro/RetroArch/blob/master/CHANGES.md)). In parallel, late-2026 Libretro community shader development shifted toward physics-based and resolution-adaptive CRT chains—highlighted by **VCRT (Virtual Cathode Ray Tube) Release 1.2** (Dec 20, 2026), **Lola Retro**, **Retro Perceptual CRT Shaders**, and **MWSR** ([VCRT Thread — Dec 20, 2026](https://forums.libretro.com/t/virtual-cathode-ray-tube-vcrt/51737), [Libretro Shaders Index](https://forums.libretro.com/c/retroarch-additions/retroarch-shaders)).

## 2. RetroArch Display, HDR & Slang Pipeline Changes (2026)

| Subsystem                                      | Concrete 2026 Change                                                                                                                                                                                                                                                       | Operational / Visual Impact                                                                                                                                  |
| ---------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| **HDR Inverse Tone Mapping**                   | Switched from luminance-based to **RGB maxing**; removed legacy Contrast knob; added multi-mode **HDR Expand Gamut** and **scRGB (HDR16)** across D3D11/D3D12/Vulkan ([CHANGES.md](https://github.com/libretro/RetroArch/blob/master/CHANGES.md))                          | Preserves saturated retro primaries without clipping highlights when driving high-nit OLED/Mini-LED CRT masks; shows only hardware-supported HDR modes in UI |
| **Shader-Visible HDR & Single-Pass Scanlines** | Exposed HDR menu parameters directly to shaders + added **fast HDR single-pass scanline simulation** ([CHANGES.md](https://github.com/libretro/RetroArch/blob/master/CHANGES.md))                                                                                          | Cuts multi-pass bandwidth overhead on handhelds/mid-range GPUs while maintaining peak-brightness compensation for dark scanline gaps                         |
| **Slang Backend & UX**                         | Added **aggressive shader caching**, on-screen errors when preset loading fails, gyroscope/accelerometer uniforms, and shader menu rework (`Y`/`Start` hotkeys for parameter reset & opacity) ([CHANGES.md](https://github.com/libretro/RetroArch/blob/master/CHANGES.md)) | Eliminates multi-second startup stutter on complex multi-pass CRT chains and surfaces broken preset paths visibly instead of failing silently                |
| **CPU Video Filters & Power**                  | Added `de-dither`, `pixel-art-AA`, `ntsc`, and `crop-borders` filters; throttles framerate when VSync is enabled and window is unfocused ([CHANGES.md](https://github.com/libretro/RetroArch/blob/master/CHANGES.md))                                                      | Provides zero-shader fallback filtering on constrained devices and stops background GPU burn                                                                 |

## 3. Late-2026 Community CRT Shader Landscape

- **VCRT (Virtual Cathode Ray Tube, Release 1.2 — Dec 20, 2026)**: Physics-based CRT shader chain tested on RetroArch `1.22.2` / Vulkan (`4K` / `2160p` targets), modeling phosphor/beam physics rather than ad-hoc scanline darkening ([VCRT Thread](https://forums.libretro.com/t/virtual-cathode-ray-tube-vcrt/51737)).
- **Lola Retro & Retro Perceptual CRT Shaders (Dec 2026)**: Analog-signal-chain simulation (Lola Retro) and resolution-independent sharp mask preservation (Retro Perceptual) targeting non-4K and handheld displays ([Libretro Shaders Index](https://forums.libretro.com/c/retroarch-additions/retroarch-shaders)).
- **MWSR (Nov 19, 2026)**: HDR-aware upscaling shader explicitly tuned for low-to-mid-range GPUs where heavy 15+ pass bezel/reflection packs drop frames ([Libretro Shaders Index](https://forums.libretro.com/c/retroarch-additions/retroarch-shaders)).
- **SDR/HDR Preset Coupling Pitfall**: Community preset packs (e.g., CyberLab Death To Pixels) note that embedding `HDR.slang` directly in preset chains can break SDR fallback unless decoupled cleanly ([CyberLab Thread](https://forums.libretro.com/t/cyberlab-death-to-pixels-shader-preset-packs/35606/2405)).

## 4. Failure Modes & Cross-Platform / Wasm / Android Implications

- **Shader Compilation Hitching**: Multi-pass Slang chains cause severe first-frame stalls without persistent pipeline caching—RetroArch's aggressive Slang cache is mandatory for arcade cabinets and Android handhelds.
- **HDR Fallback & Web/Wasm**: Browsers and WebGPU/WebGL2 lack universal scRGB HDR16 support; any ROC Arcade CRT post-process must separate SDR-safe scanline/mask passes from optional HDR brightness-boost passes.
- **Unfocused Window Spin**: Without unfocused VSync throttling, embedded arcade shells waste battery on laptops and mobile devices.

## 5. Relevance to ROC Arcade Catalog (`#28437`) & `id`

- **ROC Arcade Presenter Contract**: Expose a minimal, opt-in post-processing uniform contract (display peak nits, integer scale factor, SDR/HDR flag, optional sensor uniforms) and ship **one fast single-pass scanline/mask shader** (SDR-safe by default) plus persistent shader-cache keys tied to presenter version.
- **Visible Failure Surfacing**: Mirror RetroArch's on-screen preset-error banner so invalid cartridge/host shader overrides degrade gracefully to crisp integer-nearest scaling with a clear diagnostic toast.

## 6. Primary Citations

- [RetroArch `CHANGES.md` — Libretro GitHub](https://github.com/libretro/RetroArch/blob/master/CHANGES.md)
- [Virtual Cathode Ray Tube (VCRT) Release 1.2 — Libretro Forums (Dec 20, 2026)](https://forums.libretro.com/t/virtual-cathode-ray-tube-vcrt/51737)
- [RetroArch Shaders Community Index — Libretro Forums (Nov–Dec 2026)](https://forums.libretro.com/c/retroarch-additions/retroarch-shaders)
- [CyberLab Death To Pixels Shader Preset Packs — Libretro Forums (Sep 2026)](https://forums.libretro.com/t/cyberlab-death-to-pixels-shader-preset-packs/35606/2405)
