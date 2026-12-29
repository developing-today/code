# Live ID sessions on narrow and busy terminals

ID clients should stay usable as a world grows and a terminal changes size. The existing terminal shell always splits the viewport into three panels, clips long input at the right edge and displays a records cursor that the user cannot follow. A dropped stream can leave stale form answers and room data in a new session. The input queue and the event history drawn on each keystroke grow without limits.

## Approach

Keep the existing shell contract, module checks and frame builders. Switch to the focused panel on small displays, keep drafts intact, reserve room for the cursor and show context-specific key hints. Let a user move through room rows and request the next page with the host's opaque cursor. A refresh returns to page one. Keep a bounded recent event window in the interactive application and apply backpressure to the network reader. The standalone session fold and the host ledger remain available to callers that need the entire history.

A fresh snapshot replaces session-scoped state. If the first replayed event skips a sequence, discard old presentation state and request a fresh join with the same module policy. Retain the local draft, and never carry the old form token into the new history.

## Verified when

The recorded-session tests exercise a contiguous reconnect and a gap followed by an unresumed join and new snapshot. A second records page replaces the previous page. A long event stream retains the latest sequence and bounds the visible history. Ratatui's in-memory backend shows the focused panel after resizing, an intact Unicode draft suffix and an in-bounds cursor. The existing live loopback session tests must still pass.
