# #27740 · Keep games offline

## Evidence and decision

Current main before this change has a single Store worker for /try/ (store/store.mjs, store/sw.js). Its navigation cache can retain the player HTML, which carries the current account’s data-private-saves attribute (src/public.ts). A visit from Super can skip Store registration altogether. Opportunistically cached game modules therefore neither guarantee a complete offline launch nor provide an account-independent shell.

Use **Keep games offline** from any hosted Midway or classic game. The player requests an anonymous copy of the existing static ID-Midway collection. A build-time manifest binds the complete HTML to a SHA-256 digest and the game IDs shipped by portable.mjs. A failed download leaves any previous complete copy alone. **Remove offline games** deletes only id-player-midway-v1. This is a browser-wide copy of public code. Changing accounts never transfers a save into the collection. Reload the player online to remove or replace the collection. Clearing browser site data can also remove it, along with any other local data.

Only a failed network request for an exact /try/player/?app=ID navigation can return this collection. Ordinary HTTP status responses, including denials, keep their network result. API requests, peer links, challenge seeds, utilities and publisher packages do not use this path. Store stops caching Player, and retirement of Store shell v1 evicts potentially personalized player pages. Other apps' caches and saves stay intact.

The fallback uses an opaque sandbox, a pinned inline script hash and no network access. Offline rounds show an asterisk and are temporary. They cannot read or sync host saves or submit league scores. An online reload restores the normal account-aware host. This patch does not implement authenticated offline progress, audit uploads, online rooms, or cached launch paths for unrelated packages. Cached editions persist until removed, replaced or evicted by browser storage pressure. Automatic migration and per-game downloads remain open.

## Verification

From pkgs/id-explorer, run node --test test/cabinet-cache.test.mjs test/super-cache.test.mjs. The VM tests cover opt-in, credential omission, corrupted downloads, HTTP errors, network failure, isolation policy, exact routing, scoped removal and retirement. After build-starter.sh, run node player/cabinet-smoke.mjs. MIDWAY_STAGE may point at a directory containing try/. The loopback test runs real staged Switchback, downloads with a fake cookie present, opens an unvisited Bricks guest in a disconnected frame, requires a one-tick advance and inaccessible host storage, reconnects and removes only the collection. The fixture approximates the Super frame and adds a guest marker to the public player. It does not emulate the authenticated Worker or assert production availability.
