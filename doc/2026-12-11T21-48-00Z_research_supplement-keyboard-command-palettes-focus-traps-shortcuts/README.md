# Research Supplement: Command Palettes, Modal Focus Traps, and Keyboard Shortcuts (Track F: F43-F45)

Date: 2026-12-11
Parent tracking: developing-today/code#21513 (Refs #18437, #20785)
Track coverage: Track F (F43 command-palette UX, fuzzy scoring, and progressive action discovery, F44 native HTML dialog top-layer semantics, inert attribute, and accessible focus trapping/restoration, F45 cross-platform shortcut ergonomics across macOS/Linux/Windows and non-QWERTY layouts)
Status: Additive research supplement (original 2026-12-02 research track records remain untouched)

## 1. Scope and Questions

Power users rely on keyboard-first workflows (`Cmd+K` / `Ctrl+K` command palettes, quick document switchers, modal dialogs), yet browser web apps routinely ship broken focus traps, shortcuts that hijack browser tabs, and bindings that fail on international keyboard layouts:

1. How do high-craft command palettes rank fuzzy matches and combine recent items with global actions cleanly?
2. How do native `<dialog>.showModal()` and the HTML `inert` attribute replace fragile hand-rolled JS focus traps?
3. When should shortcut listeners match `KeyboardEvent.key` vs. `KeyboardEvent.code`, and how should shortcuts avoid colliding with text inputs and browser-reserved keys?

## 2. Primary Source Findings

### 2.1 Command Palette Architecture and Fuzzy Ranking (F43)

Composable command menus such as `cmdk` combine an ARIA combobox input (`role="combobox"`, `aria-activedescendant`) with grouped, keyboard-navigable lists that filter synchronously on every keystroke (see [cmdk Repository](https://github.com/pacocoursey/cmdk)).

- **Ranking signals**: Prefer prefix matches and word-boundary matches (e.g., `ns` matching "New Section") over scattered substring matches, boosted slightly by recency (frecency) for recently opened documents while keeping deterministic tie-breaking so muscle memory stays reliable.
- **Progressive discovery**: Display each command's keyboard shortcut hint right-aligned inside the palette row so users learn direct shortcuts organically without reading a manual.

### 2.2 Native `<dialog>`, `inert`, and Focus Restoration (F44)

The W3C ARIA Modal Dialog pattern requires trapping `Tab` / `Shift+Tab` inside the active modal, closing on `Escape`, hiding background content from assistive tech, and restoring focus to the exact trigger element when closed (see [W3C WAI-ARIA Dialog (Modal) Pattern](https://www.w3.org/WAI/ARIA/apg/patterns/dialog-modal/)).

- **Native platform primitives**: Calling `dialog.showModal()` automatically promotes the dialog to the browser's top layer (above all `z-index` stacks), renders a `::backdrop`, handles `Escape`, and makes the rest of the page inert (see [MDN: HTML dialog Element](https://developer.mozilla.org/en-US/docs/Web/HTML/Element/dialog)).
- **Explicit `inert` for custom overlays**: When non-dialog drawers or split overlays must block background interaction, applying the standard HTML `inert` attribute removes background subtrees from tab order, pointer events, and the accessibility tree simultaneously (see [MDN: HTML inert Global Attribute](https://developer.mozilla.org/en-US/docs/Web/HTML/Global_attributes/inert)).

### 2.3 Cross-Platform and Non-QWERTY Shortcut Ergonomics (F45)

`KeyboardEvent.code` reports the physical key location (e.g., `KeyZ`, `BracketLeft`) independent of OS keyboard layout, whereas `KeyboardEvent.key` reports the logical character produced (see [MDN: KeyboardEvent.code](https://developer.mozilla.org/en-US/docs/Web/API/KeyboardEvent/code)).

- **When to use each**: Use `key` (case-normalized) for mnemonic letter shortcuts (`Cmd/Ctrl + K`, `Cmd/Ctrl + S`) so AZERTY/Dvorak/Colemak users press their actual `K` key; use `code` for positional controls (e.g., `WASD` spatial navigation or number-row `Digit1..9`).
- **Input and browser safety**: Suppress single-key shortcuts whenever focus is inside `<input>`, `<textarea>`, `[contenteditable]`, or during IME composition (`event.isComposing === true`), and never override critical browser shortcuts (`Cmd/Ctrl+W`, `Cmd/Ctrl+T`, `Cmd/Ctrl+L`, `Cmd/Ctrl+R`).

## 3. Design Implications for ID

| Interaction Pattern    | Recommended Default for ID                                             | Guardrail                                                                    |
| :--------------------- | :--------------------------------------------------------------------- | :--------------------------------------------------------------------------- |
| Global command palette | `Cmd+K` (macOS) / `Ctrl+K` (Windows/Linux) backed by native `<dialog>` | Always show direct shortcut hints and restore prior focus on close           |
| Modal / drawer focus   | Use `<dialog>.showModal()` or `inert` on background container          | Never rely on brittle `z-index: 9999` overlays without focus trapping        |
| Shortcut matching      | Match `event.key` for mnemonic commands; guard `event.isComposing`     | Ignore bare-key shortcuts inside text inputs and editable docs               |
| Browser coexistence    | Avoid hijacking tab/window/navigation browser shortcuts                | Provide an in-app `?` shortcut cheat sheet generated from one central keymap |

## 4. Open Questions and Follow-Up Hooks

- Should ID store all UI shortcuts in a single declarative keymap table that drives both runtime dispatch, command-palette hints, and the `?` help modal?
- Should ID support optional user-remappable shortcuts for power users who use Vim/Emacs browser extensions?

## 5. Primary Sources

1. [MDN: HTML `<dialog>` Element](https://developer.mozilla.org/en-US/docs/Web/HTML/Element/dialog)
2. [MDN: HTML `inert` Global Attribute](https://developer.mozilla.org/en-US/docs/Web/HTML/Global_attributes/inert)
3. [MDN: `KeyboardEvent.code` Reference](https://developer.mozilla.org/en-US/docs/Web/API/KeyboardEvent/code)
4. [W3C WAI-ARIA Dialog (Modal) Pattern](https://www.w3.org/WAI/ARIA/apg/patterns/dialog-modal/)
5. [cmdk Command Menu Repository](https://github.com/pacocoursey/cmdk)
   | Interaction Pattern | Recommended Default for ID | Guardrail |
   | :--- | :--- | :--- |
   | Global command palette | `Cmd+K` (macOS) / `Ctrl+K` (Windows/Linux) backed by native `<dialog>` | Always show direct shortcut hints and restore prior focus on close |
   | Modal / drawer focus | Use `<dialog>.showModal()` or `inert` on background container | Never rely on brittle `z-index: 9999` overlays without focus trapping |
   | Shortcut matching | Match `event.key` for mnemonic commands; guard `event.isComposing` | Ignore bare-key shortcuts inside text inputs and editable docs |
   | Browser coexistence | Avoid hijacking tab/window/navigation browser shortcuts | Provide an in-app `?` shortcut cheat sheet generated from one central keymap |
