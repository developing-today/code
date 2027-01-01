# High-level roadmap

For the December 2026 app and platform decisions, see [ID through 2031](../research/five-year-roadmap.md) and the [ordered pickup list](../research/ordered-pickup.md).

> **The whole-project view, ID slice — a dated snapshot.** This chapter carries ID's share of the merged priority list built by the Code Book programme (tracker [#13905](https://github.com/developing-today/code/issues/13905)): the items ID owns, in full, and one-line pointers to the items ID only touches. The census behind it was taken on **2026-11-23/24**; statuses are as of that census unless a later read is named (reconciled against the **2026-11-30T10:26Z** live GraphQL snapshot in [Current ID issue map](../research/current-issue-map.md)). The merged list itself lives in the [Code Book](https://developing-today.github.io/code/code/). Where this chapter and a living tracker disagree, the tracker is right and this chapter is stale.

This chapter does not replace [Roadmap, issue map and the design-record index](roadmap-and-issue-map.md). That chapter is the ID programme's own record: the phase spine, the epic and tracker map, and the full design-record index. This chapter is the cross-project ranking — where ID's items sit in the whole project's order, why they sit there, and what their timing record says. The two chapters cross-reference; neither duplicates the other. The [Current ID issue map](../research/current-issue-map.md) remains the living census of open ID issues.

The merged list is ordered across the whole project: execution substrate first (fleet), then the physical substrate (lab), then the data substrate (backups, ingest, storage placement), then search intelligence (Atlas and ID together), then the ID platform build-out, then the gateway, PM and fork surfaces, then the record itself. ID owns items 15–23 — the consumer-facing graph apps and the whole ID platform tier. Item numbers below are the merged list's numbers, kept so a reader can move between books and the Code Book without renumbering.

Types used below: a _capability set_ is a capability set to reach; a _problem_ is a problem to solve; a _milestone_ is a milestone; a _shift goal_ is a goal that marks a shift. Status words are the census's: done, in flight, designed, not started — each with its evidence.

## Item 15 — ID apps on one graph: URIs, transclusion, typed links, graph display

- **Type:** capability set.
- **Description:** The ID graph programme: apps (notes, boards, worlds) sharing one graph with stable URIs, transclusion, typed links, sneakernet bundles and a graph display — the consumer-facing payoff of the ID platform epics.
- **Status (census 2026-11-23/24; reconciled 2026-11-30T10:26Z):** designed, and partially in flight. Boards and feeds implementation landed in slices (for example #10237's code via PR #12932) and the chain sat open on stale labels with its close flag-held at census; all three chain issues have since closed as completed (2026-11-23). By 2026-11-30, #2056 (`COMPLETED` 2026-11-26) and #9129 have also closed; the unifying epic #13880 (`priority/high`, prose-gated on #14037) and core graph app #14037 remain open.
- **Most related:** [#13880 — epic (id-apps): ID apps on one graph](https://github.com/developing-today/code/issues/13880) (open; created 2026-11-24T00:09:40Z — the newest programme issue in the census) · [#2056 — epic: ID platform expansion](https://github.com/developing-today/code/issues/2056) · [#9129 — versioning design](https://github.com/developing-today/code/issues/9129) and the blocked boards/feeds chain [#10237](https://github.com/developing-today/code/issues/10237) → [#10252](https://github.com/developing-today/code/issues/10252) → [#10269](https://github.com/developing-today/code/issues/10269) · [#5525 — boards v1](https://github.com/developing-today/code/issues/5525) · [#3790 — sticky-notes first app](https://github.com/developing-today/code/issues/3790).
- **Timing:** #13880 was filed 2026-11-24T00:09Z — it entered the merged list during the census itself. The boards chain #10237 → #10252 → #10269: implementation landed but the close was flag-held at census — a recorded stall, the reason being stale labels plus a held oracle re-run, not missing code. The stall has since cleared: all three issues closed as completed on 2026-11-23.
- **Ordering rationale:** first ID-platform item because it is the user-visible surface the store, hosting and federation work below exists to serve — its requirements should steer them.

## Item 16 — ID store abstraction: one interface over redb, Turso, D1 and IndexedDB

- **Type:** capability set.
- **Description:** One store interface with pluggable backends and a shared conformance suite, so an ID object behaves identically on a local redb, a Turso or D1 hosted store, or a browser IndexedDB.
- **Status (census 2026-11-23; reconciled 2026-11-30T10:26Z):** in flight. Conformance fixtures landed; #9082 closed as completed (2026-11-23) with this book's research chapter recording "Adopt the IndexedDB request-batch profile", and parent #9110 has since closed (five open children — #10175, #10192, #10214, #10215, #10267 — remain natively parented to it). #10192 (`priority/high`) remains open blocking #10214 and #10267 (all 26 stale closed blockers on #10267 were pruned live).
- **Most related:** [#9082 — store abstraction design](https://github.com/developing-today/code/issues/9082) (closed, completed 2026-11-23) · [#9110 — extensibility architecture and conformance](https://github.com/developing-today/code/issues/9110) (closed; 5 open children) · [#10191 — shared conformance fixtures](https://github.com/developing-today/code/issues/10191) (closed, PR #13194) · [#10192 — lifecycle hooks and admission pipeline](https://github.com/developing-today/code/issues/10192) (open, priority/high; blocks #10214 and #10267) · [#5805 — Postgres-over-HTTP adapter design](https://github.com/developing-today/code/issues/5805) · [#5814 — adapter conformance harness](https://github.com/developing-today/code/issues/5814) · [#5681 — serverless storage choice](https://github.com/developing-today/code/issues/5681).
- **Timing:** the conformance fixtures #10191 closed via PR #13194 in the 2026-11-23 programme records. #9082's IndexedDB decision had no date in the census record; the issue has since closed as completed on 2026-11-23. A sibling, [#10215](https://github.com/developing-today/code/issues/10215) (the NATS adapter), is tier-contingent with a recorded review date of **2027-02-12** — the only far-future date in the census.
- **Ordering rationale:** every dynamic-hosting and offline item below is written against this interface; it is the ID tier's dependency root.

## Item 17 — Tunnels to spin up ID servers dynamically: hosted worlds and hosted editions

- **Type:** capability set. A seed item from Drew's list on #13905.
- **Description:** Spin up an ID server on demand — through a tunnel, against a local store, a Turso store, or Cloudflare R2/D1 — with the same behaviour hosted or local: host mode in the id binary, lifecycle as authority-frame actions, and the Cloudflare hosted edition (per-user Durable Objects, SSO-to-ID binding, the signed-object bridge, export/import).
- **Status (census 2026-11-23; reconciled 2026-11-30T10:26Z):** in flight. At census #10693–#10697 were blocked at the head; by 2026-11-30, #10693–#10696, #10698, #3818, #2852, and #3810 have all closed, leaving #10697 (P5 basement-cluster deployment pack, prose-gated on Lab #1086), #6276 (unblocked), the hosted-worlds v2–v4 chain (#6284 → #6285 → #6286), and #13744 → #13748 open. The Phase-14 principle of record stands: local-first always; peer-to-peer behaviour identical to hosted; the hosted instance is the public backstop, never a requirement.
- **Most related:** hosted-worlds v1 [#10693](https://github.com/developing-today/code/issues/10693)–[#10696](https://github.com/developing-today/code/issues/10696) & [#10698](https://github.com/developing-today/code/issues/10698) (all closed) → [#10697 — P5 basement deployment pack](https://github.com/developing-today/code/issues/10697) (open) · [#9078 — hosted editions epic](https://github.com/developing-today/code/issues/9078) (open, `pm-stack` cross-program) · [#2852](https://github.com/developing-today/code/issues/2852), [#3818](https://github.com/developing-today/code/issues/3818), [#3810](https://github.com/developing-today/code/issues/3810) (closed) · [#6276 — hosted worlds core topic](https://github.com/developing-today/code/issues/6276) (open, unblocked), [#6284](https://github.com/developing-today/code/issues/6284) → [#6285](https://github.com/developing-today/code/issues/6285) → [#6286](https://github.com/developing-today/code/issues/6286) (open), and [#13744](https://github.com/developing-today/code/issues/13744) → [#13748](https://github.com/developing-today/code/issues/13748) (open).
- **Timing:** the hosted-worlds queue tasks were recorded blocked until **2026-11-26** (programme records) — a dated gate, and now the chain's pacing fact. The export/import halves landed 2026-11-23. #10693's ownership was ruled and its task enqueued (21463) on 2026-11-23.
- **Ordering rationale:** this is the seed that turns ID from a binary into a platform; it depends on items 3, 6 and 16, and unlocks the real deployments of items 18–20.

## Item 18 — Discovery, registry and federation at scale

- **Type:** capability set.
- **Description:** Worlds are findable and joinable across servers: publish-to-pkarr announcements, a discovery resolver (invite link, pkarr, registries, in that order), a public registry endpoint, and federation with boundary gates, jurisdiction routing and delete propagation.
- **Status (census 2026-11-23; reconciled 2026-11-30T10:26Z):** in flight. The v1 discovery head slices #10705–#10709, gallery registry #8281, boundary enforcement #7787, and jurisdiction chain #3399–#3404 (plus #2285) have all closed since the Nov 23 census; #6277, #10712 (`priority/high`, unblocked, `status/triaged`), #5528, #3898 → #3899, #9935, and #2091 remain open.
- **Most related:** [#6277 — discovery, registry and federation core topic](https://github.com/developing-today/code/issues/6277) (open) · [#10706](https://github.com/developing-today/code/issues/10706)–[#10709](https://github.com/developing-today/code/issues/10709) (closed) · [#10712 — public registry endpoint v2](https://github.com/developing-today/code/issues/10712) (open, priority/high, unblocked) · [#8281](https://github.com/developing-today/code/issues/8281), [#7787](https://github.com/developing-today/code/issues/7787), and [#3399](https://github.com/developing-today/code/issues/3399)–[#3404](https://github.com/developing-today/code/issues/3404) (closed) · [#5528](https://github.com/developing-today/code/issues/5528), [#3898](https://github.com/developing-today/code/issues/3898) → [#3899](https://github.com/developing-today/code/issues/3899), [#9935](https://github.com/developing-today/code/issues/9935), and [#2091 — federated delete](https://github.com/developing-today/code/issues/2091) (open).
- **Timing:** no timing in the record; the #10706/#10708 upstream blocker is UNVERIFIED (a census gap carried forward honestly). The census's own recommendation stands: this item's first slice should be a blocker-identification read, not implementation.
- **Ordering rationale:** federation before scale (item 19): there is little value hardening a single-server world to 100× while joining across servers is still blocked.

## Item 19 — ID scale and performance hardening: measured limits at 10× and 100×

- **Type:** problem.
- **Description:** A generator and harness producing worlds at 10× and 100× current sizes, measuring join time, replay, frame cost and memory on laptop-class and server-class hosts, ending in a measured limits table — with Drew's performance doctrine (a multiplier is proven by benchmark, never asserted) as the bar.
- **Status (census 2026-11-23; reconciled 2026-11-30T10:26Z):** in flight. All five 1×/10× measurement slices #13083–#13087 are now closed (#13087 closed `COMPLETED` on 2026-11-26T13:38:20Z). Remaining open scale work comprises the native scale spine (#6281 → #6304 → #6305 → #6306 → #6307), #13088 (100× feasibility, prose-gated on #6304), and two hub-ceiling trackers opened during stress testing: #15056 (256 open-worlds cap blocking 10× harness runs) and #16266 (1,024 session cap blocking 100× harness runs), alongside the earlier 256-participant `WorldLimits` tension.
- **Most related:** [#6281](https://github.com/developing-today/code/issues/6281) → [#6304](https://github.com/developing-today/code/issues/6304) → [#6305](https://github.com/developing-today/code/issues/6305) → [#6306](https://github.com/developing-today/code/issues/6306) → [#6307](https://github.com/developing-today/code/issues/6307) (open scale spine) · [#13083](https://github.com/developing-today/code/issues/13083)–[#13087](https://github.com/developing-today/code/issues/13087) (all closed) · [#13088 — 100× feasibility](https://github.com/developing-today/code/issues/13088) (open) · [#15056 — hub open-worlds ceiling (256)](https://github.com/developing-today/code/issues/15056) (open, in progress) · [#16266 — hub session ceiling (1,024)](https://github.com/developing-today/code/issues/16266) (open) · [#5685 — DoS suite and benchmark programme](https://github.com/developing-today/code/issues/5685) (open).
- **Timing:** #13083 and #13085 closed with measurements in the 2026-11-23 programme window; at census #13084 was flag-held (no date — it needed Drew's item-specific approval), and the hold was subsequently released, the issue closing via PR #13424 on 2026-11-23; #13086 also closed as completed on 2026-11-23. #13087 and #13088 inherit the chain with no independent dates.
- **Ordering rationale:** measurement before optimisation, and before currency and federation load arrives; ranked below federation because its harness already exists and can run in parallel.

## Item 20 — Production currencies v1, then the scaling path

- **Type:** milestone.
- **Description:** Ship production currencies v1 (graph-to-ledger reconciliation, the grant service, RateAuthorisation), then the designed scaling path: Redis, then multi-Turso, then TigerBeetle.
- **Status (census 2026-11-23):** in flight, the v1 remainder parked. The v1 line is the successor of the closed graph-native fold (#5522); scaling is design only, sequenced behind v1 by standing triage verdicts.
- **Most related:** [#10070 — production currencies v1 remainder](https://github.com/developing-today/code/issues/10070) (already tasked — task 21343 parked) · [#2320 — graph-to-ledger reconciliation](https://github.com/developing-today/code/issues/2320) · [#2290 — RateAuthorisation](https://github.com/developing-today/code/issues/2290) · [#2294 — grant service](https://github.com/developing-today/code/issues/2294) · [#2292 — TigerBeetle provisioning](https://github.com/developing-today/code/issues/2292) · [#5676 — currency scaling design](https://github.com/developing-today/code/issues/5676).
- **Timing:** #10070's task 21343 was parked at census; no date is in the record. The scaling path (#5676) is explicitly sequenced behind v1 by triage verdicts — a recorded reprioritisation: v1 first.
- **Ordering rationale:** money-shaped correctness outranks breadth: v1 is close and parked, so finishing it is cheap; the scaling path correctly waits for v1's measured load.

## Item 21 — IndexedDB local caching in web apps

- **Type:** capability set. A seed item from Drew's list on #13905.
- **Description:** Browser ID clients cache and work against a local IndexedDB store behind the same store interface (item 16), with conformance proven in a real browser engine.
- **Status (census 2026-11-23; reconciled 2026-11-30T10:26Z):** prototype done; #9082 closed as completed on 2026-11-23 (see item 16) and #6377 (decouple Web UI from core) has also closed. What remains is production wiring; #6381 remains open (`status/parked`, `queue/parked`, no open native blocker). The verified prototype verdict: per-batch whole-database atomic scope, quota of about 10.7 GB, `persisted: false` (headless Chromium conformance suite, `pkgs/id/browser/`).
- **Most related:** [#10213 — IndexedDB adapter prototype](https://github.com/developing-today/code/issues/10213) (closed, PR #13219) · [#9082 — store abstraction: the adopt/defer/reject act](https://github.com/developing-today/code/issues/9082) (closed, completed 2026-11-23) · [#10191 — conformance fixtures](https://github.com/developing-today/code/issues/10191) (closed) · [#6377 — decouple the Web UI from core](https://github.com/developing-today/code/issues/6377) (closed) · [#6381 — AI file management](https://github.com/developing-today/code/issues/6381) (open, parked).
- **Timing:** #10213 closed via PR #13219 after both its blockers (#10160, #10191) closed — all in the 2026-11-23 window. The adoption decision had no date in the census record; #9082 closed as completed on 2026-11-23.
- **Ordering rationale:** the prototype de-risked the seed; what remains is one decision (#9082) plus production wiring — small, and it is the prerequisite half of the offline seed (item 23).

## Item 22 — Dynamic Android platform: many apps, push, touch, GPS, driver scope

- **Type:** shift goal. A seed item from Drew's list on #13905.
- **Description:** One dynamic Android platform hosting many ID apps, with push notifications, touchscreen, GPS and driver scope exposed to the hosted apps — and the same shape for the Bevy/native shell and the web app: one shell contract, many surfaces.
- **Status (census 2026-11-23; reconciled 2026-11-30T10:26Z):** in flight. Android v1 slice 1 landed; by 2026-11-30, #12657, #10930, #10931, #12817, and #12818 (PR #15798, unblocking #12821) have closed, while #1831, #7938, #6279, #6297 → #6298 → #6299, #12819, #12821, #1071, #1072, and #15022 remain open. The Bevy shell exists as the native reference shell speaking the same contract ([`pkgs/id/contract/shell-contract.v1.json`](../../contract/shell-contract.v1.json)).
- **Most related:** [#1831 — Android app input interface and proof of concept](https://github.com/developing-today/code/issues/1831) (open; blocks #795 and #1826) · [#7938 — native Android client v1](https://github.com/developing-today/code/issues/7938) (open, in progress) · [#6297](https://github.com/developing-today/code/issues/6297) → [#6298](https://github.com/developing-today/code/issues/6298) → [#6299](https://github.com/developing-today/code/issues/6299) (open; shells core topic #6279) · [#12818](https://github.com/developing-today/code/issues/12818) (closed, PR #15798, 2026-11-30), [#12819](https://github.com/developing-today/code/issues/12819) & [#12821](https://github.com/developing-today/code/issues/12821) (open) · [#10930](https://github.com/developing-today/code/issues/10930), [#10931](https://github.com/developing-today/code/issues/10931), [#12817](https://github.com/developing-today/code/issues/12817), [#12657](https://github.com/developing-today/code/issues/12657) (closed) · [#1071](https://github.com/developing-today/code/issues/1071), [#1072](https://github.com/developing-today/code/issues/1072), and [#15022](https://github.com/developing-today/code/issues/15022) (open).
- **Timing:** #7938 slice 1 landed (PR #13445) in the 2026-11-23 window; #1831 was enqueued 2026-11-23 (task 21480, priority 70); #5781's Bevy design was adopted 2026-11-23 — a recorded decision, ending its design phase. No platform ship date is in the record.
- **Ordering rationale:** the shell programme is where ID becomes tangible on the devices Drew actually carries; it is ranked after the store and hosting items because every shell is a client of them — but its contract work (already landing) should not pause.

## Item 23 — Service-worker offline and local-first web apps

- **Type:** capability set. A seed item from Drew's list on #13905.
- **Description:** Web apps that keep working offline: a service-worker shell plus the IndexedDB cache (item 21), syncing when the network returns — the web expression of ID's local-first principle.
- **Status (updated 2026-12-12):** The initial slices [#13918](https://github.com/developing-today/code/issues/13918) and [#14774](https://github.com/developing-today/code/issues/14774) landed. The specific offline-drafts regression [#17070](https://github.com/developing-today/code/issues/17070) closed after [#17316](https://github.com/developing-today/code/pull/17316) fixed graceful shutdown and stale collaboration state after REST save.
- **Browser evidence:** [#23325](https://github.com/developing-today/code/pull/23325) passed both [Firefox offline cases](https://github.com/dezren39/fleet/actions/runs/48943450731/job/150533650769), including same-build cache cleanup. [#24170](https://github.com/developing-today/code/pull/24170) then passed the [real Firefox worker update](https://github.com/dezren39/fleet/actions/runs/48990473534/job/150683622407) using the production worker code with two distinct fixture manifests. The new controller served its cached asset and retained immutable bytes; the unavailable old page returned 503 instead of reappearing from obsolete cache.
- **Next:** [#22280](https://github.com/developing-today/code/issues/22280) remains open for upgrade between two shipped builds, IndexedDB reconnect, and broader browser coverage. Related foundations: [#9082](https://github.com/developing-today/code/issues/9082), [#10213](https://github.com/developing-today/code/issues/10213), and [#6377](https://github.com/developing-today/code/issues/6377) (closed); the Phase-14 local-first principle is recorded in [#6312](https://github.com/developing-today/code/issues/6312) and [#6304](https://github.com/developing-today/code/issues/6304).
- **Ordering rationale:** last in the ID tier by dependency (it composes items 16, 17 and 21), not by value — local-first is a stated principle, and this is its web proof.

## Census B2 updates (2026-11-30)

The merged list was re-censused live on 2026-11-30 (Census B2, Code Book).
This chapter's items changed as follows; the canonical record is the
merged list itself.

- **Item 15:** the parent expansion epic (#2056) closed 2026-11-26; the
  unifying epic (#13880) remains open.
- **Item 17:** the chain head landed — host mode (#10693) closed
  2026-11-25 and the hosted/local parity suite (#10698) closed
  2026-11-26. The basement-cluster deployment pack (#10697) remains,
  waiting on item 6, as does the core topic (#6276).
- **Item 18:** the head slices landed — publish-to-pkarr (#10706) and
  the discovery resolver (#10708) both closed 2026-11-25, discharging
  the census's unverified-blocker gap. The v2 design (#10712), delete
  propagation (#2091) and the core topic (#6277) remain open.
- **Item 19:** the first 10× stress run (#13087) closed 2026-11-26 —
  all five 1×/10× measurement slices are now closed; only the 100×
  feasibility run (#13088) remains open.
- **Item 20:** the reconciliation half of v1 closed (#2320, 2026-11-23),
  as did the RateAuthorisation design (#2290) and the scaling design
  (#5676); the v1 remainder (#10070) and the grant-service and
  TigerBeetle builds (#2294, #2292) remain open.
- **Item 22:** the notification capability (#10930), conformance
  packaging (#10931), second native target (#12817) and
  presentation-surfaces contract (#12657) slices closed; the Android v1
  build (#7938) and the shell v2 outline (#6297) remain open.
- **Item 23:** the owning issue (#13918) closed 2026-11-25 with its
  design and first slice landed — the item is started; production wiring
  remains, shared with item 21.

## Cross-links: items ID touches but does not own

One line each. The full treatment lives in the primary book's high-level roadmap chapter.

- **Item 3 — Transport and P2P auth** (fleet primary; ID's sync and relay ride the same decision): [Fleet book — High-level roadmap](https://developing-today.github.io/code/fleet/development/high-level-roadmap.html).
- **Item 9 — All repos and all ID objects into Atlas ingestion** (Atlas primary; ID objects are a source, the source side): [Atlas book — High-level roadmap](https://developing-today.github.io/code/atlas/design/high-level-roadmap.html).
- **Item 11 — Storage placement settled** (Atlas primary; the same placement question applies to hosted ID stores): [Atlas book — High-level roadmap](https://developing-today.github.io/code/atlas/design/high-level-roadmap.html).
- **Item 12 — Atlas and ID integration** (Atlas primary; the graph side and its projectors — #6062, #11182–#11186 — are treated in this book's detail): [Atlas book — High-level roadmap](https://developing-today.github.io/code/atlas/design/high-level-roadmap.html).
- **Item 13 — Rerank and recommender systems** (Atlas primary; ID consumes via item 12 and #9109 Part C): [Atlas book — High-level roadmap](https://developing-today.github.io/code/atlas/design/high-level-roadmap.html).
- **Item 24 — ESP32 hardware platform line** (lab primary; ID's hardware shell crate `id-hw-shell` and the shells programme, item 22, are the ID side): [Lab Book — High-level roadmap](https://developing-today.github.io/code/lab/roadmap/high-level-roadmap.html).
- **Item 25 — mcpx completion** (mcpx primary; ID's MCP bridge and code-mode interop are the ID side): [mcpx book — High-level roadmap](https://developing-today.github.io/code/program/high-level-roadmap.html).
- **Item 29 — Design-register burn-down** (PM primary; the ID design families are part of the register): the PM book is carried by its programme tracker [#13900](https://github.com/developing-today/code/issues/13900); the merged list lives in the [Code Book](https://developing-today.github.io/code/code/).
- **Item 30 — The books and Spaces themselves** (PM primary as programme coordination; this chapter is the ID book's section): programme tracker [#13905](https://github.com/developing-today/code/issues/13905) and the [Code Book](https://developing-today.github.io/code/code/).

## Host ABI & Platform Contract

Across the ID platform and shell roadmap items (Items 15–23), Roc guests execute against three living host ABI contracts:

- **Plaza ABI v1 (`roc-world`):** 16 `plaza_*` exports + linear `memory` (`plaza_abi_version() -> 1`, paired profile getters `plaza_compiler_dialect_version() -> 1` for `roc-v1` and `plaza_state_codec_version() -> 1` for `utf8-text-v1`) and 8 `roc_*` guest callbacks (`roc_init`, `roc_update`, `roc_view`, `roc_layout`, `roc_records`, `roc_wants`, `roc_snapshot`, `roc_restore`), verified in [`ABI.md`](../../examples/roc-world/ABI.md), [`host.zig`](../../examples/roc-world/host/src/host.zig), and [`sandbox.rs`](../../crates/id-worlds/src/sandbox.rs).
- **Web Wasm ABI v1 (`roc-web-wasm`):** 14 `web_*` exports (`12` required plus `2` optional diagnostic exports `web_error_ptr`/`web_error_len`) + linear `memory` (`web_abi_version() -> 1`) and the same 8 `roc_*` guest callbacks, verified in [`ABI.md`](../../examples/roc-web-wasm/ABI.md) and [`host.zig`](../../examples/roc-web-wasm/host/src/host.zig).
- **Native stdio (`roc-stdio`):** 3-callback native `x64musl` and `arm64musl` platform (`roc_init`, `roc_update`, `roc_view`) in [`platform.roc`](../../examples/roc-stdio/platform.roc), omitting `layout`, `records`, `wants`, `snapshot`, and `restore`.
- **Capability governance:** Runtime capability negotiation (`roc_wants`) is governed by [`WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md) and [`ABI.md#capability-protocol`](../../examples/roc-world/ABI.md#capability-protocol).
- **Scheduled CI & patch-series exchange:** [`doc/fleet-schedule-registry.md`](../../../../doc/fleet-schedule-registry.md) tracks scheduled checks including [`.github/workflows/id-check.yml`](../../../../.github/workflows/id-check.yml) (`41 8 * * *` UTC daily + `workflow_dispatch`, `5`–`60` min per-job timeouts) and [`.github/workflows/id-roc-game.yml`](../../../../.github/workflows/id-roc-game.yml) (`17 7 * * *` UTC daily + `workflow_dispatch`); patch bundles follow [`doc/living/patch-series-exchange.md`](../../../../doc/living/patch-series-exchange.md).
