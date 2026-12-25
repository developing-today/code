# Godot 4 Web/Wasm32 & Android Export Pipelines: Single-Threaded Wasm, COOP/COEP & Audio Limits

- **Status**: `r2` (Deep Research)
- **Lane**: Lane 1 — Games & Engines (`research-library-lane1-b015-v1`)
- **Last Verified**: 2026-12-21
- **Tracking**: Refs #20785, #28437

## Overview

**Godot 4** (MIT-licensed) is the leading open-source general-purpose 2D/3D game engine, but shipping Godot 4 titles to **web browsers (WebAssembly)** and **mobile** involves sharp technical trade-offs that directly affect hosting, audio, scripting language choice, and download size. Since **Godot 4.3** (and continuing through **Godot 4.7.x** in late 2026), **single-threaded Web export** is the default—resolving the notorious `SharedArrayBuffer` / COOP+COEP hosting barrier at the cost of specific Web Audio limitations ([Godot Docs: Exporting for the Web](https://docs.godotengine.org/en/stable/tutorials/export/exporting_for_web.html), [Godot vs Unity Web Games 2026](https://app.cinevva.com/guides/godot-vs-unity-web-games)).

## Verified Web/Wasm32 Constraints (Godot 4.3–4.7.2)

### 1. Single-Threaded Default vs. `SharedArrayBuffer` (COOP/COEP)

- **No Cross-Origin Isolation Required**: Setting `variant/thread_support=false` (the default since Godot 4.3) removes the requirement for `SharedArrayBuffer` and `Cross-Origin-Opener-Policy` / `Cross-Origin-Embedder-Policy` HTTP headers, allowing builds to run cleanly on static hosts (GitHub Pages, Cloudflare Pages, itch.io iframes) and fixing historical macOS/iOS Safari thread crashes ([Godot Docs: Exporting for the Web](https://docs.godotengine.org/en/stable/tutorials/export/exporting_for_web.html), [How to Host a Godot 4 Web Export](https://pita.sh/blog/how-to-host-a-godot-4-web-export)).
- **Web Audio Sample-Mode Trade-Off**: Single-threaded Web exports use the Web Audio API in **Sample playback mode** for low latency, which disables **AudioEffects**, **reverb/doppler**, and **procedural audio generation** ([Godot Docs: Exporting for the Web](https://docs.godotengine.org/en/stable/tutorials/export/exporting_for_web.html)).

### 2. Scripting, Renderer & Payload Ceilings

- **No Official C# (.NET) Web Export in Godot 4**: As of **Godot 4.7.2** (and 4.8 dev snapshots in late 2026), projects written in **C# cannot officially export to WebAssembly**; Web builds must use **GDScript** (or GDExtension with `Extension Support` enabled) ([Godot Docs: Exporting for the Web](https://docs.godotengine.org/en/stable/tutorials/export/exporting_for_web.html), [Godot vs Unity Web Games 2026](https://app.cinevva.com/guides/godot-vs-unity-web-games)).
- **Renderer**: Web exports require **WebGL 2.0** (`Compatibility` renderer), with Safari exhibiting more WebGL 2.0 quirks than Chromium/Firefox.
- **Binary Size**: A stock empty Godot 4 web build compresses to roughly **5 MB Brotli** (~8.7 MB zipped / ~42 MB uncompressed on Godot 4.4); mobile web cold starts benefit significantly from compiling stripped custom export templates with unused 3D/physics modules disabled ([Godot Web Export Guide](https://oryn.dev/blog/godot-web-export), [Godot Docs](https://docs.godotengine.org/en/stable/tutorials/export/exporting_for_web.html)).

## Comparison for ROC Arcade Catalog (`#28437`)

- **When Godot 4 Wins**: Rich 2D/3D editor workflows, tilemaps, animation state machines, and rapid GDScript prototyping targeting desktop + Android + Web.
- **When Lean Rust/Roc Wasm Wins**: Instant-load `< 500 KB` arcade micro-games, procedural WebAudio synths, and deterministic rollback/replay engines where a 5–9 MB engine runtime and single-threaded audio limits are unnecessary overhead ([Macroquad & Miniquad (Starter Draft)](../software-tools/macroquad-ggez-miniquad-rust-wasm-2d.md), [UX Mobile & Accessibility](../crosscutting/ux-mobile-accessibility.md)).

## Related Catalog Entries

- [Macroquad & Miniquad Rust 2D Wasm/Android Frameworks (Starter Draft)](../software-tools/macroquad-ggez-miniquad-rust-wasm-2d.md)
- [CRT Shaders, Integer Scaling & WebGPU Pixel Art (Starter Draft)](../topics-concepts/crt-shaders-integer-scaling-pixel-art-webgpu.md)
- [AccessKit & ARIA Canvas](../software-tools/accesskit-aria-canvas.md)
- [UX Mobile & Accessibility](../crosscutting/ux-mobile-accessibility.md)

## Sources

- [Godot Documentation — Exporting for the Web](https://docs.godotengine.org/en/stable/tutorials/export/exporting_for_web.html)
- [Pita — How to Export and Host a Godot 4 Web Game (Dec 1, 2026)](https://pita.sh/blog/how-to-host-a-godot-4-web-export)
- [Oryn.dev — Godot 4 Web Export Guide (Nov 3, 2026)](https://oryn.dev/blog/godot-web-export)
- [Cinevva — Godot vs Unity for Web Games (2026)](https://app.cinevva.com/guides/godot-vs-unity-web-games)
