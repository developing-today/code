# Track F Supplement (F52-F54): Multi-Tab Coordination with Web Locks API, BroadcastChannel & SharedWorker

- **Status**: Additive research supplement (producer-complete, statically audited; awaiting review and merge)
- **Workstream**: `developing-today/code#21513` (parent `#18437`, epic `#20785`)
- **Track / Matrix Cells**: Track F (Web UI, Editor UX & Client Architecture) -- `F52`, `F53`, `F54`
- **Created**: 2026-12-12T02:59:00Z

## 1. Scope & Motivation

Users routinely open multiple ID documents in separate browser tabs against the same
origin. Without cross-tab coordination, each tab opens redundant WebSocket/sync
connections, races on IndexedDB migrations, or fails when acquiring exclusive OPFS
`FileSystemSyncAccessHandle` locks. Modern Baseline Web APIs provide clean primitives
for leader election, resource locking, and low-latency state fanout.

## 2. Multi-Tab Primitive Comparison (`F52`)

| Primitive                             | Core Capability                                                                                      | Thread / Context Support                                                   | Lifetime & Failure Semantics                                                                          |
| ------------------------------------- | ---------------------------------------------------------------------------------------------------- | -------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------- |
| **Web Locks API** (`navigator.locks`) | Origin-scoped `exclusive` and `shared` async locks, `ifAvailable`, `steal`, `AbortSignal`, `query()` | Window + Web Workers (HTTPS secure context; Baseline)                      | Automatically released when callback promise settles **or when the holding tab crashes/closes**       |
| **`BroadcastChannel`**                | Origin-scoped pub/sub messaging via structured clone (`postMessage`)                                 | Window + Web Workers (Baseline)                                            | Fire-and-forget fanout to all _other_ listeners on the same channel name; call `.close()` to allow GC |
| **`SharedWorker`**                    | Single shared worker script instance accessed by multiple tabs via `MessagePort`                     | Same-origin tabs/windows (broader mobile caveats on older Android WebView) | Stays alive while any open page holds a reference (plus optional brief grace window)                  |

Primary references:

- MDN Web Locks API: https://developer.mozilla.org/en-US/docs/Web/API/Web_Locks_API
- MDN Broadcast Channel API: https://developer.mozilla.org/en-US/docs/Web/API/Broadcast_Channel_API
- MDN `BroadcastChannel` interface: https://developer.mozilla.org/en-US/docs/Web/API/BroadcastChannel
- MDN `SharedWorker` interface: https://developer.mozilla.org/en-US/docs/Web/API/SharedWorker

## 3. Crash-Safe Leader Election with Web Locks (`F53`)

Using `navigator.locks.request("id-sync-leader", async () => new Promise(() => {}))`
gives instant, crash-safe leader election with zero heartbeat timers:

- Only one tab holds the exclusive `"id-sync-leader"` lock at any time; follower tabs
  wait in the browser's FIFO lock queue.
- If the leader tab closes or crashes, the browser immediately releases the lock and
  promotes the next queued tab with zero stale-lease delay.
- Pair with `ifAvailable: true` for non-blocking checks or `AbortSignal` for bounded
  wait timeouts, and never nest locks in inconsistent order to avoid deadlocks.

## 4. Recommended Multi-Tab Pattern for ID (`F54`)

1. **Leader-Coordinated Sync & Storage**: Elect one leader tab via **Web Locks** to
   own the active OPFS `SyncAccessHandle` and primary background sync loop, preventing
   lock contention across tabs.
2. **Instant UI Fanout**: Use **`BroadcastChannel`** to broadcast auth state changes,
   document rename/delete events, and local CRDT update notifications to all open
   tabs within milliseconds.
3. **Graceful `SharedWorker` Fallback**: Treat `SharedWorker` as an optional
   enhancement for connection pooling on desktop browsers, falling back cleanly to
   Web Locks + `BroadcastChannel` where `SharedWorker` is unavailable.
   | Primitive | Core Capability | Thread / Context Support | Lifetime & Failure Semantics |
   | --- | --- | --- | --- |
   | **Web Locks API** (`navigator.locks`) | Origin-scoped `exclusive` and `shared` async locks, `ifAvailable`, `steal`, `AbortSignal`, `query()` | Window + Web Workers (HTTPS secure context; Baseline) | Automatically released when callback promise settles **or when the holding tab crashes/closes** |
   | **`BroadcastChannel`** | Origin-scoped pub/sub messaging via structured clone (`postMessage`) | Window + Web Workers (Baseline) | Fire-and-forget fanout to all _other_ listeners on the same channel name; call `.close()` to allow GC |
   | **`SharedWorker`** | Single shared worker script instance accessed by multiple tabs via `MessagePort` | Same-origin tabs/windows (broader mobile caveats on older Android WebView) | Stays alive while any open page holds a reference (plus optional brief grace window) |
