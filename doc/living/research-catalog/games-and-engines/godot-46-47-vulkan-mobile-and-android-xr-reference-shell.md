---
slug: godot-46-47-vulkan-mobile-and-android-xr-reference-shell
title: "Benchmarking Godot 4.6/4.7 Vulkan Mobile & Wayland fifo_v1 as an Arcade Host Reference"
category: games-and-engines
lane: games-and-engines
status: r2
last_researched_at: "2026-12-26"
next_refresh_at: "2027-03-26"
related_items:
  - godot-45-to-47-vulkan-mobile-jolt-wayland-and-dpitexture-2026.md
  - bevy-016-to-018-gpu-driven-feathers-solari-http-assets-2026.md
---

# Benchmarking `Godot 4.6`/`4.7` `Vulkan Mobile` & `Wayland` `fifo_v1` as an Arcade Host Reference

- **Slug**: `godot-46-47-vulkan-mobile-and-android-xr-reference-shell`
- **Status**: `r2` (promoted from `r1` starter draft)
- **Last Researched**: `2026-12-26`
- **Next Refresh**: `2027-03-26`
- **Tracking**: `Refs #20785`, `Refs #28437`
- **Companion Deep-Dive**: [`Godot 4.5`–`4.7` (2025–2026): `Vulkan Mobile` Crash Fixes, `Jolt Physics`, `Wayland` `fifo_v1`, `Android XR` & `DPITexture` Scope Discipline](./godot-45-to-47-vulkan-mobile-jolt-wayland-and-dpitexture-2026.md)

## 1. Executive Summary

Evaluating **`Godot 4.5.2` / `4.6` / `4.7`** as a real-world frame-pacing and mobile-GPU reference shell for ROC Arcade (`#28437`) surfaces two decisive lessons for our native `wgpu`/SDL3 hosts:

1. **Desktop Driver Pragmatism**: In **`Godot 4.6`** (Jan 2026), Godot switched new Windows projects' default RenderingDevice backend from Vulkan to **Direct3D 12** (`d3d12`) specifically because of recurring third-party Windows Vulkan driver instability ([Godot 4.6 dev 5](https://godotengine.org/article/dev-snapshot-godot-4-6-dev-5/), [Godot Forum — 4.6 Vulkan/D3D12](https://forum.godotengine.org/t/version-4-6-problem-with-vulkan/133967)). On Linux, Godot added **Wayland `fifo_v1`** (`GH-101454`) and **Wayland game embedding** (`GH-107435`) to fix compositor frame pacing and window suspension ([Companion `r2`](./godot-45-to-47-vulkan-mobile-jolt-wayland-and-dpitexture-2026.md)).
2. **Android `Vulkan Mobile` vs. OpenGL ES 3 Fallback**: Real-world Google Play crash spikes on **Mali and Adreno** Vulkan drivers forced urgent backports in **`Godot 4.5.2`** (Mar 19, 2026; 218 fixes from 107 contributors) and **`4.6.x`** ([Godot 4.5.2 Release](https://godotengine.org/article/maintenance-release-godot-4-5-2/), [Godot 4.6 Release Summary](https://lightforgecreative.com/blog/godot-4-6-released)). For ROC Arcade, **Vulkan cannot be a single-point-of-failure on Android or Windows**: our host shell must support clean runtime fallback (`D3D12` on Windows, `Metal` on macOS/iOS, `Vulkan` + `GLES3` fallback on Android, and `Wayland fifo_v1` on Linux).

## 2. Architecture & Evolution (`4.5.2` → `4.6` → `4.7`)

- **Wayland Frame Pacing (`fifo_v1`, `GH-101454`) & Game Embedding (`GH-107435`)**: Traditional Wayland clients relying solely on `wl_surface.frame` callbacks stall or mispace frames when windows are occluded, minimized, or running uncapped/mailbox vs. FIFO presentation. Adopting the `wp_fifo_v1` protocol lets Godot's Vulkan/Wayland backend pace frame submission strictly against display refresh without compositor deadlocks, while `GH-107435` adds native Wayland sub-window embedding for editor/host shells ([Godot 4.6 dev 5](https://godotengine.org/article/dev-snapshot-godot-4-6-dev-5/), [Companion `r2`](./godot-45-to-47-vulkan-mobile-jolt-wayland-and-dpitexture-2026.md)).
- **Windows Default Shift (`Vulkan` → `D3D12`)**: Godot 4.6 kept Vulkan available via `rendering/rendering_device/driver.windows`, but moved the default to `d3d12` to insulate users from OEM Vulkan driver regressions ([Godot Forum — 4.6 Vulkan/D3D12](https://forum.godotengine.org/t/version-4-6-problem-with-vulkan/133967)).
- **Android `minSdk 24` & Android XR**: Godot bumped minimum Android SDK to `24` (`GH-106148`) and added **Android XR** device support to the Godot XR Editor (`GH-112776`), pairing Vulkan Mobile optimizations with OpenXR deployment pipelines ([Godot 4.6 Android XR Docs](https://docs.godotengine.org/en/4.6/tutorials/xr/deploying_to_android.html), [Companion `r2`](./godot-45-to-47-vulkan-mobile-jolt-wayland-and-dpitexture-2026.md)).
- **Jolt Physics Default (`4.6`)**: Jolt became the default 3D physics backend in 4.6 (with `GH-115364` fixing dropped transform updates), confirming the industry shift toward deterministic, SIMD-friendly native physics cores ([Godot 4.6 Release Summary](https://lightforgecreative.com/blog/godot-4-6-released)).

## 3. Host Shell Benchmark Matrix: Godot `4.6`/`4.7` vs. Native `wgpu` / `SDL3`

| Dimension            | Godot `4.6`/`4.7` Reference Shell                                                    | Native `wgpu` + `winit` / `SDL3` ROC Arcade Host                                                    | Benchmark Takeaway for `#28437`                                                              |
| :------------------- | :----------------------------------------------------------------------------------- | :-------------------------------------------------------------------------------------------------- | :------------------------------------------------------------------------------------------- |
| Linux Wayland pacing | `wp_fifo_v1` (`GH-101454`) + Wayland game embedding (`GH-107435`)                    | `SDL3` / `wgpu` surface `Fifo` / `Mailbox` present modes (must verify compositor `fifo_v1` support) | Test input-to-photon latency across `Fifo` vs. `Mailbox` on Sway/KDE/GNOME Wayland           |
| Windows GPU backend  | `D3D12` default (`4.6+`), Vulkan optional                                            | `wgpu` / `SDL_gpu` defaults to `D3D12` on Windows                                                   | Validates our choice of `D3D12` default on Windows; never force Vulkan on Windows            |
| Android GPU strategy | `Vulkan Mobile` (with `4.5.2+` Mali/Adreno fixes) + `Compatibility` (GLES3) fallback | `wgpu` Vulkan + GLES3 fallback or `SDL_gpu` Vulkan + GLES3                                          | Budget Mali/Adreno devices still require automatic GLES3 fallback on Vulkan init/device-lost |
| Android XR readiness | Built-in OpenXR + Android XR Editor (`GH-112776`, minSdk 24)                         | Requires explicit OpenXR crate (`openxr`) + stereographic render target                             | Use Godot 4.6/4.7 as a fast XR prototyping harness before hand-rolling OpenXR in ROC Arcade  |
| Support lifecycle    | Short active window (`N` + brief `N-1`; `4.4` EOL after `4.6.1`)                     | Owned directly in `developing-today/code` Nix flake                                                 | Pinning a thin `SDL3`/`wgpu` shell avoids engine-wide upgrade churn for 298 games            |

## 4. Failure Modes & Latency Analysis

1. **Mali & Adreno Vulkan Driver Crashes**: Budget Android GPUs frequently ship outdated Vulkan 1.1/1.2 drivers with broken descriptor-set indexing, pipeline cache serialization, or swapchain recreation on orientation change ([Godot 4.6 Release Summary](https://lightforgecreative.com/blog/godot-4-6-released), [Godot 4.5.2 Release](https://godotengine.org/article/maintenance-release-godot-4-5-2/)). A ROC Arcade Android host must catch `VK_ERROR_DEVICE_LOST` / `VK_ERROR_OUT_OF_DATE_KHR` and persist a per-device fallback flag to OpenGL ES 3 if Vulkan crashes twice during startup.
2. **Wayland Frame-Queue Latency**: Strict `FIFO` (`fifo_v1`) eliminates tearing and stabilizes frame pacing, but queuing 2–3 swapchain images adds 16.7–50 ms of input-to-photon latency at 60 Hz. Arcade action titles benefit from setting max swapchain frame latency to `1` (or `Mailbox` when tearing-free low latency is available) and sampling input as late as possible before `present()`.
3. **Android Shader & Pipeline Cache Stutter**: Cold-starting Vulkan Mobile without serialized `VkPipelineCache` causes visible frame drops on the first few seconds of gameplay; persist pipeline caches keyed by `(driver_version, vendor_id, device_id)` and invalidate on OS updates.

## 5. Cross-Platform, Wasm & Android Implications

- **Android (`minSdk 24+`)**: Matching Godot's `minSdk 24` floor aligns cleanly with Vulkan 1.0+ baseline availability while preserving OpenGL ES 3.0 fallback for older/buggy Mali and Adreno chipsets.
- **Desktop Linux (NixOS + Wayland)**: Ensuring our `SDL3`/`wgpu` Nix package enables Wayland `fifo_v1` and `libdecor` prevents XWayland latency penalties and fractional-scaling blur.
- **Android XR**: Godot 4.6/4.7's Android XR editor gives Drew an immediate reference benchmark for smart-glasses / XR spatial arcade cabinets without blocking the core 2D/3D ROC Arcade host roadmap.

## 6. Epistemic Classification

- **Verified Facts**:
  - `Godot 4.5.2` (Mar 19, 2026; 218 fixes from 107 contributors) delivered major Google Play `Vulkan Mobile` & Compatibility crash fixes ([Godot 4.5.2 Release](https://godotengine.org/article/maintenance-release-godot-4-5-2/), [Companion `r2`](./godot-45-to-47-vulkan-mobile-jolt-wayland-and-dpitexture-2026.md)).
  - `Godot 4.6` switched new Windows projects' default RenderingDevice driver to `d3d12` due to Windows Vulkan driver instability, adopted Jolt Physics by default, and added Wayland game embedding (`GH-107435`) ([Godot 4.6 dev 5](https://godotengine.org/article/dev-snapshot-godot-4-6-dev-5/), [Godot 4.6 Release Summary](https://lightforgecreative.com/blog/godot-4-6-released), [Godot Forum](https://forum.godotengine.org/t/version-4-6-problem-with-vulkan/133967)).
  - Wayland `fifo_v1` (`GH-101454`), Android `minSdk 24` (`GH-106148`), and Android XR Editor (`GH-112776`) landed across the 4.5–4.7 cycle ([Companion `r2`](./godot-45-to-47-vulkan-mobile-jolt-wayland-and-dpitexture-2026.md)).
- **Community / Maintainer Reports**:
  - Users and maintainers report persistent Vulkan driver stutters on Windows and Mali/Adreno Vulkan Mobile crashes on budget Android devices ([Godot Forum](https://forum.godotengine.org/t/version-4-6-problem-with-vulkan/133967), [Godot 4.6 Release Summary](https://lightforgecreative.com/blog/godot-4-6-released)).
- **Speculation / Open Benchmarking**:
  - Exact input-to-photon millisecond delta between Godot 4.6 `Wayland fifo_v1` and ROC Arcade's `wgpu`/`SDL3` host (with `max_frame_latency = 1`) requires high-speed camera or hardware-timestamp capture on Linux Wayland and a budget Mali Android test device.

## 7. Concrete Relevance to `developing-today/code`

- **Roc & ROC Arcade (`#28437`)**: Adopt Godot 4.6's backend matrix as our host-shell invariant: **`D3D12`** default on Windows, **`Metal`** on macOS/iOS, **`Vulkan` + `Wayland fifo_v1`** on Linux, and **`Vulkan` with automatic `GLES3` crash-loop fallback** on Android (`minSdk 24+`).
- **`id`**: Keep `id`'s Android shell on standard Jetpack/GLES3 or cautious Vulkan-with-fallback so `id` never suffers Play Store crash spikes on budget Mali/Adreno handsets.
- **Launchpad**: Include a headless + Wayland/Android GPU-fallback smoke test in Launchpad's ROC Arcade host CI matrix.
- **Super & Fleet**: Collect anonymized `(gpu_vendor, driver_version, backend, fallback_triggered)` crash telemetry in `Super` / Fleet dashboards to maintain a data-driven Vulkan blocklist for ROC Arcade Android releases.

## 8. Primary Citations

- [Godot Engine — Maintenance Release `Godot 4.5.2` (Mar 19, 2026)](https://godotengine.org/article/maintenance-release-godot-4-5-2/)
- [Godot Engine — Dev Snapshot: `Godot 4.6 dev 5` (Wayland Embedding, Windows Vulkan Instability, Dec 1, 2025)](https://godotengine.org/article/dev-snapshot-godot-4-6-dev-5/)
- [Godot 4.6 Release Summary (Jolt Default, Mali/Adreno Vulkan Mobile Notes, Jan 27, 2026)](https://lightforgecreative.com/blog/godot-4-6-released)
- [Godot Forum — Godot 4.6 Windows Default Shift from Vulkan to Direct3D 12 (Feb 2026)](https://forum.godotengine.org/t/version-4-6-problem-with-vulkan/133967)
- [Godot 4.6 Documentation — Deploying XR to Android](https://docs.godotengine.org/en/4.6/tutorials/xr/deploying_to_android.html)
