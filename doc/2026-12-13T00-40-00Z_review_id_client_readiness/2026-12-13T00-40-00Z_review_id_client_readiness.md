# ID client and service readiness review

Reviewed December 12, 2026 (Central time). This is an engineering checkpoint across
`pkgs/id` and `pkgs/id-explorer`. The reference for catalog counts is
[9cc4a4128336](https://github.com/developing-today/code/tree/9cc4a4128336ed1b802ad36bab04392af216d57e/pkgs/id-explorer).
The linked runs identify the exact changes under test. Counts from different
revisions and suites overlap and must not be added together.

## Release decision

Use the tested revisions for team trials. Keep the public service and
large shared worlds under separate acceptance criteria. A keyboard,
a touchscreen and a terminal all need a way to complete the same user
task, see the result and recover from interruption. Different layouts
and feature sets are expected. A visible control must lead to a working
action or explain the capability it needs.

## What someone can do

| Journey | Finding and change | Verification boundary |
| --- | --- | --- |
| Browse and open an app | [#24559](https://github.com/developing-today/code/pull/24559) makes the catalog one tab stop. Use arrow keys or Home and End, then Tab. Enter in search focuses the selected action. The platform menu can show browser apps, offline HTML files, examples, publisher sites or download-only packages separately. | [Store navigation](https://github.com/dezren39/fleet/actions/runs/49047889791) used a released launcher module and the candidate store at 320, 360, 768 and 1,200 pixels. It checked identity, keyboard focus, filters and horizontal overflow. |
| Work in Notebook | [Editor guide](../../pkgs/id-explorer/NOTEBOOK.md). Type expressions or notes, move cells, inspect calculation errors and download a file. The existing guest evaluates the draft. Only a successful round trip replaces the live model. Shared browser saves recheck the storage slot. | [Chromium, Firefox and WebKit](https://github.com/dezren39/fleet/actions/runs/49046878427) exercised two tabs, narrow layouts, invalid files and cold restore using the released module. This is a local expression evaluator. Import ignores rich outputs, attachments and unrelated metadata. |
| Browse a personal server | [#24558](https://github.com/developing-today/code/pull/24558) preserves file filters, pagination, theme selection and an established identity through transient failures. World paste waits for a joined session. | [Web build and client tests](https://github.com/dezren39/fleet/actions/runs/49046492424) passed 1,088 tests with nine skipped. The built client used fixtures at 320, 375, 768 and 1,280 pixels. [Chromium with a real server](https://github.com/dezren39/fleet/actions/runs/49046878896) created, found and reopened a long filename, checked the theme and navigated Back at 320 pixels with browser storage blocked. Optional sandbox execution was disabled. |
| Open a shared item on Android | [#24553](https://github.com/developing-today/code/pull/24553) includes the player’s shared module and styles, restricts navigation to packaged paths and accepts supported graph links. | [Both debug builds](https://github.com/developing-today-forks/fleet/actions/runs/49046851656) and 16 JVM tests passed with static player assets and with a catalog only. Android import and export support differs from mobile browser support. Verify actual offline playback on a physical phone. |
| Search and retrieve files | [#24555](https://github.com/developing-today/code/pull/24555) uses the running server’s metadata store. An empty count prints 0. A retrieval miss still fails. A peer error keeps its explanation. | [41 unit and 16 integration tests](https://github.com/dezren39/fleet/actions/runs/49046721960) passed in the minimal build, including an ephemeral server with a different disk store. [The same 16 integrations](https://github.com/dezren39/fleet/actions/runs/49046751133) passed with world state enabled. |
| Rejoin a terminal world | [#24551](https://github.com/developing-today/code/pull/24551) limits queued frames and retained event history, follows room cursors and invalidates stale views after a replay gap. On small screens Tab switches panels. | [90 tests](https://github.com/dezren39/fleet/actions/runs/49045852116) passed for `id-tui-shell`, including live Iroh. The line-based CLI is a separate client. Test wide characters and resize during reconnect. |
| Preserve records on a failed write | [#24557](https://github.com/developing-today/code/pull/24557) gives the walk responder a bounded writer and durable acknowledgement. A persistence error ends serving. | [25 tests](https://github.com/dezren39/fleet/actions/runs/49045839879) passed, including forced persistence failure and restart. This adapter is a two-writer exercise. Manual callers naming the receiver type must switch from Tokio `UnboundedReceiver` to `Receiver`. [Formatting](https://github.com/dezren39/fleet/actions/runs/49047598955) passed after the follow-up. That receiver path remains asynchronous. A remote peer must retry after failure. |
| Visit a shared game | [#24552](https://github.com/developing-today/code/pull/24552) keeps the original dock addresses and adds independently routed docks. Existing clients can still use full reads. | [22 tests and browser journeys](https://github.com/dezren39/fleet/actions/runs/49046268996) include two disposable identities, guest, trading, replay, isolation, mobile layouts and offline games. |

## Catalog and compatibility checks

A [clean source build](https://github.com/dezren39/fleet/actions/runs/49046681956)
at the reference SHA compiled and opened **150 Roc player entries** in
Chromium. The store suite checked launch metadata and three scenes per
game for 93 games at 360 and 1,200 pixels. The tests included a cold
restore after twelve districts, shared checkmate, a complete Reversi game,
a local multiplayer handoff, task list recovery, Markdown export, chat
and forum forms, and the portable game anthology. These interactions
sample the catalog. Launch checks alone do not establish usability.

[Cross-engine checks and screenshots](https://github.com/dezren39/fleet/actions/runs/49049402444)
tested Chromium, WebKit and Firefox against the source store and the
released launcher module. They cover keyboard focus, clearing filters,
label wrapping, carousel direction on rotation and horizontal overflow.
[#24580](https://github.com/developing-today/code/pull/24580) also keeps
an unavailable Python kernel out of the browser requirements. [Unit checks](https://github.com/dezren39/fleet/actions/runs/49047889791)
passed 223 cases with two skipped before guest staging. A separate
[Android and staged web build](https://github.com/dezren39/fleet/actions/runs/49047331026)
at `99ffb394d9df` then passed all 225 web tests with no skips. It compiled
and packaged all 150 modules, checked the shared policy and Notebook
imports, and ran the Android debug unit tests. The APK SHA-256 is
`a8314907dc1c9d8b7ee62143bbdb521ddf07df6d77c22f9508137f2f512936e5`.
A second [combined run](https://github.com/dezren39/fleet/actions/runs/49048095372)
at `e203d6d6432e` rebuilt the APK and repeated all 150 launches.
The APK uses a build-specific debug signature. Verified packaging does not
establish that a particular WebView supports every module.

## Native and compatibility coverage

These Linux runs used Rust 1.99.1 and locked dependencies. They exercise
specific builds and feature sets. A simulated adapter or importer does
not establish that a hosted service is available. The following counts
describe separate attempts. Do not add reruns to the original totals.

| Scope | Initial result | Follow-up |
| --- | --- | --- |
| [Client, capability catalog, grants, directory, groups, events, store, PostgREST adapter, currency registry and three importers](https://github.com/dezren39/fleet/actions/runs/49048452802) | 3,150 passed, 9 ignored and one stale conformance assertion. The test expected 58 providers after HTTP requests and WebSockets were added. | [#24600](https://github.com/developing-today/code/pull/24600) checks 60 unique names and all 11 unscoped providers. [The rerun](https://github.com/dezren39/fleet/actions/runs/49049776355) passed 817 tests with four ignored, then all 19 conformance cases with the probe enabled. A single formatting drift in the assertion was [corrected](https://github.com/dezren39/fleet/actions/runs/49050262732). |
| [Core, configuration, renderer, HTML, Gopher, Gemini, IRC, NATS contract, Android remote bridge and Bevy bridge](https://github.com/dezren39/fleet/actions/runs/49048956650) | 2,132 passed, 3 ignored and two namespace fixtures failed before exercising the profile check. The fixtures changed bytes without updating their signed lengths. | [#24602](https://github.com/developing-today/code/pull/24602) preserves both profile rejection assertions. All [26 binding, delegation and definition tests](https://github.com/dezren39/fleet/actions/runs/49049934635) passed with world support. |
| [Native shell](https://github.com/dezren39/fleet/actions/runs/49048956210) | The test command passed after providing the missing Linux graphics development libraries on the runner. | This verifies the Linux test environment. Check a real window with IME input, graphics hardware, suspend and reconnect separately. |

The ignored cases include pinned Roc fixtures, a live PostgREST database,
manual fan-out and long event or encryption runs, and external endpoint
discovery. Run these separately with their prerequisites. The NATS crate
checks an ordered-stream contract. A live JetStream client remains a
separate integration. The Android remote-drive bridge is distinct from
the Launchpad APK. Tests of the bridge cannot replace phone testing.

## What the scale measurements establish

- The Drift Haven test admitted 4,096 synthetic identities across 64 docks of 64.
  It used the real route and transaction code against in-memory SQLite. Before personal revisions a full
  sweep took 259 ms and produced 33,869,248 response-body bytes. An idle sweep
  with conditional requests took 68 ms and used zero dock SQL queries and
  zero body bytes. Headers and network traffic are additional. A write,
  changed energy, expiry or a different viewer can require a full response.
  With personal revisions the full sweep produced 34,090,432 body bytes in
  339 ms. The idle sweep still used no queries or body bytes and took 85 ms.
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

## Simultaneous users and write conflicts

The [first loopback test](https://github.com/dezren39/fleet/actions/runs/49047927354)
showed that one unrelated move could invalidate 31 people's independent
actions. [#24579](https://github.com/developing-today/code/pull/24579) adds
a private revision for a specific membership. A new client can submit
it when gathering. It changes when its owner's state changes, including
on incoming gifts and trades. The old dock-wide comparison remains for
trades, other shared actions and clients without the new field. Discarded
or repeated orders cannot spend a second time. The browser requests a
fresh view after a conflict and leaves the retry to the player.

The [rerun](https://github.com/dezren39/fleet/actions/runs/49048528928)
opened 2,048 real HTTP connections to the Haven route in a single Node 24
process. It placed 32 synthetic identities on each of 64 docks, each with
its own in-memory SQLite database. A barrier held the conditional reads
until all 2,048 sockets arrived. Across 12,288 requests there were no
unexpected failures. Latencies below include the local client and server.

| Operation (2,048 requests each) | p50 ms | p95 ms | p99 ms | Observed result |
| --- | ---: | ---: | ---: | --- |
| Join, 64 at a time | 16.20 | 33.77 | 60.35 | All admitted |
| Read full views | 344.24 | 366.46 | 369.12 | Correct viewer and roster, 9,672,128 body bytes |
| Refresh together, including barrier | 191.17 | 192.58 | 192.66 | All 304, zero body bytes and zero SQL |
| Gather with personal revision | 554.26 | 582.85 | 585.55 | 2,048 committed exactly once |
| Gather with legacy dock revision | 347.68 | 350.07 | 350.35 | 64 committed and 1,984 rejected as stale |
| Reconnect after dropping cached views | 331.97 | 455.96 | 466.69 | All 2,048 inventories and versions matched |

The new gathering path completed the burst in 628 ms, including the
cost of returning an updated view on every successful write. Shorter
legacy response times include mostly rejected work. Measure bytes and
queueing under sustained play before setting production targets.

To repeat the exercise, run `node test/haven-concurrency.mjs` in
`pkgs/id-explorer` through Fleet with Node 24 and a file descriptor
limit of at least 8,192. The test accepts no remote target. It excludes
public sign-in, TLS, the Cloudflare scheduler and physical storage. The
connections span independent docks. This result cannot predict capacity
in a single shared room.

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

## Change inventory

Each branch links to the exact source reviewed. The pull requests contain the merge history.

| Pull request | Branch | Head |
| --- | --- | --- |
| [#24551](https://github.com/developing-today/code/pull/24551) | `fix/id-qa-tui-fd04` | [`1e1987dced8f`](https://github.com/developing-today/code/commit/1e1987dced8fe68ca9e27041c7206029b67796d3) |
| [#24552](https://github.com/developing-today/code/pull/24552) | `fix/id-qa-worlds-fd04` | [`f45ff0e7240b`](https://github.com/developing-today/code/commit/f45ff0e7240b8c40a043c4ec183690a403e6c7f2) |
| [#24553](https://github.com/developing-today/code/pull/24553) | `fix/id-qa-android-fd04` | [`4875d1987cfe`](https://github.com/developing-today/code/commit/4875d1987cfee22cb3e959973bbadc0950e28996) |
| [#24555](https://github.com/developing-today/code/pull/24555) | `fix/id-qa-find-fd04` | [`0a4bfdb26020`](https://github.com/developing-today/code/commit/0a4bfdb26020b589951ef89c23ffe350225aae60) |
| [#24557](https://github.com/developing-today/code/pull/24557) | `fix/id-qa-walk-fd04` | [`7c9ce0ece95a`](https://github.com/developing-today/code/commit/7c9ce0ece95af14a5424a9bed71e2b44c3c83c12) |
| [#24558](https://github.com/developing-today/code/pull/24558) | `fix/id-qa-web-fd04` | [`3ab8af5abc05`](https://github.com/developing-today/code/commit/3ab8af5abc05847d54b4e0927c24ce1ac5245afd) |
| [#24559](https://github.com/developing-today/code/pull/24559) | `fix/id-qa-launch-fd04` | [`e203d6d6432e`](https://github.com/developing-today/code/commit/e203d6d6432eb4809c98447ad72b15972b2cf17d) |
| [#24571](https://github.com/developing-today/code/pull/24571) | `docs/id-qa-readiness-fd04` | [`cb4e3e41fe4f`](https://github.com/developing-today/code/commit/cb4e3e41fe4f2ae412a4cc2843df25445924cc49) |
| [#24574](https://github.com/developing-today/code/pull/24574) | `test/id-haven-sockets-fd04` | [`f5411f08436a`](https://github.com/developing-today/code/commit/f5411f08436a976730e3732d1f7b6240f37db535) |
| [#24579](https://github.com/developing-today/code/pull/24579) | `fix/id-haven-gather-fd04` | [`003b29bd956e`](https://github.com/developing-today/code/commit/003b29bd956ea1fa99e92d87e1394a47352e540f) |
| [#24580](https://github.com/developing-today/code/pull/24580) | `fix/id-qa-mobile-rail-fd04` | [`857bcbf4c4b7`](https://github.com/developing-today/code/commit/857bcbf4c4b7f3c646f91f7adf2b297696da2d05) |
| [#24600](https://github.com/developing-today/code/pull/24600) | `fix/id-qa-providers-fd04` | [`18917784b210`](https://github.com/developing-today/code/commit/18917784b21069185341245120ab58c860e8dd7f) |
| [#24602](https://github.com/developing-today/code/pull/24602) | `fix/id-qa-namespace-fd04` | [`56fb090decb9`](https://github.com/developing-today/code/commit/56fb090decb975b876eb8157114a74bec438cba8) |
