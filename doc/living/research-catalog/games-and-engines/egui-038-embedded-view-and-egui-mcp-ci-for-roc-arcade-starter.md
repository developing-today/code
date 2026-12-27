# egui 0.38 `EmbeddedView` & `egui_mcp` CI Verification for ROC Arcade Launcher

- **Slug**: `egui-038-embedded-view-and-egui-mcp-ci-for-roc-arcade-starter`
- **Category**: Launcher UI & Automated Testing
- **Lane**: `games-and-engines` (Lane 1)
- **Status**: `r2` (researched)
- **Last Researched**: `2026-12-26`
- **Next Refresh**: `2027-06-26`
- **Related Items**:
  - [egui 0.35–0.38.1: AccessKit Trees, egui_mcp Agent Inspection, Skrifa/vello_cpu & EmbeddedView for Arcade Launchers (2026)](./egui-035-to-0381-accesskit-egui-mcp-skrifa-and-embedded-view-for-launchers-2026.md)
  - [LibGodot Embedding & AccessKit Patterns for ROC Arcade Starter](./libgodot-embedding-and-accesskit-patterns-for-roc-arcade-starter.md)
  - [Godot 4.5–4.6: Jolt, LibGodot, AccessKit & Android GABE (2026)](./godot-45-to-46-jolt-libgodot-accesskit-and-android-gabe-2026.md)
- **Tracking**: `Refs #20785`, `Refs #28437`

## 1. Executive Summary

Paired with [egui 0.35–0.38.1 (2026)](./egui-035-to-0381-accesskit-egui-mcp-skrifa-and-embedded-view-for-launchers-2026.md), this deep dive specifies how a pure-Rust **ROC Arcade (`#28437`)** desktop and web launcher shell can combine **`egui 0.38.1`**'s two headline 2026 primitives:

1. **`EmbeddedView` Compositing** (`EmbeddedViewPlacement::Below` with `Shape::Clear` hole-cutting and `EmbeddedViewOutput::view_input_areas` pass-through) to render a native or WebGPU game viewport directly beneath a transparent `egui` HUD/launcher overlay ([egui Releases `0.38.0`/`0.38.1`](https://github.com/emilk/egui/releases)).
2. **AccessKit-Backed Automated CI & Agent Verification** via `Response::accessible_name` / `Area::role`, `egui_inspection` (`InspectionPlugin` + `eframe/inspection` feature gated behind `EGUI_INSPECTION=1` on `127.0.0.1:5719`), `egui_inspection_tools` for in-process `kittest` CI harnesses, and `egui_mcp` for interactive agent bug reproduction ([egui Releases](https://github.com/emilk/egui/releases), [egui_mcp on Lib.rs](https://lib.rs/crates/egui_mcp)).

## 2. Architecture & Mechanics

### 2.1 `EmbeddedView` Compositing Modes (`Below` vs. `Above`)

`egui 0.38.0` (Dec 1, 2026) and `0.38.1` (Dec 15, 2026) introduced `egui::EmbeddedView` (`EmbeddedWidget`) so external surfaces—game viewports, video previews, maps, or webviews—integrate cleanly with immediate-mode UI layout ([egui Releases](https://github.com/emilk/egui/releases)):

| Placement Mode                                                  | Rendering Pipeline                                                                                                    | Input Routing                                                                                                                  | Trade-Offs & Failure Modes                                                                                                                  |
| :-------------------------------------------------------------- | :-------------------------------------------------------------------------------------------------------------------- | :----------------------------------------------------------------------------------------------------------------------------- | :------------------------------------------------------------------------------------------------------------------------------------------ |
| **`EmbeddedViewPlacement::Below`** _(Preferred for ROC Arcade)_ | Transparent `egui` surface cuts a hole with `Shape::Clear` so the underlying native/WebGPU game surface shows through | Host consumes `PlatformOutput`'s `EmbeddedViewOutput.view_input_areas` to forward pointer/keyboard events to the game viewport | Requires a transparent `egui` framebuffer; preserves crisp `egui` pause menus, modal shadows, and toast backdrops rendered _above_ the game |
| **`EmbeddedViewPlacement::Above`** _(Fallback)_                 | Underlying surface is rendered above `egui`, clipped to `EmbeddedViewOutput.view_paint_areas`                         | Host clips embedded input to `view_input_areas`                                                                                | Works when the `egui` surface lacks alpha transparency, but `egui` popups overlapping the viewport lose their shadows and backdrops         |

### 2.2 AccessKit Semantics, `egui_inspection_tools` & `egui_mcp` CI Pipeline

Because `egui` is immediate-mode, pixel-based screenshot diffing is brittle across DPI scales and platforms. `egui 0.38` solves this by treating the **AccessKit tree** as the canonical semantic test contract:

- **Widget Annotation Contract**: Launcher controls expose deterministic labels via `Response::accessible_name`, `Ui::label_inputs_by`, and `Area::role`, while invisible widgets are automatically omitted from the tree ([egui Releases](https://github.com/emilk/egui/releases)).
- **Two Verification Surfaces**:
  1. **Headless In-Process CI (`egui_inspection_tools` + `kittest`)**: Calls inspection queries and input injection directly in-process without opening TCP sockets—ideal for deterministic `cargo test` gates on every PR ([egui_mcp on Lib.rs](https://lib.rs/crates/egui_mcp)).
  2. **Out-of-Process Live Inspection (`eframe/inspection` + `egui_mcp`)**: Launching `EGUI_INSPECTION=1 cargo run --features eframe/inspection` activates `InspectionPlugin` on `127.0.0.1:5719`. When `EGUI_INSPECTION` is unset or falsy (`0`/`false`), the listener is completely disabled. External agents (`egui-mcp` from `rerun-io/egui_crates`) call `ui_attach` to traverse the AccessKit tree and inject events ([egui_mcp on Lib.rs](https://lib.rs/crates/egui_mcp)).

### 2.3 Runtime Font Loading & Wasm Footprint (`0.38`)

`egui 0.38` removes `default_fonts` from default Cargo features (`#8583`) and adds two host hooks: `Context::add_glyph_rasterizer(GlyphRasterizer)` (used by `eframe` on Web via an off-screen canvas, `#8490`/`#8545`) and `Context::add_font_provider(Arc<dyn FontProvider>)` (backed on native by `egui_system_font_provider` + `fontique`, `#8512`) ([egui Releases](https://github.com/emilk/egui/releases)). Pairing `default-features = false` with a single compact pixel/UI font trims hundreds of kilobytes from Wasm launcher payloads.

## 3. Trade-Offs, Failure Modes & Cross-Platform Implications

- **Release Binary Security Boundary**: Never enable the `eframe/inspection` Cargo feature in production release builds; isolate it behind a workspace `ci-inspect` / dev-only feature so port `5719` event-injection code is never compiled into shipped binaries.
- **Occluded-Window Screenshot Pitfall**: `egui_mcp` notes that reading the AccessKit tree and injecting input work even when the app window is in the background, **but** screenshot capture requires a rendered frame—which macOS (and composited desktops) will not produce for a minimized or fully occluded window ([egui_mcp on Lib.rs](https://lib.rs/crates/egui_mcp)). Headless CI should assert semantic AccessKit tree state rather than relying on OS window screenshots.
- **Wasm & Android Behavior**: On Web, `egui_webview` uses iframes while native uses Chromium Embedded (with `WKWebView`/`WebView2` backends still in progress in `0.38`); for ROC Arcade, the game canvas itself is a Rust/Wasm/WebGPU surface rather than a WebView, avoiding Chromium bloat while still reusing `EmbeddedViewPlacement::Below` bounds reporting.
- **API Churn Risk**: `egui` `0.35` → `0.38` introduced multiple breaking trait/API shifts (`App::ui(&mut Ui)`, `Context::run_ui`, `Id::unique`, `default_fonts` opt-in). Pin exact minor versions in `Cargo.toml` and encapsulate `egui` behind a thin `roc-launcher-ui` crate.

## 4. Epistemic Verification Notes

- **Verified Facts**:
  - `egui 0.38.0` (Dec 1, 2026) and `0.38.1` (Dec 15, 2026) shipped `EmbeddedView` (`EmbeddedViewPlacement::Below` with `Shape::Clear` and `EmbeddedViewOutput.view_input_areas`, plus `Above` with `view_paint_areas`), `Context::add_glyph_rasterizer`, `Context::add_font_provider` (`egui_system_font_provider` / `fontique`), and `egui_inspection` (`EGUI_INSPECTION=1`, `127.0.0.1:5719`) ([egui Releases](https://github.com/emilk/egui/releases)).
  - `egui_inspection_tools` provides in-process inspection without MCP, `egui_mcp` installs from `rerun-io/egui_crates` (`ui_attach`), and macOS occluded/minimized windows suppress screenshot frames while still allowing tree reads and event injection ([egui_mcp on Lib.rs](https://lib.rs/crates/egui_mcp)).
- **Vendor / Upstream Claims**:
  - Upstream notes that native system WebView backends (`WKWebView`/`WebView2`) and a general frame-by-frame `kittest` inspection GUI are planned/in progress on `egui_crates` ([egui Releases](https://github.com/emilk/egui/releases)).
- **Speculation / Design Proposals**:
  - Wrapping `egui 0.38.1` inside a thin `roc-launcher-ui` crate with a dev-only `ci-inspect` feature and asserting AccessKit role trees in `Launchpad` CI is an architectural proposal for `developing-today/code`, not yet implemented in-repo.

## 5. Concrete Relevance to `developing-today/code` (`id`, Roc, Launchpad, Super, Fleet)

- **ROC Arcade (`#28437`) & Roc**: `EmbeddedViewPlacement::Below` lets a pure-Rust `egui` shell draw crisp, accessible pause menus, cartridge pickers, and History Viewer scrubbers over a `wgpu`/Roc game surface without re-implementing widget layout inside every cartridge.
- **`Launchpad` & `Fleet` CI**: Wiring `egui_inspection_tools` into `cargo test` gives `Launchpad` deterministic, pixel-independent UI smoke tests (verifying cartridge launch, pause/resume, and controller remapping via AccessKit roles) across headless Linux CI runners.
- **`id` & `Super`**: The same AccessKit + `egui_inspection` pattern applies to `id` desktop sync dashboards and `Super` native companion tools, keeping local-first UI verification fast and agent-debuggable.

## 6. Primary Citations & Links

- [GitHub — `emilk/egui` Releases (`0.38.0` / `0.38.1`)](https://github.com/emilk/egui/releases)
- [GitHub — `emilk/egui` `CHANGELOG.md`](https://github.com/emilk/egui/blob/master/CHANGELOG.md)
- [Lib.rs — `egui_mcp` & `egui_inspection_tools` Crate Documentation](https://lib.rs/crates/egui_mcp)
