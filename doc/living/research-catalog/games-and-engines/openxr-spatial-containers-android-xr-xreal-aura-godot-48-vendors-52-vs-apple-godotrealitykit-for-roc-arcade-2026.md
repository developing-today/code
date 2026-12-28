# OpenXR Spatial Containers (`XR_EXT_spatial_container`) on Android XR & XREAL AURA (Godot 4.8 + OpenXR Vendors 5.2.0, Unity 6) vs. Apple `GodotRealityKit` Volumetric Windows for ROC Arcade (2026)

- **Slug**: `openxr-spatial-containers-android-xr-xreal-aura-godot-48-vendors-52-vs-apple-godotrealitykit-for-roc-arcade-2026`
- **Category**: XR Spatial Windowing, OpenXR Standards, Android XR & Cross-Platform Game Engines
- **Lane**: `games-and-engines` (Lane 1, batch `b145`)
- **Status**: `r1` (researched)
- **Last Researched**: `2026-12-28`
- **Next Refresh**: `2027-06-28`
- **Tracking**: `Refs #20785`, `Refs #28437`
- **Primary Sources**:
  - [Khronos Blog — OpenXR Spatial Containers Bring a Cross-Platform Spatial Windowing API to XR](https://www.khronos.org/blog/openxr-spatial-containers) (Oct 19, 2026)
  - [Android Developers — Build with Spatial Containers (Android XR for OpenXR)](https://developer.android.com/develop/xr/openxr/spatial-containers) (Dec 10, 2026)
  - [Godot Engine — Ready for XREAL AURA](https://godotengine.org/article/godot-xreal-aura-launch/) (Oct 28, 2026 — Fredia Huya-Kouadio)
  - [VR.org — Android XR Supports OpenXR Spatial Containers Now, but Only in Full Space](https://vr.org/articles/android-xr-spatial-containers-api-level-4-full-space-unity-godot-2026) (Nov 17, 2026 — Nina Castillo)
  - Companion visionOS reference (covered in unmerged Lane 1 batch `research-library-lane1-b144-v1`): [`apple/plugins-for-godot`](https://github.com/apple/plugins-for-godot) (`GodotRealityKit` `1.1.0`)

## 1. Executive Summary

In late 2026, Khronos ratified and published the first **OpenXR Spatial Containers** extensions—**`XR_EXT_spatial_container`** and **`XR_EXT_spatial_container_self_rendering`**—introducing a cross-platform spatial windowing API that lets XR applications render 3D stereo content inside a system-clipped bounded 3D volume or transition seamlessly into an unbounded full-screen immersive view without restarting the OpenXR session ([Khronos Blog](https://www.khronos.org/blog/openxr-spatial-containers), [Android Developers](https://developer.android.com/develop/xr/openxr/spatial-containers)).

On **Android XR** (including **XREAL AURA**, the first optical see-through glasses on Android XR), Spatial Containers are now buildable across **C++ OpenXR**, **Godot `4.8-dev+`** (with **Godot OpenXR Vendors Plugin `5.2.0`**, stable Nov 10, 2026), and **Unity 6 (`6000.0.58f2+`** with **Android XR Extensions `1.5.0+`**). Crucially, however, Android XR's late-2026 implementation has a major architectural catch compared to Apple visionOS **`GodotRealityKit`** volumetric windows:

- **Android XR Spatial Containers currently require Full Space Managed mode** (`XR_ACTIVITY_START_MODE_FULL_SPACE_MANAGED`)—where one app runs at a time and all other apps are hidden—rather than Home Space side-by-side multitasking ([VR.org](https://vr.org/articles/android-xr-spatial-containers-api-level-4-full-space-unity-godot-2026)).
- Conversely, because `XR_EXT_spatial_container_self_rendering` uses standard **OpenXR composition layers**, Godot and custom Rust/C++ engines keep their native **Vulkan/GLSL shaders intact**, avoiding `GodotRealityKit`'s restriction against Godot GLSL text shaders.

## 2. Standard & API Architecture (`XR_EXT_spatial_container`)

### 2.1 Ratified Khronos Extensions (Oct 19, 2026)

- **`XR_EXT_spatial_container`**: Core lifecycle and windowing extension allowing apps to create and manage one or more spatial containers, toggle visibility/input focus, and dynamically switch between **bounded 3D display mode** and **full-screen immersive mode** ([Khronos Blog](https://www.khronos.org/blog/openxr-spatial-containers)).
- **`XR_EXT_spatial_container_self_rendering`**: Enables applications to render directly into spatial containers using OpenXR composition layers. Khronos's OpenXR Working Group is also developing follow-on extensions for system-provided renderers tailored to lower-power devices.

### 2.2 Runtime Transitions, Coordinate Spaces & System Controls (Android XR)

- **Zero-restart mode switching**: Apps or users can switch between bounded and immersive modes at runtime via `xrRequestSpatialContainerBoundsModeEXT` (Godot: `OpenXRSpatialContainerExtension.request_main_spatial_container_bounds_mode`; Unity: `XRSpatialContainerFeature.TryRequestBoundsMode`). The runtime may decline the request, so apps must react to state/bounds change callbacks rather than assuming immediate transition ([Android Developers](https://developer.android.com/develop/xr/openxr/spatial-containers), [VR.org](https://vr.org/articles/android-xr-spatial-containers-api-level-4-full-space-unity-godot-2026)).
- **System-managed pose & Follow Mode**: Each container exposes a system-controlled coordinate space (`xrCreateSpatialContainerSpaceEXT`). Users can toggle **Follow Mode** from system window controls so a bounded 3D cabinet follows them as they walk, and minimize or close containers via system chrome (triggering app cleanup notifications).
- **Rendering & Permissions Contract**:
  - Bounded mode requires **alpha-blended transparency** and responsive scene scaling to fit container dimensions (restoring 1:1 world scale when bounds expand to infinite in immersive mode).
  - Basic bounded containers need **no dangerous runtime permissions**. Floor-locking via scene understanding requires `android.permission.SCENE_UNDERSTANDING_COARSE` at runtime; OpenXR head pose tracking requires `android.permission.HEAD_TRACKING`.

## 3. Engine & Platform Comparison: OpenXR Spatial Containers vs. Apple `GodotRealityKit`

| Dimension                      | Android XR OpenXR Spatial Containers (Late 2026)                                                                                                 | Apple visionOS `GodotRealityKit` `1.1.0`                                                                                                       |
| :----------------------------- | :----------------------------------------------------------------------------------------------------------------------------------------------- | :--------------------------------------------------------------------------------------------------------------------------------------------- |
| **Underlying Standard / API**  | Khronos `XR_EXT_spatial_container` + `XR_EXT_spatial_container_self_rendering`                                                                   | Apple proprietary RealityKit GDExtension (`RealitySceneTree`)                                                                                  |
| **Multi-App Shared Space**     | **Full Space Managed only** (`XR_ACTIVITY_START_MODE_FULL_SPACE_MANAGED` hides other apps; Home Space multi-app not yet supported on Android XR) | **True shared-space volumetric windows** alongside other visionOS apps                                                                         |
| **Renderer & Shader Pipeline** | Engine-native OpenXR composition layers (Vulkan / GLSL / custom shaders preserved)                                                               | Replaces Godot renderer with RealityKit; **GLSL text shaders incompatible** (requires Visual Shaders or sibling `.visualshader.tres` fallback) |
| **Godot Toolchain Floor**      | **Godot `4.8-dev+`** + **OpenXR Vendors Plugin `5.2.0+`** (PR `#536` export, PR `#529` spatial API version) + `Use Experimental Features`        | Godot `4.5+` + `apple/plugins-for-godot` `1.1.0` (macOS/Xcode)                                                                                 |
| **Native App Embedding**       | Google ADS (Nov 6, 2026) highlighted embedding Godot/Unity as libraries inside **Jetpack Compose** apps via Spatial Containers                   | Standalone visionOS Xcode export via GDExtension                                                                                               |
| **Launch Optical Glasses**     | **XREAL AURA** (Oct 28, 2026 — native multi-window Godot editor on Google Play `org.godotengine.editor.v4`, Blender Studio `DOGWALK` port)       | Apple Vision Pro (M2 & M5)                                                                                                                     |

## 4. Failure Modes & Practical Constraints

1. **Runtime Capability Probing vs. OS Branching**: Android XR requires probing runtime OpenXR extension support rather than branching on Android OS version; Spatial Containers are gated on **Spatial API Level 4** (`XRSpatialApiLevel4`) delivered via Android XR OTA updates ([VR.org](https://vr.org/articles/android-xr-spatial-containers-api-level-4-full-space-unity-godot-2026)).
2. **Manifest Misconfiguration**: Leaving a traditional unmanaged Full Space manifest entry breaks Spatial Containers; `android.window.PROPERTY_XR_ACTIVITY_START_MODE` must be set to `XR_ACTIVITY_START_MODE_FULL_SPACE_MANAGED`.
3. **Experimental Flag & Engine Churn**: Godot's Android XR export preset still requires ticking `Use Experimental Features` under `Android XR Features` as of Godot `4.8` beta, and mode-switch requests (`xrRequestSpatialContainerBoundsModeEXT`) can be refused by the runtime.

## 5. Concrete Relevance to ROC Arcade Catalog (`#28437`) & `id` Android

- **Tabletop / Optical-Glasses Arcade Cabinets (XREAL AURA)**: A bounded OpenXR Spatial Container with alpha-blended transparency and Follow Mode maps naturally to a floating tabletop arcade cabinet on see-through glasses (XREAL AURA), while allowing one-tap expansion into full immersive play without tearing down the OpenXR session.
- **Shader & Host Portability Advantage**: Because `XR_EXT_spatial_container_self_rendering` renders through standard OpenXR composition layers, a custom Rust/Vulkan or Godot-hosted ROC Arcade shell can reuse existing CRT/retro GLSL/WGSL shaders unchanged on Android XR—avoiding the Visual Shader rewrite required by Apple's `GodotRealityKit`.
- **Jetpack Compose Embedding Synergy (`id` Android)**: Embedding a Godot or native OpenXR arcade viewport inside a **Jetpack Compose** shell via Spatial Containers aligns directly with `id`'s Kotlin/Jetpack Compose Android host strategy, letting `id` own authentication, catalog browsing, and navigation while delegating 3D/spatial arcade rendering to a bounded container.

## 6. Verification & Epistemic Notes

- **Verified Primary Facts**: Extension names (`XR_EXT_spatial_container`, `XR_EXT_spatial_container_self_rendering`), Oct 19, 2026 Khronos ratification blog, Dec 10, 2026 Android Developers Spatial Containers guide (`xrRequestSpatialContainerBoundsModeEXT`, `xrCreateSpatialContainerSpaceEXT`, Follow Mode, `SCENE_UNDERSTANDING_COARSE`, `HEAD_TRACKING`, Godot `4.8-dev+` + Vendors Plugin `5.2+`, Unity `6000.0.58f2+` + Android XR Extensions `1.5.0+`), and Oct 28, 2026 XREAL AURA Godot launch (`org.godotengine.editor.v4`, `DOGWALK`).
- **Secondary Verification**: Full Space Managed vs. Home Space restriction (`XR_ACTIVITY_START_MODE_FULL_SPACE_MANAGED`), `XRSpatialApiLevel4`, OpenXR Vendors Plugin `5.2.0` Nov 10, 2026 PRs `#536`/`#529`, and Nov 6, 2026 Android Developer Summit Jetpack Compose embedding note are sourced from [VR.org](https://vr.org/articles/android-xr-spatial-containers-api-level-4-full-space-unity-godot-2026) and cross-checked against the Dec 10, 2026 Android Developers guide.

## 7. Related Catalog Entries

- [Godot 4.6–4.7 Vulkan Mobile & Android XR Reference Shell](./godot-46-47-vulkan-mobile-and-android-xr-reference-shell.md)
- [Godot 4.6–4.7 Android 16 KB & XR vs. Custom Rust Host](./godot-46-47-android-16kb-and-xr-vs-custom-rust-host.md)
- [Godot 4.8 (Dec 2026): Docks, Embedded 2D Edit, Texture Streaming & Android SDK Refresh](./godot-48-dec-2026-docks-embedded-2d-edit-texture-streaming-and-android-sdk-refresh.md)
- [LibGodot Embedding & AccessKit Patterns for ROC Arcade Starter](./libgodot-embedding-and-accesskit-patterns-for-roc-arcade-starter.md)
- [LÖVR 0.18–0.19.1 OpenXR, Vulkan, Jolt & Steam Audio vs. Godot XR](./lovr-018-to-0191-2025-2026-mit-vulkan-openxr-jolt-physics-luau-tasks-raytracing-steam-audio-and-wasm-mobile-gaps-vs-love-12-and-godot-xr-for-roc-arcade-2026.md)

## 8. Follow-Up Research Queue

1. **Bevy `0.20` (Oct 8, 2026) Deep-Dive: WESL Shader Migration, Sprite/Extended 2D Materials, Panic-to-Error Fallback Handler & Automatic ASTC/UASTC Mipmap Pipeline**: Audit what Bevy `0.20`'s `.wesl` shader tooling and panic-recovery handler change for a Rust ROC Arcade host.
2. **Android XR Home Space Multi-App Spatial Containers & Khronos System-Provided Renderer Extensions**: Track when Android XR lifts the Full Space Managed restriction to allow true side-by-side multi-app spatial containers.
3. **Dolphin Progress Report: Release `2612`** (Dec 2026 holiday release): Capture full release notes once the `dolphin-emu.org/blog/` post is indexed.
