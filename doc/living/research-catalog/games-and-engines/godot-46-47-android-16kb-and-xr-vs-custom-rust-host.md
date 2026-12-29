---
slug: godot-46-47-android-16kb-and-xr-vs-custom-rust-host
title: "Evaluating Godot 4.6/4.7 (Android 16 KB + XR Editor) vs. Custom Rust/SDL3 Host for Mobile/XR Apps"
category: games-and-engines
lane: games-and-engines
status: r2
last_researched_at: "2026-12-28"
next_refresh_at: "2027-03-01"
related_items:
  - godot-45-to-47-android-16kb-stencil-buffers-uid-preloads-and-individual-export-templates-2026.md
---

# Evaluating `Godot 4.6`/`4.7` (Android `16 KB` + XR Editor) vs. Custom Rust/SDL3 Host for Mobile/XR Apps

## 1. Overview & Strategic Decision Context

This evaluation compares adopting **[`Godot 4.5`–`4.7`](godot-45-to-47-android-16kb-stencil-buffers-uid-preloads-and-individual-export-templates-2026.md)** (paired with `godot-rust` / `gdext`) against maintaining a custom **Rust + `SDL3` / `wgpu`** native host for Android mobile and XR apps in `developing-today/code`.

Between `Godot 4.5` and `4.7 dev 5`, Godot closed two historical blockers for modern Android/XR work: out-of-the-box **Android `16 KB` memory page-size support** (`4.5+`, with `.NET 9+` required for C#), **Android XR** device support in the Godot XR Editor (`4.5.2`), and **sliced per-platform export templates** (`4.7 dev 5`, `GH-117072`). Meanwhile, a thin Rust/`SDL3` host retains decisive advantages for small cartridge-style `ROC Arcade` apps, zero-editor CI reproducibility, and tight control over `16 KB` ELF alignment and `id` networking.

## 2. Architecture, Mechanics & Integration Models

| Dimension                      | `Godot 4.6`/`4.7` + `godot-rust` (`gdext`)                                                                                                         | Custom Rust + `SDL3` / `wgpu` Host                                                                                  |
| :----------------------------- | :------------------------------------------------------------------------------------------------------------------------------------------------- | :------------------------------------------------------------------------------------------------------------------ |
| **Runtime Model**              | Full C++ scene-tree engine + Vulkan/GLES3 renderer + optional GDScript/GDExtension dynamic `.so` plugins                                           | Minimal Rust host binary driving `SDL3` window/input/audio + `wgpu` or custom renderer + Roc/Wasm app logic         |
| **Android `16 KB` Compliance** | Handled out of the box in `4.5.1+` standard templates (C++ core); Mono/C# builds can still trip on third-party `.NET` diagnostic `.so`s            | 100% controlled via `NDK r28+` (default `16 KB` aligned) or `NDK r27` + `-Wl,-z,max-page-size=16384` + `AGP 8.5.1+` |
| **XR & Spatial Tooling**       | Built-in OpenXR loader, Android XR Editor (`4.5.2`), Meta Quest 3, and `visionOS` windowed export                                                  | Requires wiring `openxr` / `oxr` bindings, swapchains, hand tracking, and passthrough manually                      |
| **Rust Integration (`gdext`)** | `godot-rust/gdext` maps Godot 4 C GDExtension API (`4.6` API level `#1484`, Rust Edition 2024); Android/iOS/Wasm support still marked experimental | First-class native Rust; zero C++/GDExtension marshaling or `.gdextension` glue                                     |
| **Packaging & Build Pipeline** | Gradle custom build required for AABs and Android plugins; full export template archive historically ~1 GB (sliced per-platform in `4.7 dev 5`)    | Single `cargo-ndk` + Gradle (or pure Nix) build producing lean `arm64-v8a` / `x86_64` `.so` libraries               |

### `godot-rust` (`gdext`) Mechanics

- **GDExtension C ABI:** `gdext` compiles a Rust `cdylib` loaded dynamically by Godot 4 via a `.gdextension` descriptor (`entry_symbol = "gdext_rust_init"`, `compatibility_minimum`, optional `reloadable`).
- **API Coverage & Ergonomics:** `#[derive(GodotClass)]` and `#[godot_api]` expose idiomatic Rust structs, virtual lifecycle traits (`ISprite2D`, etc.), and type-safe signals directly to GDScript and the scene tree. `gdext` added the **Godot 4.6 API level (`#1484`)** and **Rust Edition 2024** support on `master`, backed by CI unit tests, engine integration tests, memory sanitizers, and hot-reload tests.
- **Mobile Caveat:** `godot-rust/gdext` explicitly documents that **Android, iOS, and Wasm support are still experimental** with incomplete documentation and tooling—meaning mobile teams must own cross-compilation and `.gdextension` ABI packaging edge cases.

## 3. Trade-Offs, Footprint & Failure Modes

### Footprint & Cold-Start Comparison

- **Godot Android Export Size:** Standard Godot 4 Android release templates bundle the C++ engine, physics, audio, and Vulkan/GLES3 drivers, producing baseline APKs/AABs in the tens of megabytes before game assets unless a custom stripped SCons export template is compiled with unused modules disabled.
- **Custom Rust/`SDL3` Size:** With `lto = "fat"`, `codegen-units = 1`, `opt-level = "z"`, and `panic = "abort"` (stripped by AGP while retaining unstripped symbols for `ndk-stack`), a thin Rust/`SDL3` host stays single-digit megabytes and boots directly into native code without scene-tree initialization overhead.

### Failure Modes & Operational Risks

1. **Mono/C# Transitive `16 KB` Violation in Godot:** Community reports on `Godot 4.6.2` Mono/C# AAB exports show Microsoft `.NET` CLR diagnostic native libraries shipping without `16 KB` alignment—breaking Google Play's `16 KB` policy even when Godot's own C++ core is aligned.
2. **Export Template Archive Fragility:** Relying on upstream binary export-template downloads introduces CI fragility (e.g., `Godot 4.6.dev6` Mono issue `#113780` where template downloads silently returned a 50-byte file instead of the ~1 GB archive) unless templates are pinned and hashed in Nix.
3. **GDExtension Version & Hot-Reload Drift:** Mismatched `compatibility_minimum` or unstable `reloadable` editor settings (Godot `#80284`) can crash the editor or fail at runtime when upgrading Godot minor versions (`4.5 -> 4.6 -> 4.7`) faster than `crates.io` `gdext` releases.
4. **Custom Host XR Maintenance Tax:** Conversely, building OpenXR hand tracking, foveated rendering, and spatial UI from scratch in Rust/`SDL3` carries a steep ongoing engineering cost compared to Godot's mature OpenXR stack.

## 4. Cross-Platform, Wasm & Android Implications

- **Android (`arm64-v8a` & `x86_64`):** Google Play requires `16 KB` page-size compliance for new apps and updates targeting Android 15+ (with Google Play Console enforcing update blocks starting **February 1, 2027** per Android Developers docs updated Dec 9, 2026). Both paths must run automated ELF alignment verification on every packaged `.so`.
- **Wasm & Web:** Godot's Web export carries a multi-megabyte Wasm runtime and SharedArrayBuffer/COOP/COEP thread constraints, whereas a Rust/Roc Wasm cartridge stays lightweight and embeds cleanly inside `id` web surfaces.
- **Desktop & XR:** For full 3D/XR spatial scenes (Android XR, Meta Quest 3, `visionOS` windowed), Godot `4.6`/`4.7` dramatically reduces time-to-prototype; for 2D/arcade/utility apps and `id` shell integration, custom Rust/`SDL3` avoids engine duplication.

## 5. Epistemic Classification

### Verified Facts

- `Godot 4.5+` ships out-of-the-box Android `16 KB` page-size support, `Godot 4.5.2` (Mar 19, 2026) adds Android XR to the XR Editor and RD pipeline-cache save on pause, and `Godot 4.7 dev 5` (Apr 17, 2026) introduces sliced per-platform export templates (`GH-117072`)—verified from `godotengine.org` and the companion repo entry.
- `godot-rust/gdext` added Godot `4.6` API level support (`#1484`) and Rust Edition 2024 on `master`, while explicitly documenting Android, iOS, and Wasm support as experimental (`github.com/godot-rust/gdext`).
- Android Developers documentation (`developer.android.com/guide/practices/page-sizes`, updated Dec 9, 2026) states that starting February 1, 2027, Google Play will block app updates targeting Android 15+ that do not support `16 KB` memory page sizes.
- Godot Android exports require Gradle (`Use Custom Build`) for AABs and Android plugins, and Google Play requires 64-bit architectures (`arm64-v8a` / `x86_64`) (`developer.android.com/games/engines/godot/godot-export`).

### Vendor / Author Claims

- `godot-rust` maintainers position `gdext` as a pragmatic, type-safe Rust alternative to GDScript that mixes cleanly with GDScript in production games and tools, with `crates.io` releases lagging `master` slightly.
- Godot documentation notes that APK/AAB sizes can be reduced further by compiling custom stripped Android export templates containing only required modules.

### Open Questions & Speculation

- Exact cold-start latency delta (ms) and stripped `arm64-v8a` APK size delta between a custom-stripped `Godot 4.6` C++/`gdext` template and `developing-today/code`'s Rust/`SDL3` host on a Pixel 8/9 running in `16 KB` page mode has not yet been benchmarked in-repo.
- Whether `LibGodot` embedded-engine integration will mature enough in `4.7+` to let `id` host Godot scenes selectively without turning `id` into a Godot-managed app lifecycle.

## 6. Relevance to `developing-today/code` (`id`, `Roc`, `Launchpad`, `Super`, `Fleet`)

- **`id`:** Keep the custom **Rust/`SDL3` host** as `id`'s primary Android/desktop shell so `id` retains full ownership of the Iroh networking lifecycle, `16 KB` ELF alignment, small APK footprint, and Wasm parity. Reserve `Godot 4.6`/`4.7` (C++ + `gdext`, avoiding Mono/C# `.NET` diagnostic `.so` pitfalls) strictly for dedicated 3D/XR flagship experiences where OpenXR and Android XR Editor tooling justify the engine weight.
- **`Roc`:** The 298-game `ROC Arcade` catalog targets lightweight, deterministic cartridges (`roc-sdl3`, `roc-wasm`, `roc-gopher`/`roc-gemini`)—making a thin Rust/`SDL3` host a vastly better architectural fit than bundling Godot's C++ runtime per app.
- **`Launchpad`:** If `Launchpad` ever distributes optional Godot-built 3D/XR apps, `Launchpad`'s manifest and CI pipeline must separate heavy Godot export artifacts from tiny Roc cartridges and enforce `16 KB` `.so` checks across all `gdext` and engine libraries.
- **`Super` & `Fleet`:** Headless `Fleet` CI runners should pin any Godot export templates (and `4.7+` sliced Android templates) as content-addressed Nix derivations rather than fetching upstream archives dynamically at build time.

## 7. Primary Citations

- [Godot Engine — `Godot 4.5` Official Release Page](https://godotengine.org/releases/4.5/)
- [Godot Engine — Exporting for Android (`4.6` Docs)](https://docs.godotengine.org/en/4.6/tutorials/export/exporting_for_android.html)
- [Android Developers — Export Godot Projects to Android](https://developer.android.com/games/engines/godot/godot-export)
- [Android Developers — Support `16 KB` Page Sizes (Updated Dec 9, 2026)](https://developer.android.com/guide/practices/page-sizes)
- [GitHub — `godot-rust/gdext` Repository](https://github.com/godot-rust/gdext)
- [GitHub — `godot-rust/gdext` `Changelog.md` (`Godot 4.6` API Level `#1484`)](https://github.com/godot-rust/gdext/blob/master/Changelog.md)
- [The `godot-rust` Book — Introduction & Hello World](https://godot-rust.github.io/book/intro/hello-world.html)
- [Godot Forum — `4.6.2` Mono/C# Release AAB `16 KB` Alignment Issue](https://forum.godotengine.org/t/release-aab-violates-android-15-16kb-page-alignment-requirement-4-6-2/140036)
- [GitHub — `godotengine/godot#113780` (`4.6.dev6` Mono Template Download Bug)](https://github.com/godotengine/godot/issues/113780)
- Internal Repository Cross-Link: [`Godot 4.5`–`4.7` Platform & Rendering Deep Dive](godot-45-to-47-android-16kb-stencil-buffers-uid-preloads-and-individual-export-templates-2026.md)
