# Supplement — Semantic UI Lowering Across Native, Web, and Terminal Shells

- **Programme:** ID Research Fan-Out (`developing-today/code#18437`) — research-supplement workstream, tracked by `developing-today/code#21513` (under `developing-today/code#20785`)
- **Annotates:** Track D record, §1.3–1.4 & §6.1 — [`doc/2026-12-02T19-30-00Z_research_track-d-platforms-components-caps-ecs/README.md`](../2026-12-02T19-30-00Z_research_track-d-platforms-components-caps-ecs/README.md)
- **Cells covered:** `D22`–`D24` (batch `21513-b17`)
- **Date (UTC):** `2026-12-11`
- **Method & citation discipline:** Every external claim cites a live-verified primary specification or canonical reference URL (all URLs in §6 verified HTTP 200 on `2026-12-11`). Inference is marked as inference. Strictly additive: edits no frozen track record, changes no inventory status, closes nothing.

## 1. Why this supplement exists

Track D §1.3–1.4 inventories ID's 39 landed portable semantic component kinds and 12 proposed `semantic/2` additions, designed so a single pure Roc app (`Ui.roc`) lowers cleanly onto web browsers, native desktop shells, and terminal front-ends. This supplement grounds that multi-target lowering pipeline in five primary UI, accessibility, and terminal specifications.

## 2. Semantic roles & accessibility trees — WAI-ARIA 1.2, HTML5 & AccessKit (`D22`)

- **WAI-ARIA 1.2 (source S1):** Defines a rigorous taxonomy of **widget roles** (`button`, `checkbox`, `grid`, `tablist`, `dialog`, `tree`), **landmark roles** (`navigation`, `main`, `complementary`, `region`), **states/properties** (`aria-expanded`, `aria-selected`, `aria-disabled`, `aria-invalid`), and **live regions** (`polite`, `assertive`) for dynamic status announcements.
- **WHATWG HTML Sections & Landmarks (source S5):** Maps document outline structure (`<main>`, `<nav>`, `<aside>`, `<header>`, `<section>`, `<h1>`–`<h6>`) natively to browser accessibility trees without requiring JavaScript polyfills.
- **AccessKit (source S2):** Provides a Rust-native, cross-platform accessibility tree protocol that lowers one canonical `Node` / `TreeUpdate` representation directly onto Windows UI Automation, macOS NSAccessibility, Linux AT-SPI, and Android Accessibility.
- **Inference for ID:** Aligning `id-render`'s lowered semantic IR directly with WAI-ARIA 1.2 roles and states means a single lowering pass can emit native HTML landmarks for web shells AND `AccessKit` `TreeUpdate` diffs for native Rust shells (`id-native-shell`), keeping screen-reader and keyboard-navigation semantics consistent across targets.

## 3. Terminal layout & high-density graphics — Ratatui & Kitty Graphics Protocol (`D23`)

- **Ratatui Constraint-Based Layout (source S3):** Solves responsive terminal cell geometry via declarative `Constraint` lists (`Min`, `Max`, `Length`, `Percentage`, `Ratio`, `Fill`) over rectangular `Rect` splits, degrading gracefully across narrow (`80x24`) and wide terminal viewports without pixel coordinates.
- **Kitty Terminal Graphics Protocol (source S4):** Transmits indexed PNG/RGB/RGBA pixel buffers over escape sequences (`APC` `G...`), supporting image placement by cell grid coordinates, z-index layering, animation frames, and explicit query/response capability detection so a host knows immediately whether to send pixel sprites or fall back to Unicode/Braille/ASCII tiles.

## 4. Target lowering crosswalk (`D24`)

| Semantic IR Concept          | Web Shell Lowering                        | Native Shell Lowering                       | Terminal Shell Lowering                            | Source         |
| :--------------------------- | :---------------------------------------- | :------------------------------------------ | :------------------------------------------------- | :------------- |
| **Landmarks & headings**     | `<nav>`, `<main>`, `<h1>`–`<h6>`          | `AccessKit` landmark/heading roles          | Titled `Ratatui` panes & focus cycle               | S1, S2, S3, S5 |
| **Interactive controls**     | Native `<button>`, `<input>`, ARIA states | Custom widget + `AccessKit` action handlers | Keybind-indexed focusable widget + status hint     | S1, S2, S3     |
| **Live status / toasts**     | `aria-live="polite"` / `"assertive"`      | `AccessKit` live-region announcements       | Persistent footer banner / transient status line   | S1, S2         |
| **Canvas / sprite viewport** | `<canvas>` / WebGL + fallback alt text    | GPU surface + `AccessKit` label/bounds      | Kitty Graphics Protocol buffer or Unicode fallback | S2, S4         |

## 5. Primary sources (all live-verified HTTP 200 on `2026-12-11`)

- **S1:** W3C Recommendation — _Accessible Rich Internet Applications (WAI-ARIA) 1.2_: <https://www.w3.org/TR/wai-aria-1.2/>
- **S2:** AccessKit — _Cross-platform Accessibility Infrastructure for UI Toolkits_: <https://github.com/AccessKit/accesskit>
- **S3:** Ratatui Documentation — _Layout Concepts_: <https://ratatui.rs/concepts/layout/>
- **S4:** Kitty Documentation — _Terminal Graphics Protocol_: <https://sw.kovidgoyal.net/kitty/graphics-protocol/>
- **S5:** WHATWG HTML Living Standard — _Sections_: <https://html.spec.whatwg.org/multipage/sections.html>
  | Semantic IR Concept | Web Shell Lowering | Native Shell Lowering | Terminal Shell Lowering | Source |
  | :--- | :--- | :--- | :--- | :--- |
  | **Landmarks & headings** | `<nav>`, `<main>`, `<h1>`–`<h6>` | `AccessKit` landmark/heading roles | Titled `Ratatui` panes & focus cycle | S1, S2, S3, S5 |
  | **Interactive controls** | Native `<button>`, `<input>`, ARIA states | Custom widget + `AccessKit` action handlers | Keybind-indexed focusable widget + status hint | S1, S2, S3 |
  | **Live status / toasts** | `aria-live="polite"` / `"assertive"` | `AccessKit` live-region announcements | Persistent footer banner / transient status line | S1, S2 |
  | **Canvas / sprite viewport** | `<canvas>` / WebGL + fallback alt text | GPU surface + `AccessKit` label/bounds | Kitty Graphics Protocol buffer or Unicode fallback | S2, S4 |
- **S1:** W3C Recommendation — _Accessible Rich Internet Applications (WAI-ARIA) 1.2_: <https://www.w3.org/TR/wai-aria-1.2/>
- **S2:** AccessKit — _Cross-platform Accessibility Infrastructure for UI Toolkits_: <https://github.com/AccessKit/accesskit>
- **S3:** Ratatui Documentation — _Layout Concepts_: <https://ratatui.rs/concepts/layout/>
- **S4:** Kitty Documentation — _Terminal Graphics Protocol_: <https://sw.kovidgoyal.net/kitty/graphics-protocol/>
- **S5:** WHATWG HTML Living Standard — _Sections_: <https://html.spec.whatwg.org/multipage/sections.html>
