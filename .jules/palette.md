## 2025-10-29 - Explicit ARIA Labels for Interactive Controls and Form Inputs

**Learning:** In server-rendered HTML templates (`templates.rs`) and dynamic TS panels (`search-panel.ts`), standalone inputs and buttons (such as search replace buttons, toggle checkboxes, and session inputs) frequently lack explicit `aria-label` attributes even when visually grouped.
**Action:** Always verify that every input element and icon/action button has an explicit `aria-label` or `aria-labelledby` attribute to ensure complete screen reader accessibility across both server templates and client DOM components.

## 2026-10-30 - Server-Rendered Template Action Buttons Missing ARIA Labels

**Learning:** Server-rendered HTML templates generating compact/action buttons (like `save`, `rename`, `copy`, or `clear`) often include visual text labels or `title` tooltips but lack explicit `aria-label` attributes. Screen reader users navigating by interactive controls or relying on accessible names need `aria-label` attributes to ensure consistent screen reader announcement across browser environments.
**Action:** When inspecting or adding buttons in Rust HTML templates (`pkgs/id/src/web/templates.rs`), ensure every icon-only or shortened textual action button explicitly defines an `aria-label` describing the action.

## 2026-10-10 - [Add ARIA labels to search panel]

**Learning:** The prosemirror search panel uses custom HTML injected directly into the DOM containing icon-only buttons for previous/next and close. These inputs lack programmatic names, and the search result match count doesn't announce to screen readers.
**Action:** When adding or auditing injected DOM elements for interactive features, ensure all inputs and icon buttons have `aria-label` attributes and dynamically changing text like match counts have `aria-live="polite"`.

## 2026-11-04 - [Go to Line rejection was silent]

**Learning:** In `pkgs/id/web`, editor dialogs are module singletons that are hidden rather than destroyed and reattached across editor recreation. Transient accessibility state (`aria-invalid`, error text) therefore survives into the next open unless it is reset in both open and close — and a rejected `Ctrl+G` value previously only re-selected the text, which reads as a broken shortcut.
**Action:** For these singleton dialogs, put the reason next to the input with `role="alert"` + `aria-describedby`, and reset it on open, on input and on close (`goto-line.ts`).

## 2026-11-24 - Static dashboards ship unlabeled inputs and silent async output

**Learning:** This repo's real UI surfaces are small static dashboards under
`pkgs/*/public/` (not a component framework). Their recurring pattern is
fetch-and-dump into a `<pre>`: inputs ship without `<label>` (placeholder-only
at best) and the async result regions are invisible to screen readers because
nothing announces the text change.
**Action:** On any `pkgs/*/public/` page, check every `<input>` for a
`<label for>`, and put `aria-live="polite"` on elements whose textContent is
set from fetch/WebSocket handlers. First instance fixed: lab-ops-hub.

## 2026-12-09 - Dialog errors used blocking browser alerts

**Learning:** `bedside-and-away` funnels every editor into one shared `dlg`,
but validation failures used native `alert` calls while destroying neither
the dialog nor the entered values. That interrupts keyboard and screen-reader
users, is not associated with the form, and reads as a system failure instead
of correctable input feedback.
**Action:** For shared dialogs, render the caught error inline with
`role="alert"`, move focus to it, and leave the form open so the user keeps
their draft. Throw from validators instead of calling `alert`; do this in the
dialog factory once rather than at each call site.

## 2027-01-01 - Dialog-internal async statuses need their own live region

**Learning:** This app has exactly one global live region, `#app` (`public/index.html:48`). Everything inside the shared editor modal (`#modal` / `#dialogform`) sits outside it, so status text an editor writes into a dialog (`evidence.js` picture-preview messages) reaches no screen reader — and because the handler rewrites the whole status container, it also destroys the static guidance that lived in it, so sighted users lose the format limits the moment they act.
**Action:** For every dialog that reports async progress, add a dedicated empty `role="status" aria-live="polite" aria-atomic="true"` element and keep static helper text in a sibling row, so help is neither announced on open nor wiped on the first update.

## 2027-01-02 - Rebuilt toolbars drop focus and keep stale protected text

**Learning:** `bedside-and-away`'s store toolbar was regenerated with one
`bar.innerHTML=…` on every render, so `Refresh`, `Hide for me`, the store
`select` and `Manage store` lost focus after every action, and the
`Working…`/`Connecting…` text never reached a screen reader. The same
rebuild also meant that after a 401 the bar kept the previous store
labels in its old options unless the entire markup was replaced.
**Action:** Build such a toolbar once (a `storeBarBuilt` flag, or a
stable skeleton) and patch values in place — textContent, a single
options string compared before assignment, `hidden` toggles. For async
and connection state, add a dedicated `role="status" aria-live="polite"
aria-atomic="true"` element inside the toolbar; the toolbar itself must
not be a live region. On session expiry, rebuild the skeleton so no
prior store names survive in the DOM.
