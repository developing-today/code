# Research Supplement: Immediate-Mode vs. Retained UI, GPU Vector Pipelines, and AccessKit (Track F: F25-F27)

Date: 2026-12-11
Parent tracking: developing-today/code#21513 (Refs #18437, #20785)
Track coverage: Track F (F25 immediate-mode vs. retained UI in egui and Dear ImGui, F26 Vello and Skia GPU vector rendering, F27 AccessKit cross-platform accessibility trees)
Status: Additive research supplement (original 2026-12-02 research track records remain untouched)

## 1. Scope and Questions

This supplement examines native GUI architecture choices for ID's desktop and cross-platform shell:

1. Where do immediate-mode UIs (`egui`, Dear ImGui) simplify state synchronization compared to retained scene graphs, and where do they hit layout or power-efficiency limits?
2. How do GPU compute-shader vector renderers (Vello) compare to traditional CPU/GPU hybrid 2D engines (Skia) for crisp text, paths, and large canvases?
3. How does AccessKit expose retained semantic accessibility trees to native OS screen readers when rendering custom GPU-drawn interfaces?

## 2. Primary Source Findings

### 2.1 Immediate-Mode vs. Retained UI Trade-Offs (F25)

Immediate-mode GUI libraries such as `egui` and Dear ImGui rebuild widget descriptions from application state on each frame rather than maintaining a separate synchronized widget tree (see [egui Repository](https://github.com/emilk/egui) and [Dear ImGui Repository](https://github.com/ocornut/imgui)).

- **Strengths**: Eliminates stale UI-to-model synchronization bugs, simplifies dynamic inspector panels, and makes prototyping tools fast.
- **Limitations**: Multi-pass layout (such as complex flex/grid wrapping or right-aligned variable-width headers) can require single-frame lag or cached measurements; idle power consumption requires event-driven repaint scheduling rather than continuous 60 FPS loops.

### 2.2 Vello and Skia GPU Vector Rendering (F26)

Custom native shells need fast, resolution-independent 2D rendering for text, shapes, and zoomable canvases:

- **Vello** (see [Linebender Vello](https://github.com/linebender/vello)): Executes 2D vector path flattening, tiling, and compositing primarily in GPU compute shaders (`wgpu`), scaling smoothly to dense scenes with tens of thousands of paths while remaining pure Rust.
- **Skia** (see [Skia Documentation](https://skia.org/docs/)): Mature C++ 2D graphics engine powering Chrome, Android, and Flutter with battle-tested glyph rasterization, color management, and multi-backend GPU support, at the cost of a large C++ build dependency.

### 2.3 AccessKit Cross-Platform Accessibility Trees (F27)

Custom GPU-rendered UIs are invisible to OS screen readers, voice control, and keyboard automation unless they publish a native accessibility tree. AccessKit provides a Rust-native retained tree abstraction that bridges custom UI toolkits to UI Automation (Windows), NSAccessibility (macOS), AT-SPI (Linux/Unix), and Android accessibility APIs (see [AccessKit](https://accesskit.dev/) and [AccessKit Repository](https://github.com/AccessKit/accesskit)).

- **Incremental tree updates**: Rather than rebuilding OS accessibility nodes from scratch on every frame, the UI emits compact `TreeUpdate` diffs naming changed node roles, labels, bounds, and focus targets.
- **Action routing**: Assistive technologies invoke semantic actions (click, focus, scroll, set value) that AccessKit dispatches back into the application event loop.

## 3. Comparative Summary

| Component         | Paradigm               | Implementation Stack | Primary Strength                                | Primary Trade-Off                                  |
| ----------------- | ---------------------- | -------------------- | ----------------------------------------------- | -------------------------------------------------- |
| egui / Dear ImGui | Immediate-mode UI      | Rust / C++           | Zero state-sync boilerplate                     | Complex multi-pass layout and text shaping limits  |
| Vello             | GPU compute-shader 2D  | Pure Rust (`wgpu`)   | High scene throughput, clean Rust build         | Younger ecosystem and GPU compute requirements     |
| Skia              | Hybrid CPU/GPU 2D      | C++                  | Mature typography, color, and platform coverage | Heavy C++ toolchain and binary size                |
| AccessKit         | Retained semantic tree | Pure Rust            | Native screen-reader support across OSes        | Requires maintaining stable node IDs across frames |

## 4. Design Takeaways for ID

1. **Use event-driven repainting regardless of UI paradigm**: Only redraw on input, animation, or data deltas so native ID shells stay cool and battery-friendly.
2. **Assign stable semantic node IDs early for AccessKit**: Even if parts of the ID shell use immediate-mode panels, pairing them with stable AccessKit node IDs ensures screen readers and keyboard navigation remain first-class.
3. **Evaluate pure-Rust rendering (`wgpu` / Vello) alongside text-shaping needs**: Keeping the rendering stack pure Rust simplifies cross-compilation, provided font fallback and subpixel text clarity meet desktop standards.

## 5. References

1. [egui Repository](https://github.com/emilk/egui)
2. [Dear ImGui Repository](https://github.com/ocornut/imgui)
3. [Linebender Vello](https://github.com/linebender/vello)
4. [Skia Documentation](https://skia.org/docs/)
5. [AccessKit](https://accesskit.dev/)
6. [AccessKit Repository](https://github.com/AccessKit/accesskit)
   | Component | Paradigm | Implementation Stack | Primary Strength | Primary Trade-Off |
   | --- | --- | --- | --- | --- |
   | egui / Dear ImGui | Immediate-mode UI | Rust / C++ | Zero state-sync boilerplate | Complex multi-pass layout and text shaping limits |
   | Vello | GPU compute-shader 2D | Pure Rust (`wgpu`) | High scene throughput, clean Rust build | Younger ecosystem and GPU compute requirements |
   | Skia | Hybrid CPU/GPU 2D | C++ | Mature typography, color, and platform coverage | Heavy C++ toolchain and binary size |
   | AccessKit | Retained semantic tree | Pure Rust | Native screen-reader support across OSes | Requires maintaining stable node IDs across frames |
