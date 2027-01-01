---
created: 2026-12-20
last-modified: 2027-01-01
revision: 3
---

# AccessKit & ARIA Shadow Trees for Canvas UIs

- **Status:** `r2` (Promoted Deep Dive)
- **Category:** `software-tool`
- **Tracking Issue(s):** `#28667, #28659, #27725, #28272`
- **Related Entries:** [`ux-mobile-accessibility.md`](../crosscutting/ux-mobile-accessibility.md), [`mml-webaudio-chiptune.md`](mml-webaudio-chiptune.md)
- **Last Updated:** `2027-01-01`

## 1. Executive Summary

Custom-rendered UIs — HTML5 `<canvas>`, WebGL/WebGPU viewports, native Rust GPU toolkits (`winit`/`egui`/`iced`/`bevy`), and terminal/line-mode shells — bypass native platform widgets and therefore present an opaque bitmap to screen readers, voice control, and switch devices unless the application explicitly maintains a parallel semantic accessibility tree. **AccessKit** (`AccessKit/accesskit`) provides a cross-platform Rust accessibility tree model (`Node`, `Role`, `TreeUpdate`, `ActionRequest`) backed by an in-memory retained consumer (`accesskit_consumer`) and native platform adapters for Windows UI Automation, macOS NSAccessibility, Linux AT-SPI, Android, iOS, and Web ([AccessKit GitHub](https://github.com/AccessKit/accesskit); [AccessKit ARCHITECTURE.md](https://github.com/AccessKit/accesskit/blob/main/ARCHITECTURE.md)).

On the web, because `<canvas>` has no native child-object accessibility model in MSAA/UIA/AX and W3C/WHATWG canvas fallback-DOM rules remain ambiguous for interactive apps ([WHATWG HTML #7490](https://github.com/whatwg/html/issues/7490); [W3C Using ARIA](https://www.w3.org/TR/using-aria/)), production canvas toolkits mirror their semantic tree into a visually hidden or overlaid **HTML/ARIA DOM projection** (e.g., [`egui_web_accesskit`](https://docs.rs/egui-web-accesskit/latest/egui_web_accesskit/)). For `developing-today/code`, combining AccessKit's typed `TreeUpdate` diffs with deterministic web ARIA projection and `pkgs/id/accessibility/` conformance gates gives all **393** apps in `pkgs/id/apps/` (`378/393` declaring `platforms.line_mode = true`, `6/393` currently declaring `[accessibility]` in `app.toml`) a single semantic contract across desktop, mobile, web, and terminal shells.

## 2. Architecture, Protocol & State Models

### 2.1 AccessKit Core Data & Diff Model

AccessKit cleanly separates **tree producers** (UI toolkits and app engines), **tree retention/diffing** (`accesskit_consumer`), and **platform adapters** (`adapters/*`) ([AccessKit ARCHITECTURE.md](https://github.com/AccessKit/accesskit/blob/main/ARCHITECTURE.md)):

- **`Node` & `Role`**: Each `Node` is an immutable snapshot of a semantic UI element carrying a `Role` (broadly aligned with WAI-ARIA roles such as `Button`, `ListBox`, `GridCell`, `TextInput`, `Window`), semantic properties (`label`, `disabled`, `bounds`, live-region politeness), child `NodeId` lists, and supported `Action` bitsets.
- **Incremental `TreeUpdate` Protocol**: Producers emit `TreeUpdate { nodes: Vec<(NodeId, Node)>, tree: Option<Tree>, tree_id: TreeId, focus: NodeId }`.
  - Adding a child updates the parent node's `children` list with the new `NodeId`; removing a child omits it from the parent's `children` list.
  - Because each included `(NodeId, Node)` entry **replaces** that node's full property set (omitted properties are erased), producers must send complete node snapshots for dirty nodes while leaving unchanged nodes out of `nodes` to keep frame diffs small.
  - `tree_id` supports grafted sub-trees (notably fixed in `accesskit_consumer v0.39.3`, Dec 6, 2026, to keep subtree roots grafted on updates without `tree` metadata) ([AccessKit Releases](https://github.com/AccessKit/accesskit/releases)).
- **Bidirectional `ActionRequest` Loop**: Assistive technology (VoiceOver, NVDA, TalkBack, Voice Control) dispatches `ActionRequest { action: Action, target_tree: TreeId, target_node: NodeId, data: Option<ActionData> }` back to the application event loop (e.g., `Action::Click`, `Action::Focus`, `Action::SetValue`), decoupling input intent from raw pointer coordinates.

### 2.2 Platform Adapter Matrix (Late-2026 Ecosystem State)

As of the December 6, 2026 release wave ([AccessKit Releases](https://github.com/AccessKit/accesskit/releases); [`accesskit_consumer` on Lib.rs](https://lib.rs/crates/accesskit_consumer)), the workspace ships synchronized adapters atop `accesskit 0.25.2` and `accesskit_consumer 0.39.3`:

| Adapter Crate       | Release (Dec 2026)                  | Underlying Platform API                            | Key Threading / Runtime Detail                                                                                   |
| ------------------- | ----------------------------------- | -------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------- |
| `accesskit_winit`   | `0.34.3`                            | Cross-platform `winit` bridge                      | Coordinates lazy activation + window focus events across desktop/mobile                                          |
| `accesskit_windows` | `0.35.3`                            | Windows UI Automation (UIA)                        | Must handle off-thread/COM UIA property queries cleanly                                                          |
| `accesskit_macos`   | `0.27.3`                            | macOS NSAccessibility                              | Main-thread AppKit protocol bridge                                                                               |
| `accesskit_unix`    | `0.24.2`                            | Linux AT-SPI (`accesskit_atspi_common 0.21.2`)     | D-Bus IPC to Orca/AT-SPI registry                                                                                |
| `accesskit_android` | `0.10.0`                            | Android `AccessibilityNodeProvider` via `jni 0.22` | Breaking bump to `jni 0.22`; virtual view hierarchy over `SurfaceView`                                           |
| `accesskit_ios`     | `0.3.0`                             | iOS UIAccessibility / VoiceOver                    | Dec 2026 fixes: expose focusable container children (`#873`) & public `accessibilityHitTest:withEvent:` (`#888`) |
| Web / ARIA Bridge   | e.g., `egui_web_accesskit` (`0.37`) | HTML/ARIA DOM overlay on `wasm32`                  | Mirrors `TreeUpdate` diffs to DOM ops (`DomNodeSpec`, `DomOp`, `TreeBridge`)                                     |

### 2.3 Web Canvas ARIA Projection & Shadow DOM Mechanics

On the web, canvas UIs choose between three DOM projection strategies, each with sharp browser-spec constraints:

1. **Light-DOM Positioned Overlay (Recommended Default)**: Mirror interactive semantic nodes into a sibling container aligned to the `<canvas>` bounding rect using native HTML elements (`<button>`, `<input>`, `<ul>`/`<li>`) wherever semantics exist ([W3C Using ARIA — First Rule](https://www.w3.org/TR/using-aria/)), falling back to ARIA roles/states only for custom widgets. This avoids `<canvas>` fallback-content ambiguity ([WHATWG HTML #7490](https://github.com/whatwg/html/issues/7490)) where interactive elements like `<input type="text">` are restricted in spec prose, and ensures touch-explore hit-testing on mobile Safari/Chrome aligns with visual bounding boxes.
2. **Canvas Fallback Subtree**: Placing ARIA DOM nodes as children inside `<canvas>...</canvas>` (as `pdf.js` does for tagged PDFs) works for reading-order documents, but spec uncertainty around interactive controls and inconsistent mobile touch-explore bounding rects make it fragile for arcade/game UIs ([WHATWG HTML #7490](https://github.com/whatwg/html/issues/7490)).
3. **Shadow DOM Encapsulation (High Risk for ARIA IDREFs)**: Shadow roots scope element `id` attributes, breaking cross-boundary `aria-labelledby`, `aria-describedby`, and `aria-controls` IDREFs ([Nolan Lawson — Shadow DOM & ARIA](https://nolanlawson.com/2022/11/28/shadow-dom-and-accessibility-the-trouble-with-aria/)). While browser flat-tree accessibility alignment (`w3c/aria#2173` / `#2212`) and ARIA Element Reflection (`ariaLabelledByElements`) have improved, keeping the entire projected accessibility tree inside a **single** DOM root (or single shadow root) prevents broken cross-root references and Firefox/WebKit divergence ([w3c/aria#2173](https://github.com/w3c/aria/issues/2173)).

## 3. History & Evolution

- **2009–2015 (HTML5 `<canvas>` Fallback Debates)**: Early W3C HTML WG proposals (`AddedElementCanvas`, `HitRegions`) attempted to bind canvas paths to accessibility objects; `HitRegions` was eventually dropped from browsers, leaving real-world canvas apps (such as Google Sheets and Figma) to rely on hidden/overlaid DOM mirrors and ARIA live regions ([W3C HTML WG Wiki — AddedElementCanvas](https://www.w3.org/html/wg/wiki/AddedElementCanvas); [WHATWG HTML #7490](https://github.com/whatwg/html/issues/7490)).
- **2021–2024 (AccessKit Emergence)**: Created by Matt Campbell and contributors (`accesskit_consumer 0.3.0` in Dec 2021), AccessKit standardized a single Rust accessibility tree consumed by `egui`, `winit`, `bevy`, and `iced`, eliminating per-toolkit reimplementation of UIA, NSAccessibility, and AT-SPI.
- **2025–2026 (Mobile Parity & Web Bridges)**: AccessKit expanded first-class mobile adapters (`accesskit_android 0.10.0` with `jni 0.22`, `accesskit_ios 0.3.0` with VoiceOver hit-testing fixes) while ecosystem crates like `egui_web_accesskit` added drop-in `wasm32` DOM mirroring with **lazy activation** (deferring tree construction until a screen-reader user activates an invisible toggle button) ([AccessKit Releases](https://github.com/AccessKit/accesskit/releases); [`egui_web_accesskit`](https://docs.rs/egui-web-accesskit/latest/egui_web_accesskit/)).

## 4. Trade-Offs, Failure Modes & Performance

### 4.1 Failure Modes in 60 Hz Canvas & Arcade Apps

- **60 Hz Live-Region Flooding**: Pushing score ticks, timer increments, or physics coordinates to `aria-live="polite"` or `"assertive"` at 60 Hz chokes NVDA/VoiceOver speech queues. Live announcements must be **event-driven and debounced** (e.g., state transitions, turn changes, damage/win events, or explicit status-read hotkeys).
- **Stale Bounding Boxes & DPI Drift**: Canvas CSS scaling, `devicePixelRatio` changes, and mobile virtual-keyboard viewport shifts desynchronize AccessKit/DOM `bounds` from rendered pixels, breaking TalkBack/VoiceOver touch-explore. Bounds must be recomputed in logical CSS/window coordinates on resize and scroll.
- **Focus Loss on Dynamic Node Removal**: When a canvas menu closes or disables the focused button, screen readers drop focus to `<body>` or the window root unless focus recovery explicitly transfers focus to a valid sibling/parent node (the pattern implemented by `egui-focus-recovery` alongside `egui_web_accesskit`).
- **Hidden-Interactive Violation**: Applying `aria-hidden="true"` to an ancestor of a focusable button or setting `display: none` breaks keyboard and screen-reader reachability ([W3C Using ARIA — Fourth Rule](https://www.w3.org/TR/using-aria/)). Visually hidden canvas mirrors must use screen-reader-accessible positioning (`opacity: 0`, explicit `left/top/width/height`, `pointer-events: none` when canvas handles pointer input, or synchronized pointer forwarding).
- **Wasm Memory & Teardown Leaks**: Mirroring a full scene tree on every animation frame causes excessive JS/Wasm `web-sys` DOM mutations and GC churn. Diffing against the prior `TreeUpdate` and calling explicit teardown to break closure reference cycles (as documented in `egui_web_accesskit::WebAccessKitPlugin::teardown`) prevents leaks across app switches.

### 4.2 Performance & Lazy Activation Strategy

- **Zero-Cost Idle Path**: Following `accesskit_winit` and `egui_web_accesskit::new_lazy`, apps should avoid building full `TreeUpdate` payloads until an assistive technology queries the tree (desktop/mobile OS activation hook) or the user activates the web accessibility toggle/keyboard shortcut.
- **Dirty-Node Diffing**: Emit only mutated `(NodeId, Node)` pairs per state transition rather than rebuilding the full widget graph at 60 fps.

## 5. Cross-Platform, WebAssembly & Android Implications

- **Desktop (Windows/macOS/Linux)**: Single AccessKit producer feeds `accesskit_winit` -> UIA / NSAccessibility / AT-SPI without platform-specific `#[cfg]` widget code.
- **WebAssembly (`wasm32`)**: Because browsers do not expose a raw binary AccessKit API, `wasm32` hosts must project `TreeUpdate` diffs into a single-root HTML/ARIA DOM overlay synchronized with canvas coordinates and keyboard focus.
- **Android**: `accesskit_android 0.10.0` (targeting `jni 0.22`) bridges Rust trees to TalkBack via Android's `AccessibilityNodeProvider`; apps pairing this with R8 full mode must ensure JNI callback entry points in the Android host retain minimal `-keep` rules so R8 does not strip bridge methods.
- **Terminal / Line-Mode Parity**: The same semantic node graph (roles, labels, focusable actions, status announcements) maps directly to `platforms.line_mode = true` text/TUI narration, preventing divergence between graphical and text-mode accessibility.

## 6. Evidence Quality & Claim Separation

- **Verified Facts**:
  - `AccessKit/accesskit` defines `Node`, `Role`, `TreeUpdate`, and `ActionRequest` in `accesskit`, retains state in `accesskit_consumer` (`0.39.3`, Dec 6, 2026; 6.1M+ monthly downloads on Lib.rs), and ships platform adapters `accesskit_winit 0.34.3`, `accesskit_windows 0.35.3`, `accesskit_macos 0.27.3`, `accesskit_unix 0.24.2`, `accesskit_android 0.10.0` (`jni 0.22`), and `accesskit_ios 0.3.0` ([AccessKit ARCHITECTURE.md](https://github.com/AccessKit/accesskit/blob/main/ARCHITECTURE.md); [AccessKit Releases](https://github.com/AccessKit/accesskit/releases); [Lib.rs `accesskit_consumer`](https://lib.rs/crates/accesskit_consumer)).
  - W3C's Fourth Rule of ARIA prohibits `aria-hidden="true"` on focusable elements or their ancestors, and WHATWG HTML `#7490` confirms canvas fallback-DOM spec ambiguity for interactive controls ([W3C Using ARIA](https://www.w3.org/TR/using-aria/); [WHATWG HTML #7490](https://github.com/whatwg/html/issues/7490)).
  - Repository ground truth: `pkgs/id/apps/` contains **393** apps, **`378/393`** declare `platforms.line_mode = true`, and **`6/393`** (`canopy-courier`, `chip8`, `copper-current`, `echo-bats`, `loom-loop`, `sundial-sprint`) currently declare `[accessibility]` sections in `app.toml` validated by `pkgs/id/accessibility/` (`gate.py`, `fixtures.json`).
- **Vendor / Ecosystem Claims**:
  - `egui_web_accesskit` documents drop-in lazy-activated DOM mirroring and teardown without modifying `egui`/`eframe`; production latency and VoiceOver/TalkBack hit-testing fidelity across mobile browsers still require direct device QA.
- **Speculation / Open Validation Items**:
  - Deriving semantic `TreeUpdate` diffs automatically from ECS archetype state (`ecs-archetype-rollback`, queued Pass 2 discovery) without hand-annotated focus order is promising for HUD menus, but gameplay entities (sprites/tiles) still require curated semantic summarization so screen readers are not flooded with raw entity counts.

## 7. Concrete Relevance to `developing-today/code`

| Surface               | Concrete Engineering Action                                                                                                                                                                                                                                                                                                                                                                                                     |
| --------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **`id`**              | Maps directly to `#27725` (`id-render` portable kind mappings & AccessKit preview), `#28272`, `#28659`, and `#28667`. Standardize `id-render`'s semantic output on an AccessKit-compatible `TreeUpdate` schema so native `winit`/Android/iOS shells use AccessKit adapters directly while the web shell projects the identical diff stream into a single-root ARIA DOM overlay with lazy activation and debounced live regions. |
| **`Roc`**             | Keep Roc app logic pure and declarative: expose a compact semantic accessibility view alongside `doc/roc-arcade-program/games/TEMPLATE.md` UX/accessibility guidelines so the **378/393** apps with `platforms.line_mode = true` can progressively adopt `[accessibility]` blocks in `app.toml` (expanding beyond `canopy-courier`, `chip8`, `copper-current`, `echo-bats`, `loom-loop`, and `sundial-sprint`).                 |
| **`Launchpad`**       | Wire `pkgs/id/accessibility/` (`gate.py`, `fixtures.json`) into Launchpad CI to enforce zero `aria-hidden` focus traps, valid role/label mappings, live-region throttle budgets, and cross-shell semantic snapshot parity across desktop, web, and line-mode builds.                                                                                                                                                            |
| **`Super` & `Fleet`** | Reuse the same AccessKit/ARIA semantic fixture schema in `Super` web/desktop operator dashboards and `Fleet` telemetry/control views so keyboard navigation, focus recovery, and screen-reader announcements stay uniform across arcade apps and platform tools.                                                                                                                                                                |

## 8. Primary Citations

1. [AccessKit Repository — `AccessKit/accesskit`](https://github.com/AccessKit/accesskit)
2. [AccessKit Architecture — `ARCHITECTURE.md`](https://github.com/AccessKit/accesskit/blob/main/ARCHITECTURE.md)
3. [AccessKit Releases (`accesskit_winit v0.34.3`, `accesskit_consumer v0.39.3`, `accesskit_android v0.10.0`, `accesskit_ios v0.3.0`)](https://github.com/AccessKit/accesskit/releases)
4. [`accesskit_consumer` Crate Metadata — Lib.rs](https://lib.rs/crates/accesskit_consumer)
5. [`egui_web_accesskit` — Web ARIA DOM Bridge for `wasm32` (Docs.rs)](https://docs.rs/egui-web-accesskit/latest/egui_web_accesskit/)
6. [Using ARIA — W3C Note](https://www.w3.org/TR/using-aria/)
7. [Clarify how canvas fallback content relates to the accessibility tree — `whatwg/html#7490`](https://github.com/whatwg/html/issues/7490)
8. [Shadow DOM and accessibility: the trouble with ARIA — Nolan Lawson](https://nolanlawson.com/2022/11/28/shadow-dom-and-accessibility-the-trouble-with-aria/)
9. [Is the accessibility tree built on the DOM tree, or the flat tree? — `w3c/aria#2173`](https://github.com/w3c/aria/issues/2173)

## Change log

- r1 (2026-12-20): Starter draft created during Wave 5 recursive exploration Pass 1 (pending dedicated research run).
- r2 (2026-12-23): Updated stale 298-app count to `370` (`356/370` `platforms.line_mode = true`) and linked `pkgs/id/accessibility/` conformance gate and `[accessibility]` manifest declarations (`chip8`, `copper-current`, `loom-loop`).
- r3 (2026-12-28): Promoted starter draft to `r2` deep dive; added AccessKit `0.25.2`/`accesskit_consumer 0.39.3` architecture and Dec 2026 adapter matrix, web ARIA DOM projection vs. Shadow DOM trade-offs, 60 Hz failure modes and lazy-activation patterns, claim separation, primary citations, and `id`/`Roc`/`Launchpad`/`Super`/`Fleet` guidance.
- r4 (2026-12-28): Synced live `pkgs/id/apps/*/app.toml` counts to `382` apps, `367/382` declaring `platforms.line_mode = true`, and `6/382` declaring `[accessibility]` (`canopy-courier`, `chip8`, `copper-current`, `echo-bats`, `loom-loop`, `sundial-sprint`).
