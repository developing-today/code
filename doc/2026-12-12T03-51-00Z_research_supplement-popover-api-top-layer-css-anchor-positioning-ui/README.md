# Track F Supplement (F55-F57): Popover API, Browser Top Layer & CSS Anchor Positioning for Editor Overlays

- **Status**: Additive research supplement (producer-complete, statically audited; awaiting review and merge)
- **Workstream**: `developing-today/code#21513` (parent `#18437`, epic `#20785`)
- **Track / Matrix Cells**: Track F (Web UI, Editor UX & Client Architecture) -- `F55`, `F56`, `F57`
- **Created**: 2026-12-12T03:51:00Z

## 1. Scope & Motivation

Rich web editors rely heavily on floating UI: slash-command menus, link tooltips,
mention pickers, toast notifications, and confirmation modals. Historically, these
required DOM portals, escalating `z-index` wars, and JavaScript resize/scroll listeners
just to avoid `overflow: hidden` clipping. Native browser primitives -- the **Popover
API**, the **Top Layer**, and **CSS Anchor Positioning** -- move overlay stacking,
light-dismiss, focus management, and viewport collision fallbacks into the platform.

## 2. Native Overlay & Positioning Primitives (`F55`)

| Primitive                  | Modality & Stacking                                                | Core API / CSS Properties                                                                                       | Primary Editor Use Cases                                                                      |
| -------------------------- | ------------------------------------------------------------------ | --------------------------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------- |
| **Popover API**            | Always **non-modal**; rendered in browser **Top Layer** when shown | `popover`, `popovertarget`, `HTMLElement.showPopover()` / `togglePopover()`                                     | Action menus, slash-command pickers, non-blocking toasts, inline suggestions                  |
| **Modal `<dialog>`**       | **Modal** (rest of page inert) in **Top Layer** with `::backdrop`  | `HTMLDialogElement.showModal()` (or `<dialog popover>` for non-modal dialog semantics)                          | Destructive confirmations, settings dialogs, export wizards                                   |
| **CSS Anchor Positioning** | Declaratively tethers positioned element to an anchor element      | `anchor-name`, `position-anchor`, `anchor-scope`, `position-area`, `anchor()`, `anchor-size()`, `@position-try` | Caret/toolbar-tethered popovers, automatic flip/overflow fallback without JS layout thrashing |

Primary references:

- MDN Popover API: https://developer.mozilla.org/en-US/docs/Web/API/Popover_API
- MDN Top layer glossary: https://developer.mozilla.org/en-US/docs/Glossary/Top_layer
- MDN CSS anchor positioning overview: https://developer.mozilla.org/en-US/docs/Web/CSS/Guides/Anchor_positioning
- MDN Using CSS anchor positioning: https://developer.mozilla.org/en-US/docs/Web/CSS/Guides/Anchor_positioning/Using

## 3. Top Layer & Declarative Collision Handling (`F56`)

- **Escaping Stacking Context Traps**: Elements shown via `showPopover()` or
  `showModal()` render in the browser's viewport-spanning **Top Layer**, sitting above
  all document stacking contexts and `overflow: hidden` ancestors without reparenting
  DOM nodes or inventing `z-index: 99999`.
- **Scoped Anchors & Fallbacks**: Declare an anchor with a dashed ident
  (`anchor-name: --my-anchor`), bind a floating panel via `position-anchor: --my-anchor`,
  isolate repeated list items with `anchor-scope`, and let `position-try-fallbacks` /
  `@position-try` automatically flip the panel when it would overflow the viewport.
- **Built-In Accessibility Wiring**: Connecting a trigger button with `popovertarget`
  automatically handles keyboard focus behavior and declarative toggle semantics.

## 4. UI Architecture Guidelines for ID (`F57`)

1. **Use `popover` for Non-Modal Pickers & `<dialog>.showModal()` for Modals**: Keep
   the modality boundary explicit; use `<dialog popover>` only when dialog semantics
   are needed without blocking background editing.
2. **Adopt CSS Anchor Positioning Progressively**: Use `anchor-name`, `position-anchor`,
   and `anchor-size()` for toolbar/menu tethering, pairing with feature detection
   (`@supports (anchor-name: --a)`) and a lightweight JS fallback for older engines.
3. **Always Scope Repeated Anchors**: Inside virtualized lists or multi-card views,
   apply `anchor-scope` on item containers so identically named `--menu-anchor` idents
   never collide across sibling rows.
   | Primitive | Modality & Stacking | Core API / CSS Properties | Primary Editor Use Cases |
   | --- | --- | --- | --- |
   | **Popover API** | Always **non-modal**; rendered in browser **Top Layer** when shown | `popover`, `popovertarget`, `HTMLElement.showPopover()` / `togglePopover()` | Action menus, slash-command pickers, non-blocking toasts, inline suggestions |
   | **Modal `<dialog>`** | **Modal** (rest of page inert) in **Top Layer** with `::backdrop` | `HTMLDialogElement.showModal()` (or `<dialog popover>` for non-modal dialog semantics) | Destructive confirmations, settings dialogs, export wizards |
   | **CSS Anchor Positioning** | Declaratively tethers positioned element to an anchor element | `anchor-name`, `position-anchor`, `anchor-scope`, `position-area`, `anchor()`, `anchor-size()`, `@position-try` | Caret/toolbar-tethered popovers, automatic flip/overflow fallback without JS layout thrashing |
