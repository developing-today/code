# ID client and service readiness review

Reviewed December 12, 2026 (Central time). This is an engineering checkpoint across
`pkgs/id` and `pkgs/id-explorer`. The reference for catalog counts is
[9cc4a4128336](https://github.com/developing-today/code/tree/9cc4a4128336ed1b802ad36bab04392af216d57e/pkgs/id-explorer).
The linked runs identify the exact changes under test. Counts from different
revisions and suites overlap and must not be added together.

## What someone can do

| Journey | Finding and change | Verification boundary |
| --- | --- | --- |
| Browse and open an app | [#24559](https://github.com/developing-today/code/pull/24559) makes the catalog one tab stop. Use arrow keys or Home and End, then Tab. Enter in search focuses the selected action. The list labels browser examples, external sites and downloads. | Check both the carousel and desktop list. Changing an item must keep its visible name, action and opaque catalog ID together. |
| Work in Notebook | [Editor guide](../../pkgs/id-explorer/NOTEBOOK.md). Type expressions or notes, move cells, inspect calculation errors and download a file. The existing guest evaluates the draft. Only a successful round trip replaces the live model. Shared browser saves recheck the storage slot. | [Chromium, Firefox and WebKit](https://github.com/dezren39/fleet/actions/runs/49046878427) exercised two tabs, narrow layouts, invalid files and cold restore using the released module. This is a local expression evaluator. Import ignores rich outputs, attachments and unrelated metadata. |
| Browse a personal server | [#24558](https://github.com/developing-today/code/pull/24558) preserves file filters, pagination, theme selection and an established identity through transient failures. World paste waits for a joined session. | [Web build and client tests](https://github.com/dezren39/fleet/actions/runs/49046492424) passed 1,088 tests with nine skipped. The built client used fixture responses at 320, 375, 768 and 1,280 pixels. |
| Open a shared item on Android | [#24553](https://github.com/developing-today/code/pull/24553) includes the player’s shared module and styles, restricts navigation to packaged paths and accepts supported graph links. | [Both debug builds](https://github.com/developing-today-forks/fleet/actions/runs/49046851656) and 16 JVM tests passed with static player assets and with a catalog only. Android import and export support differs from mobile browser support. Verify actual offline playback on a physical phone. |
| Search and retrieve files | [#24555](https://github.com/developing-today/code/pull/24555) uses the running server’s metadata store. An empty count prints 0. A retrieval miss still fails. A peer error keeps its explanation. | Test an ephemeral server alongside a different disk store and confirm count-only calls never download files. |
| Rejoin a terminal world | [#24551](https://github.com/developing-today/code/pull/24551) limits queued frames and retained event history, follows room cursors and invalidates stale views after a replay gap. On small screens Tab switches panels. | [90 tests](https://github.com/dezren39/fleet/actions/runs/49045852116) passed for `id-tui-shell`, including live Iroh. The line-based CLI is a separate client. Test wide characters and resize during reconnect. |
| Preserve records on a failed write | [#24557](https://github.com/developing-today/code/pull/24557) gives the walk responder a bounded writer and durable acknowledgement. A persistence error ends serving. | [25 tests](https://github.com/dezren39/fleet/actions/runs/49045839879) passed, including forced persistence failure and restart. This adapter is a two-writer exercise. Manual callers naming the receiver type must switch from Tokio `UnboundedReceiver` to `Receiver`. That path remains asynchronous. A remote peer must retry after failure. |
| Visit a shared game | [#24552](https://github.com/developing-today/code/pull/24552) keeps the original dock addresses and adds independently routed docks. Existing clients can still use full reads. | [22 tests and browser journeys](https://github.com/dezren39/fleet/actions/runs/49046268996) include two disposable identities, guest, trading, replay, isolation, mobile layouts and offline games. |

## What the scale measurements establish

- The Drift Haven test admitted 4,096 synthetic identities across 64 docks of 64.
  It used the real route and transaction code against in-memory SQLite. A full
  sweep took 259 ms and produced 33,869,248 response-body bytes. An idle sweep
  with conditional requests took 68 ms and used zero dock SQL queries and
  zero body bytes. Headers and network traffic are additional. A write,
  changed energy, expiry or a different viewer can require a full response.
- Catalog refreshes previously aggregated all active visitors for every ping.
  The [4,096-account exercise](https://github.com/dezren39/fleet/actions/runs/49046878427)
  issued 12,288 SQL statements and zero aggregate queries for unchanged active
  leases. Initial visits, expired leases and shard moves still recompute peaks.
  Check-ins keep one row per distinct account and app. The 100,000-row lifetime
  ceiling remains in `src/catalog.mjs`. It can be reached by many apps with far
  fewer than 100,000 people.
- Both workloads ran **sequentially**. They exclude public sign-in, edge
  routing, network latency and persistence across real Durable Object restarts.
  A shared catalog and an individual hot dock can each saturate independently.

## Release and platform gaps

The reference manifest has 152 packaged entries, including two service routes
(Atlas Notes and Meeting Planner) and 150 WebAssembly entries. The guest
directory also includes platform examples and additional shortcuts. Count each entry only after its user task succeeds. The public [release comparison](https://github.com/dezren39/fleet/actions/runs/49046878427)
at the time of review observed release `f0850add5d8a` and 148 modules.
Aurora Reach and Sky Courier were absent from that module list. The comparison
used the candidate source list and a filtered expectation. It was separate
from compiling the release. Recheck the deployed revision whenever it changes.

1. **Confirm a release before claiming parity.** Compare the generated roster,
   built module directory and published catalog at the same SHA. Require a
   meaningful action, visible result and recovery where supported for each
   entry. Keep a release inventory of previews, browser apps, services and
   native-only routes. See [#24400](https://github.com/developing-today/code/issues/24400).
2. **Exercise device and identity boundaries.** Check Android and iOS keyboards,
   backgrounding, reconnect, sign-in return, draft ownership and thread links
   on real devices. Cover browser, native Android, terminal, direct Iroh and
   relay-only Iroh separately. Verify a denied or missing capability has an
   actionable fallback. See [#24370](https://github.com/developing-today/code/issues/24370).
3. **Measure concurrency in staging.** Exercise ramp-up, steady writes, a hot
   shard, a reconnect burst and cold starts. Include real session validation,
   p50/p95/p99 latency, timeouts, retries, queue depth, SQL operations and
   bytes per user. Verify conservation of traded goods, no lost acknowledged
   writes and no cross-identity results. The default Rust hub limits are
   1,024 sessions and 256 open worlds in `crates/id-worlds/src/world_hub.rs`.
   `world_net.rs` caps sessions per connection at 16. These limits differ from
   the Cloudflare game layout. Route across hubs before increasing them.
4. **Bound large remote searches and graph hosts.** The metadata implementation
   in `crates/id-sync/src/protocol.rs` collects and sorts matching rows. Keep
   legacy responses readable and add a versioned, cursor-based query with a
   byte budget below the 64 MiB client ceiling. Test ties, changes between
   pages and cancellation. The portable graph query host in
   `src/graph/federation/mod.rs` awaits one connection at a time with a
   125-second per-request deadline. A concurrent service needs bounded
   admission and a shared replay check before forwarding.
5. **Keep deployment boundaries explicit.** The hosted-worker configuration
   in `pkgs/id/hosted-worker` is local-only. Verify the session binding,
   tenancy, jurisdiction, refusal, revocation and restart paths before making
   an assertion about hosted accounts. Launchpad guest browsing and an
   isolated two-identity test do not cover those paths. See
   [#21827](https://github.com/developing-today/code/issues/21827).
