# ProseMirror

- **Status**: Active Baseline (Refreshed in Lane 3 `b009`)
- **Category**: Software & Tools — Rich-Text / Structured Document Editor Toolkit
- **Last Verified**: 2026-12-29
- **Repository Usage**: Installed in `pkgs/id-explorer/package.json` (`prosemirror-collab`, `prosemirror-commands`, `prosemirror-history`, `prosemirror-inputrules`, `prosemirror-keymap`, `prosemirror-model`, `prosemirror-schema-basic`, `prosemirror-schema-list`, `prosemirror-state`, `prosemirror-transform`, `prosemirror-view`).
- **Related Issues**: `#20785`, `#28273`, `#28275`, `#28444`, `#26242`, `#26263`, `#26288`, `#28280`, `#28285`
- **Related Catalog Entries**:
  - [Compose Multiplatform 1.10–1.13 & Kotlin 2.2.20–2.5.0](../languages-apps-runtimes/compose-multiplatform-110-to-113-and-kotlin-2220-to-250-stable-wasm-nav3-hot-reload-and-android-2026.md)
  - [KMP Swift Export & UniFFI Rust Core](kmp-swift-export-uniffi-rust-core.md)
  - [Research Catalog Index](../README.md)

## Overview

ProseMirror is a modular toolkit for building structured, schema-validated rich-text editors on top of browser `contenteditable`. Rather than treating the DOM as the source of truth, ProseMirror models documents as immutable, persistent node trees updated via atomic `Transaction` objects composed of invertible `Step` transforms. This architecture makes it a strong fit for `pkgs/id-explorer` and the `id` ecosystem's collaborative editing, structured wiki/vault links (`[[` autocomplete and Atlas embeds delivered in Wave 1D/2D `#28273`, `#28280`, `#28285`), and deterministic serialization.

## Core Architecture & Modules Used in `pkgs/id-explorer`

- **Document & Schema (`prosemirror-model`, `prosemirror-schema-basic`, `prosemirror-schema-list`)**: Enforces strict structural invariants so malformed HTML or arbitrary DOM mutations cannot corrupt document state.
- **State & Transforms (`prosemirror-state`, `prosemirror-transform`, `prosemirror-history`)**: Immutable `EditorState` transitions with step mapping (`Mapping`) for rebaseable history and collaborative edits.
- **Collaboration (`prosemirror-collab`)**: Authority-sequenced step rebasing; pairs cleanly with backend sync or CRDT bridges when offline-first merging is required.
- **View & Input (`prosemirror-view`, `prosemirror-commands`, `prosemirror-inputrules`, `prosemirror-keymap`)**: Reconciles `EditorState` to the DOM while intercepting browser `beforeinput`, selection, and IME composition events.

## Known Operational & Runtime Edge Cases (2026 Audit)

### 1. Android IME & Composition Handling

- **Composition Model**: Since `prosemirror-view` 1.9.0, ProseMirror no longer freezes DOM synchronization for the entire duration of an IME composition; instead, it emits fine-grained transactions during composition while avoiding decoration mutations on the actively composed text node unless the node itself is replaced (which forces composition termination).
- **Android `contenteditable` Pitfalls**: Almost all typing on Android soft keyboards flows through IME composition. Inclusive marks and synthetic mark-cursor DOM elements can still trigger single-character selection jumps or split-mark glitches on Android WebView/Chrome.
- **Step Volume on CJK / IME Input**: Fine-grained composition transactions generate multiple intermediate steps per committed word; persistence layers and collaborative sync logs should apply step merging or debounce history/storage writes rather than storing every intermediate composition step verbatim.

### 2. Large Document Performance & Browser Reflows

- **Chromium `contenteditable` Bottleneck**: On very large documents (50+ to 100+ pages), typing and layout lag in Chromium-based browsers is frequently dominated by browser `contenteditable` reflows and third-party spellcheck/grammar extensions (e.g., Grammarly, OS spellcheckers) running in the same browsing context.
- **Focus Class Reflows**: Toggling wrapper classes such as `ProseMirror-focused` on focus/blur can trigger full-document style recalculation and multi-hundred-millisecond stalls on massive documents if CSS selectors descend from `.ProseMirror-focused`.
- **Custom Style / Decoration Plugins**: Recomputing node attributes or heavy decoration sets across the entire document on every transaction degrades O(N) with document length; use `DecorationSet.map(tr.mapping, tr.doc)` and scope recalculations to changed ranges (`tr.steps`).

## Integration Checklist for `id-explorer` & Future Mobile WebViews

- Keep `.ProseMirror-focused` CSS rules flat (avoid deep descendant selectors that force full-tree style invalidation).
- Debounce or merge intermediate IME composition steps before persisting snapshots or transmitting over collaborative channels.
- When evaluating Android WebView embedding vs. native Jetpack Compose text surfaces, test Android Gboard composition + `[[` autocomplete triggers explicitly on physical devices.
- For documents exceeding ~50 pages, consider section-level chunking or viewport virtualization rather than rendering a monolithic `contenteditable` tree.

## Verified References

- [ProseMirror Official Guide & Reference](https://prosemirror.net/docs/guide/)
- [Composition Overhaul (`prosemirror-view` 1.9.0) — discuss.ProseMirror](https://discuss.prosemirror.net/t/composition-overhaul/1923)
- [Contenteditable on Android Pitfalls & Mark Cursor Issues — discuss.ProseMirror](https://discuss.prosemirror.net/t/contenteditable-on-android-is-the-absolute-worst/3810)
- [IME / Composition and Flushing the DOM — discuss.ProseMirror](https://discuss.prosemirror.net/t/ime-composition-and-flushing-the-dom/1756)
- [Performance Issues with ProseMirror and Chrome on Large Documents — discuss.ProseMirror](https://discuss.prosemirror.net/t/performance-issues-with-prosemirror-and-chrome/2498)
- [`ProseMirror-focused` Class Reflow Lag in Huge Documents — discuss.ProseMirror](https://discuss.prosemirror.net/t/class-name-prosemirror-focused-cause-lag-in-huge-documents/6033)
- [Optimizing ProseMirror Custom Style Plugins for Large Documents — discuss.ProseMirror](https://discuss.prosemirror.net/t/optimizing-prosemirror-custom-style-plugin-for-large-documents/8252)

## Living Roc Host ABI Cross-Reference

Collaborative ProseMirror document surfaces and companion Roc/Wasm apps under `pkgs/id/` run over host platforms implementing the living Roc host ABI contracts audited at `6d603c2d3a69`:

- **World sandbox (`roc-world`):** [`pkgs/id/examples/roc-world/ABI.md`](../../../../pkgs/id/examples/roc-world/ABI.md) (16 `plaza_*` Wasm exports + linear `memory` + optional Roc Wasm32 linker stack globals trio `__stack_pointer`/`__stack_low`/`__stack_high`; `plaza_abi_version() -> 1`, `plaza_compiler_dialect_version() -> 1` for `roc-v1`, `plaza_state_codec_version() -> 1` for `utf8-text-v1`; 8 `roc_*` callbacks in `platform.roc`), matching [`pkgs/id/crates/id-worlds/src/sandbox.rs`](../../../../pkgs/id/crates/id-worlds/src/sandbox.rs).
- **Browser Wasm (`roc-web-wasm`):** [`pkgs/id/examples/roc-web-wasm/ABI.md`](../../../../pkgs/id/examples/roc-web-wasm/ABI.md) (14 `web_*` Wasm exports + linear `memory`; `web_abi_version() -> 1`; 8 `roc_*` callbacks in `platform.roc`).
- **Stdio host (`roc-stdio`):** [`pkgs/id/examples/roc-stdio/platform.roc`](../../../../pkgs/id/examples/roc-stdio/platform.roc) (3 `roc_*` callbacks: `roc_init`, `roc_update`, `roc_view` on `x64musl` and `arm64musl`).
