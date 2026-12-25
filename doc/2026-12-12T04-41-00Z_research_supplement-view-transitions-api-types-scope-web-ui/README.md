# Track F Supplement (F58-F60): View Transitions API, Transition Types & Scoped Choreography in Web UI

- **Status**: Additive research supplement (producer-complete, statically audited; awaiting review and merge)
- **Workstream**: `developing-today/code#21513` (parent `#18437`, epic `#20785`)
- **Track / Matrix Cells**: Track F (Web UI, Editor UX & Client Architecture) -- `F58`, `F59`, `F60`
- **Created**: 2026-12-12T04:41:00Z

## 1. Scope & Motivation

Animating view switches in document editors (opening a document card into full editor
view, switching sidebar panels, or stepping forward/backward through revision history)
historically forced SPAs to keep both old and new DOM trees mounted simultaneously --
causing focus confusion, duplicated live-region announcements, and fragile manual
positioning. The **View Transition API** delegates snapshot capture, overlay layering,
and cross-fade/morph choreography to the browser for both SPAs and MPAs.

## 2. Core View Transition API Building Blocks (`F58`)

| Feature                                              | Scope                          | Role in UI Choreography                                                                                                                             |
| ---------------------------------------------------- | ------------------------------ | --------------------------------------------------------------------------------------------------------------------------------------------------- |
| **`Document.startViewTransition()`**                 | Same-document (SPA)            | Captures old-state snapshot, runs DOM update callback, and animates to the live new state via `::view-transition-old()` / `::view-transition-new()` |
| **`@view-transition` + `pagereveal` / `pageswap`**   | Cross-document (MPA)           | Opts multi-page navigations into smooth browser-managed transitions without requiring a full SPA router                                             |
| **`view-transition-name` & `view-transition-class`** | Per-element snapshots          | Extracts specific elements (e.g., document title or thumbnail) into independent animated groups                                                     |
| **`types` + `:active-view-transition-type()`**       | Directional / semantic styling | Applies different animations (e.g., `forwards` vs. `backwards` slide) based on transition type without toggling ad-hoc classes on `<html>`          |
| **`view-transition-scope`**                          | Subtree isolation              | Isolates `view-transition-name` discovery to a specific component subtree so independent widgets do not collide                                     |

Primary references:

- MDN View Transition API overview: https://developer.mozilla.org/en-US/docs/Web/API/View_Transition_API
- MDN CSS view transitions guide: https://developer.mozilla.org/en-US/docs/Web/CSS/Guides/View_transitions
- MDN `:active-view-transition-type()` CSS pseudo-class: https://developer.mozilla.org/en-US/docs/Web/CSS/Reference/Selectors/:active-view-transition-type

## 3. Accessibility, Fallbacks & Scoped Isolation (`F59`)

- **Respect `prefers-reduced-motion`**: Always gate slide/morph keyframes behind
  `@media (prefers-reduced-motion: no-preference)` or skip/shorten transitions when the
  user prefers reduced motion, preserving instant navigation responsiveness.
- **Clean Feature Detection**: Wrap `document.startViewTransition` in a small helper
  that invokes the DOM update callback directly when the API is unsupported, ensuring
  zero regressions on older browsers.
- **Keep Update Callbacks Fast**: Because the browser freezes rendering while awaiting
  the `startViewTransition` update callback, fetch remote data _before_ starting the
  transition so the callback only performs synchronous DOM/state swaps.

## 4. UI Rollout Recommendations for ID (`F60`)

1. **Use View Transition Types for Navigation Direction**: Pass `{ update, types: ["forwards"] }`
   or `["backwards"]` when stepping through document history or outline breadcrumbs,
   styling directional slides with `html:active-view-transition-type(...)`.
2. **Avoid Global Name Collisions**: Assign unique `view-transition-name` values only
   to currently transitioning elements (or isolate subtrees with `view-transition-scope`)
   so duplicate names never abort a transition.
3. **Never Block Urgent Edits**: Call `transition.skipTransition()` if the user starts
   typing or triggers another navigation while an animation is still running.
   | Feature | Scope | Role in UI Choreography |
   | --- | --- | --- |
   | **`Document.startViewTransition()`** | Same-document (SPA) | Captures old-state snapshot, runs DOM update callback, and animates to the live new state via `::view-transition-old()` / `::view-transition-new()` |
   | **`@view-transition` + `pagereveal` / `pageswap`** | Cross-document (MPA) | Opts multi-page navigations into smooth browser-managed transitions without requiring a full SPA router |
   | **`view-transition-name` & `view-transition-class`** | Per-element snapshots | Extracts specific elements (e.g., document title or thumbnail) into independent animated groups |
   | **`types` + `:active-view-transition-type()`** | Directional / semantic styling | Applies different animations (e.g., `forwards` vs. `backwards` slide) based on transition type without toggling ad-hoc classes on `<html>` |
   | **`view-transition-scope`** | Subtree isolation | Isolates `view-transition-name` discovery to a specific component subtree so independent widgets do not collide |
   the `startViewTransition` update callback, fetch remote data _before_ starting the
