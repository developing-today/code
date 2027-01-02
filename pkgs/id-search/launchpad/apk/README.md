# APK shell (prototype notes + config)

Reuse `../web/` unchanged — `search-core.js` is platform-free by design.

- **Capacitor** (preferred if native plugins needed) or **TWA** (if the PWA is
  hosted and installability suffices). Config stub: `capacitor.config.json`.
- **Storage swap:** IndexedDB → SQLite FTS5 (`docs` table + FTS5 title/desc)
  for large catalogs; worker loads the hot slice into `LocalIndex` at boot.
- **Background sync swap:** Service-Worker Background Sync → WorkManager
  periodic job fetching `/api/catalog/delta`, applying upserts, notifying the
  WebView. Same cursor/ETag contract as web.
- **Entry points:** launcher shortcut + `launchpad://search?q=` deep link open
  with keyboard up; share-target intent feeds the query box.
- **Offline:** shell bundled in APK (no SW needed for shell), catalog delta
  cached in SQLite; pause/Enter server query identical to web.
