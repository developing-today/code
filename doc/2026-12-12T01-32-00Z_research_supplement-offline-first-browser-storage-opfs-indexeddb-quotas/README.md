# Track F Supplement (F49-F51): Offline-First Client Storage, IndexedDB, OPFS & Browser Quotas

- **Status**: Additive research supplement (producer-complete, statically audited; awaiting review and merge)
- **Workstream**: `developing-today/code#21513` (parent `#18437`, epic `#20785`)
- **Track / Matrix Cells**: Track F (Web UI, Editor UX & Client Architecture) -- `F49`, `F50`, `F51`
- **Created**: 2026-12-12T01:32:00Z

## 1. Scope & Motivation

An offline-first ID web client must cache document snapshots, local CRDT update logs,
and binary media assets reliably across browser restarts and disconnected sessions.
Browser storage APIs differ sharply in throughput, concurrency, main-thread blocking,
and eviction durability. This supplement contrasts IndexedDB and the Origin Private
File System (OPFS) and details quota/eviction safeguards required to avoid silent
local data loss.

## 2. Browser Storage API Comparison (`F49`)

| API                                             | Data Model                                                                          | Concurrency & Threading                                              | Performance Profile                                                                        | Best Fit in ID Web Client                                           |
| ----------------------------------------------- | ----------------------------------------------------------------------------------- | -------------------------------------------------------------------- | ------------------------------------------------------------------------------------------ | ------------------------------------------------------------------- |
| **IndexedDB**                                   | Transactional object stores + B-tree secondary indexes                              | Async API available on main thread, Web Workers, and Service Workers | Good for structured records and moderate blobs; structured-clone overhead on large writes  | Document metadata cache, CRDT op-log queue, offline mutation outbox |
| **OPFS (Async `FileSystemWritableFileStream`)** | Origin-scoped virtual filesystem                                                    | Available on main thread and Workers                                 | Streams large files without loading full buffers into JS heap                              | Large media/attachment caching, binary export staging               |
| **OPFS (`FileSystemSyncAccessHandle`)**         | Synchronous, in-place random-access byte I/O (`read`, `write`, `flush`, `truncate`) | Dedicated Web Workers **only** (exclusive lock per open file)        | Near-native random-access I/O; ideal backing store for WASM engines (e.g., SQLite-in-WASM) | Local full-text search index or embedded WASM database              |

Primary references:

- MDN Origin Private File System (OPFS): https://developer.mozilla.org/en-US/docs/Web/API/File_System_API/Origin_private_file_system
- MDN `FileSystemSyncAccessHandle`: https://developer.mozilla.org/en-US/docs/Web/API/FileSystemSyncAccessHandle
- MDN IndexedDB API: https://developer.mozilla.org/en-US/docs/Web/API/IndexedDB_API
- MDN `StorageManager.persist()`: https://developer.mozilla.org/en-US/docs/Web/API/StorageManager/persist
- MDN Storage quotas and eviction criteria: https://developer.mozilla.org/en-US/docs/Web/API/Storage_API/Storage_quotas_and_eviction_criteria

## 3. Quotas, Eviction & Persistence Guarantees (`F50`)

By default, browser origins operate in **"best-effort"** storage mode: under disk
pressure, the browser may evict an entire origin's storage (IndexedDB, OPFS, and Cache
API together, atomically per origin) without warning.

- **Persistent Storage (`navigator.storage.persist()`)**: Requests that the browser
  exempt the origin from automatic LRU eviction. Browsers grant persistence based on
  user engagement heuristics, installed PWA status, or explicit permission prompts;
  clients must inspect the boolean return value and check `navigator.storage.persisted()`
  rather than assuming persistence was granted.
- **Quota Monitoring (`navigator.storage.estimate()`)**: Returns approximate `usage`
  and `quota` bytes for the origin. Clients should warn users when local usage crosses
  ~80% of quota and gracefully degrade cache prefetching before hitting `QuotaExceededError`.
- **Private/Incognito Mode**: Private browsing sessions enforce drastically tighter
  ephemeral quotas and clear all origin storage on session close; offline-first UIs
  must detect unsynced local edits and surface clear sync-status indicators.

## 4. Multi-Tab Coordination & Failure Recovery (`F51`)

Because users routinely open multiple ID tabs against the same origin:

1. **Exclusive OPFS Locks**: `createSyncAccessHandle()` acquires an exclusive lock on
   the underlying file; a second tab attempting to open the same file will fail unless
   access is coordinated through a single leader tab (via Web Locks API) or a
   `SharedWorker`.
2. **IndexedDB Version Upgrades**: Opening a new IndexedDB schema version triggers
   `onversionchange` in older open tabs; every tab must close its DB handle cleanly
   on `versionchange` and prompt/reload to prevent stalled upgrades.
3. **Sync-First Durability**: Treat browser storage (even when `persisted() === true`)
   as a durable **local cache and outbox**, never the sole archival copy; surface a
   visible pending-sync badge whenever local mutations have not yet been acknowledged
   by the ID node or peer swarm.
   | API | Data Model | Concurrency & Threading | Performance Profile | Best Fit in ID Web Client |
   | --- | --- | --- | --- | --- |
   | **IndexedDB** | Transactional object stores + B-tree secondary indexes | Async API available on main thread, Web Workers, and Service Workers | Good for structured records and moderate blobs; structured-clone overhead on large writes | Document metadata cache, CRDT op-log queue, offline mutation outbox |
   | **OPFS (Async `FileSystemWritableFileStream`)** | Origin-scoped virtual filesystem | Available on main thread and Workers | Streams large files without loading full buffers into JS heap | Large media/attachment caching, binary export staging |
   | **OPFS (`FileSystemSyncAccessHandle`)** | Synchronous, in-place random-access byte I/O (`read`, `write`, `flush`, `truncate`) | Dedicated Web Workers **only** (exclusive lock per open file) | Near-native random-access I/O; ideal backing store for WASM engines (e.g., SQLite-in-WASM) | Local full-text search index or embedded WASM database |
