# Research Supplement: Accessibility Trees, Screen Readers, and Platform UI Automation (Track F: F34-F36)

Date: 2026-12-11
Parent tracking: developing-today/code#21513 (Refs #18437, #20785)
Track coverage: Track F (F34 AccessKit cross-platform Rust accessibility tree architecture, F35 WAI-ARIA 1.2 semantic roles, states, and live regions for custom UIs, F36 keyboard-first focus management and screen-reader testability)
Status: Additive research supplement (original 2026-12-02 research track records remain untouched)

## 1. Scope and Questions

Custom GPU-rendered UIs and canvas-based applications in Rust are completely invisible to screen readers, voice-control tools, and OS automation unless they publish a first-class semantic accessibility tree:

1. How does AccessKit bridge a single Rust semantic node tree to native OS accessibility APIs (Windows UIA, macOS NSAccessibility, Linux AT-SPI2, Android/Web)?
2. Which WAI-ARIA 1.2 roles, properties, and live-region patterns govern custom widgets, dialogs, and real-time collaborative updates?
3. What keyboard-navigation and focus-trap invariants must ID's UI layer enforce from day one rather than bolting on later?

## 2. Primary Source Findings

### 2.1 AccessKit Cross-Platform Architecture (F34)

AccessKit provides a platform-independent Rust data model (`Node`, `Role`, `TreeUpdate`, `ActionRequest`) with native adapters for Windows UI Automation, macOS NSAccessibility, Linux AT-SPI2, and Unix/winit toolkits (see [AccessKit Project](https://accesskit.dev/), [AccessKit/accesskit Repository](https://github.com/AccessKit/accesskit), and [accesskit Crate Documentation](https://docs.rs/accesskit/latest/accesskit/)).

- **Incremental tree updates**: Rather than rebuilding the entire OS accessibility tree on every frame, the UI layer pushes compact `TreeUpdate` diffs (changed node IDs, updated bounds, focus changes) only when semantic state or layout changes, and only after an assistive technology activates the adapter.
- **Bidirectional actions**: Assistive technologies send semantic `ActionRequest` events (click, focus, set text selection, scroll into view) back into the application's input loop, ensuring voice-control and switch-access users can drive every interactive control.

### 2.2 WAI-ARIA 1.2 Roles and Authoring Practices (F35)

WAI-ARIA 1.2 standardizes the vocabulary of roles (`button`, `dialog`, `treegrid`, `textbox`, `status`), states (`aria-expanded`, `aria-selected`, `aria-disabled`), and relationships (`aria-labelledby`, `aria-describedby`, `aria-controls`) that screen readers announce (see [W3C WAI-ARIA 1.2 Recommendation](https://www.w3.org/TR/wai-aria-1.2/) and [WAI-ARIA Authoring Practices Guide (APG)](https://www.w3.org/WAI/ARIA/apg/)).

- **Polite vs. assertive live regions**: Real-time collaborative events (peer joined, sync completed, validation error) should map to `polite` status announcements rather than `assertive` interruptions unless immediate user safety or data-loss confirmation is required.

### 2.3 Keyboard Focus and Testability Invariants (F36)

Accessible custom widgets follow predictable roving-tabindex patterns (arrow keys move within a toolbar, list, or tree; `Tab` moves between landmark regions; `Escape` dismisses popovers and restores focus to the trigger).

- **Accessibility tree as a testing oracle**: Because AccessKit's `TreeUpdate` is pure Rust data, headless unit tests can assert that every interactive widget has a non-empty accessible name, valid role, keyboard focusability, and deterministic focus restoration on modal close.

## 3. Comparative Summary

| Surface                 | Accessibility Mechanism                        | Update Strategy                     | Automation & Test Value            |
| ----------------------- | ---------------------------------------------- | ----------------------------------- | ---------------------------------- |
| Web / DOM UI            | Native HTML + WAI-ARIA 1.2                     | Browser DOM mutation                | Playwright / ARIA role locators    |
| Native GPU UI (Rust)    | AccessKit (`TreeUpdate` + `ActionRequest`)     | Lazy activation + incremental diffs | Pure-Rust semantic tree assertions |
| Infinite Canvas / Graph | Semantic list/tree projection + spatial bounds | Virtualized active-region nodes     | Keyboard landmark traversal        |

## 4. Design Takeaways for ID

1. **Co-design the semantic tree with the retained UI tree**: Require every interactive ID widget primitive to emit an AccessKit/ARIA node (role, accessible name, bounds, focusable state, and action handler) at construction time.
2. **Provide a structured tree/list projection for spatial canvases**: Infinite 2D canvases should expose a navigable logical outline (landmarks and grouped items) so keyboard and screen-reader users can inspect and edit nodes without pointer dragging.
3. **Assert accessibility invariants in headless CI**: Verify non-empty labels, valid focus order, and modal focus restoration directly against the AccessKit tree in unit tests.

## 5. References

1. [AccessKit: UI Accessibility Infrastructure](https://accesskit.dev/)
2. [AccessKit/accesskit GitHub Repository](https://github.com/AccessKit/accesskit)
3. [W3C WAI-ARIA 1.2 Recommendation](https://www.w3.org/TR/wai-aria-1.2/)
4. [W3C WAI-ARIA Authoring Practices Guide (APG)](https://www.w3.org/WAI/ARIA/apg/)
5. [accesskit Crate Documentation](https://docs.rs/accesskit/latest/accesskit/)
   | Surface | Accessibility Mechanism | Update Strategy | Automation & Test Value |
   | --- | --- | --- | --- |
   | Web / DOM UI | Native HTML + WAI-ARIA 1.2 | Browser DOM mutation | Playwright / ARIA role locators |
   | Native GPU UI (Rust) | AccessKit (`TreeUpdate` + `ActionRequest`) | Lazy activation + incremental diffs | Pure-Rust semantic tree assertions |
   | Infinite Canvas / Graph | Semantic list/tree projection + spatial bounds | Virtualized active-region nodes | Keyboard landmark traversal |
