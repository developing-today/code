# Research Supplement: Virtualized Lists, Scroll Anchoring, and Feed Accessibility (Track F: F40-F42)

Date: 2026-12-11
Parent tracking: developing-today/code#21513 (Refs #18437, #20785)
Track coverage: Track F (F40 DOM/canvas virtualized scrolling and variable-height item measurement, F41 CSS overflow-anchor scroll anchoring on live prepend/append streams, F42 keyboard focus management, content-visibility: auto, and ARIA feed accessibility pitfalls)
Status: Additive research supplement (original 2026-12-02 research track records remain untouched)

## 1. Scope and Questions

ID surfaces long activity streams, document lists, audit logs, and chat timelines that can contain tens of thousands of variable-height entries. Rendering every row into the DOM exhausts browser layout and memory budgets, yet naive virtualizers break scroll position, Find-in-Page (`Ctrl+F`), and screen-reader navigation:

1. How do variable-height virtualizers measure rows cleanly without triggering `ResizeObserver` layout thrashing or jumpy scrollbars?
2. How does CSS `overflow-anchor` preserve viewport stability when live messages or older history pages prepend above the visible fold?
3. When can CSS `content-visibility: auto` replace JS windowing, and what ARIA/focus contracts keep virtualized feeds accessible?

## 2. Primary Source Findings

### 2.1 Variable-Height Virtualization and `ResizeObserver` Discipline (F40)

Modern virtualizers (such as TanStack Virtual) keep only the visible viewport slice plus a small overscan buffer mounted in the DOM, positioning items via absolute `transform: translateY(...)` offsets computed from an estimated-height array refined by actual measurements (see [TanStack Virtual Documentation](https://tanstack.com/virtual/latest) and [MDN: ResizeObserver API](https://developer.mozilla.org/en-US/docs/Web/API/ResizeObserver)).

- **Scroll-jump trap**: Measuring an item above the current scroll offset and updating its height shifts every downstream item; virtualizers must compensate `scrollTop` by `newHeight - oldHeight` when scrolling upward so the visible content stays pinned.
- **Observer batching**: Observe item heights with a single shared `ResizeObserver` instance rather than one observer per row, and guard against sub-pixel feedback loops (`Math.abs(delta) < 0.5`) so layout never oscillates.

### 2.2 CSS `overflow-anchor` on Live Streams (F41)

CSS Scroll Anchoring (`overflow-anchor: auto`) instructs browsers to select a visible anchor node and automatically adjust scroll offset when content above it changes size or prepends (see [MDN: CSS overflow-anchor](https://developer.mozilla.org/en-US/docs/Web/CSS/overflow-anchor)).

- **Interaction with JS virtualizers**: Native `overflow-anchor` often fights manual `scrollTop` compensation in JS windowing libraries, causing double-jumps during upward scrolling. Disable `overflow-anchor: none` inside JS-virtualized scroll containers while keeping it enabled on non-virtualized chat/feed containers (with a bottom-pinned sentinel for auto-scroll-to-newest).

### 2.3 `content-visibility: auto` vs. Windowing and ARIA Feeds (F42)

For moderately large lists (hundreds to a few thousand rows), CSS `content-visibility: auto` paired with `contain-intrinsic-size` skips layout and paint for off-screen subtrees while keeping nodes in the DOM so browser Find-in-Page (`Ctrl+F`), native anchor links, and screen readers continue to work out of the box (see [MDN: CSS content-visibility](https://developer.mozilla.org/en-US/docs/Web/CSS/content-visibility)).

When true JS windowing is required (>5,000 rows), follow the W3C ARIA Feed pattern (`role="feed"`, `article` items with `aria-posinset` and `aria-setsize`, and `PageUp`/`PageDown` or roving `tabindex` keyboard navigation) so focus never drops to `document.body` when the focused row scrolls out of the overscan window (see [W3C WAI-ARIA Feed Pattern](https://www.w3.org/WAI/ARIA/apg/patterns/feed/)).

## 3. Design Implications for ID

| List Scale               | Recommended Approach in ID                                                        | Key Guardrail                                                                                |
| :----------------------- | :-------------------------------------------------------------------------------- | :------------------------------------------------------------------------------------------- |
| < 300 rows               | Plain semantic DOM + pagination or load-more                                      | Preserves native `Ctrl+F`, text selection, and zero JS complexity                            |
| 300 - 3,000 rows         | Semantic DOM with `content-visibility: auto` and `contain-intrinsic-size`         | Measure realistic average row height to avoid jumpy scrollbar thumb                          |
| > 3,000 rows             | JS virtualizer (`overflow-anchor: none`, shared `ResizeObserver`) + in-app search | Pin focused row in DOM even while scrolled off-screen; expose `aria-posinset`/`aria-setsize` |
| Live tailing logs / chat | Auto-follow bottom only when user is within threshold (e.g., 48px) of bottom      | Show a "Jump to latest" pill instead of yanking scroll position while reading history        |

## 4. Open Questions and Follow-Up Hooks

- Should ID's document and activity-log tables use a shared virtualized table primitive with built-in in-app search (`/` or `Ctrl+F` override when windowed)?
- What overscan count (e.g., 5 vs. 10 rows) balances fast trackpad fling smoothness against initial render cost on low-end mobile devices?

## 5. Primary Sources

1. [MDN: CSS overflow-anchor](https://developer.mozilla.org/en-US/docs/Web/CSS/overflow-anchor)
2. [MDN: CSS content-visibility](https://developer.mozilla.org/en-US/docs/Web/CSS/content-visibility)
3. [MDN: ResizeObserver API](https://developer.mozilla.org/en-US/docs/Web/API/ResizeObserver)
4. [TanStack Virtual Documentation](https://tanstack.com/virtual/latest)
5. [W3C WAI-ARIA Feed Pattern](https://www.w3.org/WAI/ARIA/apg/patterns/feed/)
   | List Scale | Recommended Approach in ID | Key Guardrail |
   | :--- | :--- | :--- |
   | < 300 rows | Plain semantic DOM + pagination or load-more | Preserves native `Ctrl+F`, text selection, and zero JS complexity |
   | 300 - 3,000 rows | Semantic DOM with `content-visibility: auto` and `contain-intrinsic-size` | Measure realistic average row height to avoid jumpy scrollbar thumb |
   | > 3,000 rows | JS virtualizer (`overflow-anchor: none`, shared `ResizeObserver`) + in-app search | Pin focused row in DOM even while scrolled off-screen; expose `aria-posinset`/`aria-setsize` |
   | Live tailing logs / chat | Auto-follow bottom only when user is within threshold (e.g., 48px) of bottom | Show a "Jump to latest" pill instead of yanking scroll position while reading history |
