# egui 0.35–0.38.1: AccessKit Trees, egui_mcp Agent Inspection, Skrifa/vello_cpu & EmbeddedView for Arcade Launchers (2026)

- **Slug**: `egui-035-to-0381-accesskit-egui-mcp-skrifa-and-embedded-view-for-launchers-2026`
- **Category**: Game Launchers, Immediate-Mode UI & Accessibility Tooling
- **Lane**: `games-and-engines` (Lane 1)
- **Status**: `r2` (researched)
- **Last Researched**: `2026-12-24`
- **Next Refresh**: `2027-06-24`
- **Related Items**:
  - [egui 0.38 EmbeddedView & egui_mcp CI Verification for ROC Arcade Launcher Starter](./egui-038-embedded-view-and-egui-mcp-ci-for-roc-arcade-starter.md)
  - [LibGodot Embedding & AccessKit Patterns for ROC Arcade Starter](./libgodot-embedding-and-accesskit-patterns-for-roc-arcade-starter.md)
  - [Godot 4.5–4.6: Jolt, LibGodot, AccessKit & Android GABE (2026)](./godot-45-to-46-jolt-libgodot-accesskit-and-android-gabe-2026.md)
- **Tracking**: `Refs #20785`, `Refs #28437`

## 1. Executive Summary

Between **June and December 2026**, Rust's **`egui`** (`0.35.0` through `0.38.1`, sponsored by Rerun) matured from a debug-overlay library into a serious cross-platform launcher and tool-UI framework ([egui Releases](https://github.com/emilk/egui/releases), [egui CHANGELOG](https://github.com/emilk/egui/blob/master/CHANGELOG.md)). Four 2026 additions are directly relevant to the **ROC Arcade** launcher and `id` desktop/web tools: first-class **AccessKit** semantic annotations (`Response::accessible_name`, `Ui::label_inputs_by`, `Area::role`), the **`egui_inspection` + `egui_mcp`** live AccessKit-tree inspection protocol (`EGUI_INSPECTION=1`, port `5719`) for automated UI testing, **`Skrifa` + `vello_cpu`** hinted font rendering replacing `ab_glyph`, and **`EmbeddedView`** hole-cutting (`Shape::Clear`) for compositing native OS or game viewports underneath transparent `egui` HUDs.

## 2. Key 2026 Capabilities (`0.35.0` → `0.38.1`)

| Feature / Milestone                | Technical Details                                                                                                                                                                                                                                                                                                                                                                    | Why It Matters for Launchers & Games                                                                      |
| ---------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ | --------------------------------------------------------------------------------------------------------- |
| **AccessKit Semantics**            | `Response::accessible_name`, `Ui::label_inputs_by` / `Ui::name_inputs`, `Area::role` (`#8604`/`#8608`/`#8612`); invisible widgets hidden from tree (`#8621`); improved arrow-key menu navigation (`#8548`) ([egui Releases](https://github.com/emilk/egui/releases))                                                                                                                 | Screen-reader & keyboard/gamepad-friendly arcade menus without maintaining a parallel retained-mode DOM   |
| **`egui_inspection` & `egui_mcp`** | `InspectionPlugin` in `egui_inspection` + `eframe` `inspection` feature (`EGUI_INSPECTION=1`, listens on port `5719`) reads the live AccessKit tree and injects events; `egui_mcp` from `rerun-io/kittest_inspector` ([egui Releases](https://github.com/emilk/egui/releases), [egui CHANGELOG](https://github.com/emilk/egui/blob/master/CHANGELOG.md))                             | Enables deterministic UI smoke tests and AI-agent bug reproduction against real running launcher binaries |
| **`EmbeddedView` Compositing**     | Transparent `egui` surface cuts a hole via `Shape::Clear` so a native widget/viewport renders underneath, reporting bounds in `PlatformOutput` (`EmbeddedViewOutput`) ([egui Releases](https://github.com/emilk/egui/releases))                                                                                                                                                      | Clean pattern for rendering an arcade game canvas or video preview below an `egui` launcher/HUD overlay   |
| **`Skrifa` + `vello_cpu` Text**    | Replaced `ab_glyph` with `Skrifa` + `vello_cpu` (`#7694`), enabling font hinting, variable font hooks (live variation updates still had an open fix PR), and path toward color emoji ([egui CHANGELOG](https://github.com/emilk/egui/blob/master/CHANGELOG.md))                                                                                                                      | Sharper small-size typography on 1080p/non-HiDPI arcade monitors                                          |
| **API & Ergonomics Shifts**        | `App::ui(&mut Ui)` replaces `App::update`; `Context::run_ui`; `default_fonts` no longer a default feature (`#8583`); `Id::unique`/`IdSaltSet` replacing deprecated `Id::new`; OS window chrome theme sync; improved `eframe` web mobile keyboard ([egui Releases](https://github.com/emilk/egui/releases), [egui CHANGELOG](https://github.com/emilk/egui/blob/master/CHANGELOG.md)) | Smaller Wasm bundles when omitting bundled fonts + cleaner mobile-web input                               |

## 3. Trade-Offs & Failure Modes

- **Frequent Breaking API Churn**: Moving from `0.35` to `0.38` deprecated `App::update`, `Context::run`, and `Id::new`, changed `ViewportCommand::Screenshot` to a callback, and dropped `default_fonts` from defaults—pin `egui` versions tightly and budget periodic upgrades.
- **Security Posture of `EGUI_INSPECTION=1`**: Binding an inspection/event-injection port (`5719`) is strictly for dev/CI harnesses; keep the `eframe` `inspection` feature disabled in release binaries.
- **Native-View Z-Ordering**: `EmbeddedView` requires transparent surfaces and `Shape::Clear` holes, meaning popups overlapping the native viewport need careful clipping/platform testing across Windows, macOS, Linux, and Web.

## 4. Cross-Platform, Wasm & Android Implications

- **Wasm Size & Mobile Input**: Dropping `default_fonts` from default features lets Wasm builds ship tailored arcade pixel/sans fonts without carrying unused fallback bytes, while `0.36+` `eframe` web mobile-keyboard fixes improve touch-device playability.

## 5. Concrete Relevance to `developing-today/code` (ROC Arcade `#28437` & `id`)

- **ROC Arcade Desktop/Web Launcher**: Pairing `egui 0.38+` (`AccessKit` roles + `EmbeddedView` + `Skrifa`) with `egui_inspection` / `kittest` gives the ROC Arcade launcher accessible keyboard navigation, crisp HUD overlays, and automated CI UI verification in pure Rust.

## 6. Verification & Epistemic Notes

- **Verified Facts**: `egui 0.35.0` (Jun 25, 2026) through `0.38.1` (Dec 2026) features—AccessKit APIs (`#8604`, `#8608`, `#8612`, `#8621`, `#8548`), `egui_inspection`/`egui_mcp` (`EGUI_INSPECTION=1`, port `5719`), `EmbeddedView` (`Shape::Clear`), `Skrifa` + `vello_cpu` (`#7694`), `default_fonts` removal (`#8583`), `Id::unique`, `App::ui`, OS chrome theme sync, and mobile web keyboard improvements—are verified directly from `github.com/emilk/egui` releases and `CHANGELOG.md`.
