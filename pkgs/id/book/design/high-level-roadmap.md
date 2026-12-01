# High-level roadmap

> **The whole-project view, ID slice — a dated snapshot.** This chapter carries ID's share of the merged priority list built by the Code Book programme (tracker [#13905](https://github.com/developing-today/code/issues/13905)): the items ID owns, in full, and one-line pointers to the items ID only touches. The census behind it was taken on **2026-11-23/24**; statuses are as of that census unless a later read is named. The merged list itself lives in the [Code Book](https://developing-today.github.io/code/code/). Where this chapter and a living tracker disagree, the tracker is right and this chapter is stale.

This chapter does not replace [Roadmap, issue map and the design-record index](roadmap-and-issue-map.md). That chapter is the ID programme's own record: the phase spine, the epic and tracker map, and the full design-record index. This chapter is the cross-project ranking — where ID's items sit in the whole project's order, why they sit there, and what their timing record says. The two chapters cross-reference; neither duplicates the other. The [Current ID issue map](../research/current-issue-map.md) remains the living census of open ID issues.

The merged list is ordered across the whole project: execution substrate first (fleet), then the physical substrate (lab), then the data substrate (backups, ingest, storage placement), then search intelligence (Atlas and ID together), then the ID platform build-out, then the gateway, PM and fork surfaces, then the record itself. ID owns items 15–23 — the consumer-facing graph apps and the whole ID platform tier. Item numbers below are the merged list's numbers, kept so a reader can move between books and the Code Book without renumbering.

Types used below: a _capability set_ is a capability set to reach; a _problem_ is a problem to solve; a _milestone_ is a milestone; a _shift goal_ is a goal that marks a shift. Status words are the census's: done, in flight, designed, not started — each with its evidence.

## Item 15 — ID apps on one graph: URIs, transclusion, typed links, graph display

- **Type:** capability set.
- **Description:** The ID graph programme: apps (notes, boards, worlds) sharing one graph with stable URIs, transclusion, typed links, sneakernet bundles and a graph display — the consumer-facing payoff of the ID platform epics.
- **Status (census 2026-11-23/24):** designed, and partially in flight. Boards and feeds implementation landed in slices (for example #10237's code via PR #12932) and the chain sat open on stale labels with its close flag-held at census; all three chain issues have since closed as completed (2026-11-23, re-verified before this chapter merged). The unifying epic #13880 was filed during the census window and remains open.
- **Most related:** [#13880 — epic (id-apps): ID apps on one graph](https://github.com/developing-today/code/issues/13880) (open; created 2026-11-24T00:09:40Z — the newest programme issue in the census) · [#2056 — epic: ID platform expansion](https://github.com/developing-today/code/issues/2056) · [#9129 — versioning design](https://github.com/developing-today/code/issues/9129) and the blocked boards/feeds chain [#10237](https://github.com/developing-today/code/issues/10237) → [#10252](https://github.com/developing-today/code/issues/10252) → [#10269](https://github.com/developing-today/code/issues/10269) · [#5525 — boards v1](https://github.com/developing-today/code/issues/5525) · [#3790 — sticky-notes first app](https://github.com/developing-today/code/issues/3790).
- **Timing:** #13880 was filed 2026-11-24T00:09Z — it entered the merged list during the census itself. The boards chain #10237 → #10252 → #10269: implementation landed but the close was flag-held at census — a recorded stall, the reason being stale labels plus a held oracle re-run, not missing code. The stall has since cleared: all three issues closed as completed on 2026-11-23.
- **Ordering rationale:** first ID-platform item because it is the user-visible surface the store, hosting and federation work below exists to serve — its requirements should steer them.

## Item 16 — ID store abstraction: one interface over redb, Turso, D1 and IndexedDB

- **Type:** capability set.
- **Description:** One store interface with pluggable backends and a shared conformance suite, so an ID object behaves identically on a local redb, a Turso or D1 hosted store, or a browser IndexedDB.
- **Status (census 2026-11-23):** in flight. Conformance fixtures landed; at census the chain's only remaining foundational step was #9082's adopt/defer/reject act on the IndexedDB profile (see item 21). #9082 has since closed as completed (2026-11-23, re-verified before this chapter merged); this book's own research chapter records the outcome under the title "Adopt the IndexedDB request-batch profile".
- **Most related:** [#9082 — store abstraction design](https://github.com/developing-today/code/issues/9082) (closed, completed 2026-11-23; open, priority/high at census) · [#9110 — extensibility architecture and conformance](https://github.com/developing-today/code/issues/9110) (open, priority/high) · [#10191 — shared conformance fixtures](https://github.com/developing-today/code/issues/10191) (closed, PR #13194) · [#10192 — lifecycle hooks and admission pipeline](https://github.com/developing-today/code/issues/10192) (open; first slice landed PR #13156) · [#5805 — Postgres-over-HTTP adapter design](https://github.com/developing-today/code/issues/5805) · [#5814 — adapter conformance harness](https://github.com/developing-today/code/issues/5814) · [#5681 — serverless storage choice](https://github.com/developing-today/code/issues/5681).
- **Timing:** the conformance fixtures #10191 closed via PR #13194 in the 2026-11-23 programme records. #9082's IndexedDB decision had no date in the census record; the issue has since closed as completed on 2026-11-23. A sibling, [#10215](https://github.com/developing-today/code/issues/10215) (the NATS adapter), is tier-contingent with a recorded review date of **2027-02-12** — the only far-future date in the census.
- **Ordering rationale:** every dynamic-hosting and offline item below is written against this interface; it is the ID tier's dependency root.

## Item 17 — Tunnels to spin up ID servers dynamically: hosted worlds and hosted editions

- **Type:** capability set. A seed item from Drew's list on #13905.
- **Description:** Spin up an ID server on demand — through a tunnel, against a local store, a Turso store, or Cloudflare R2/D1 — with the same behaviour hosted or local: host mode in the id binary, lifecycle as authority-frame actions, and the Cloudflare hosted edition (per-user Durable Objects, SSO-to-ID binding, the signed-object bridge, export/import).
- **Status (census 2026-11-23):** in flight, the chain blocked at the head. All of #10693–#10697 were verified open with `status/blocked` at census; #10693 was enqueued in the ID-100 list (task 21463) with its ownership ruled (the ID programme hosted-edition workstream, P1 in full). The Phase-14 principle of record: local-first always; peer-to-peer behaviour identical to hosted; the hosted instance is the public backstop, never a requirement.
- **Most related:** the hosted-worlds chain [#10693 — P1 host mode](https://github.com/developing-today/code/issues/10693) → [#10694 — P2 lifecycle](https://github.com/developing-today/code/issues/10694) → [#10695 — P3 restart and recovery](https://github.com/developing-today/code/issues/10695) → [#10696 — P4 operator CLI](https://github.com/developing-today/code/issues/10696) → [#10697 — P5 basement deployment pack](https://github.com/developing-today/code/issues/10697), plus [#10698 — P6 parity conformance](https://github.com/developing-today/code/issues/10698) · [#9078 — hosted editions epic](https://github.com/developing-today/code/issues/9078) · [#2852 — hosted provisioning and SSO binding](https://github.com/developing-today/code/issues/2852) · [#3818 — hosted bridge v1](https://github.com/developing-today/code/issues/3818) (remainder [#13036](https://github.com/developing-today/code/issues/13036) flag-held at census; closed as completed 2026-11-23) · [#3810 — export/import](https://github.com/developing-today/code/issues/3810) (both code halves landed 2026-11-23, PRs #13201 and #13212) · [#6276 — hosted worlds core topic](https://github.com/developing-today/code/issues/6276) and custody [#6284](https://github.com/developing-today/code/issues/6284).
- **Timing:** the hosted-worlds queue tasks were recorded blocked until **2026-11-26** (programme records) — a dated gate, and now the chain's pacing fact. The export/import halves landed 2026-11-23. #10693's ownership was ruled and its task enqueued (21463) on 2026-11-23.
- **Ordering rationale:** this is the seed that turns ID from a binary into a platform; it depends on items 3, 6 and 16, and unlocks the real deployments of items 18–20.

## Item 18 — Discovery, registry and federation at scale

- **Type:** capability set.
- **Description:** Worlds are findable and joinable across servers: publish-to-pkarr announcements, a discovery resolver (invite link, pkarr, registries, in that order), a public registry endpoint, and federation with boundary gates, jurisdiction routing and delete propagation.
- **Status (census 2026-11-23):** designed, head slices blocked. The specific upstream blocker for #10706 and #10708 was **UNVERIFIED** in the ID census (labels only) — recorded here as a gap, not guessed. This chapter states the caveat exactly as the census carries it; the blocker's identity is not asserted.
- **Most related:** [#6277 — discovery, registry and federation core topic](https://github.com/developing-today/code/issues/6277) · [#10706 — publish-to-pkarr](https://github.com/developing-today/code/issues/10706) (blocked) · [#10708 — discovery resolver](https://github.com/developing-today/code/issues/10708) (blocked) · [#10712 — public registry endpoint v2](https://github.com/developing-today/code/issues/10712) (blocked) · [#6289 — federation outline](https://github.com/developing-today/code/issues/6289) · [#8281 — gallery registry pkarr publication](https://github.com/developing-today/code/issues/8281) · [#7787 — boundary enforcement](https://github.com/developing-today/code/issues/7787) (part 2 landed PR #13204) · the jurisdiction chain [#3399](https://github.com/developing-today/code/issues/3399)–[#3404](https://github.com/developing-today/code/issues/3404) plus [#5528](https://github.com/developing-today/code/issues/5528) · [#2091 — federated delete](https://github.com/developing-today/code/issues/2091).
- **Timing:** no timing in the record; the #10706/#10708 upstream blocker is UNVERIFIED (a census gap carried forward honestly). The census's own recommendation stands: this item's first slice should be a blocker-identification read, not implementation.
- **Ordering rationale:** federation before scale (item 19): there is little value hardening a single-server world to 100× while joining across servers is still blocked.

## Item 19 — ID scale and performance hardening: measured limits at 10× and 100×

- **Type:** problem.
- **Description:** A generator and harness producing worlds at 10× and 100× current sizes, measuring join time, replay, frame cost and memory on laptop-class and server-class hosts, ending in a measured limits table — with Drew's performance doctrine (a multiplier is proven by benchmark, never asserted) as the bar.
- **Status (census 2026-11-23):** in flight. At census, two of five measurement slices were closed with real numbers and the chain was gated on the flag-held #13084 and the in-progress #13086. Both gates have since cleared (re-verified before this chapter merged): the #13084 hold was released and the issue closed with the join-benchmark PR #13424 (merged 2026-11-23), and #13086 closed as completed the same day — four of the five measurement slices are now closed; #13087 and #13088 remain open. A codified wall was found: the `WorldLimits` participants cap of 256 against tier targets of 320 at 10× and 3,200 at 100× — a design decision the runs inherit.
- **Most related:** [#6281 — scale core topic](https://github.com/developing-today/code/issues/6281) · [#6304 — scale v1 design](https://github.com/developing-today/code/issues/6304) (open, in review; design document landed PR #13090) · [#13083 — stress-world generator](https://github.com/developing-today/code/issues/13083) (closed — 10× is 11,001 worlds and 200,000 events in 35.7 seconds) · [#13085 — frame cost](https://github.com/developing-today/code/issues/13085) (closed — measured flat to 1M events) · [#13084 — join-time benches](https://github.com/developing-today/code/issues/13084) (closed — the census-time flag hold was released; join-benchmark PR #13424 merged 2026-11-23) · [#13086 — memory profile](https://github.com/developing-today/code/issues/13086) (closed, completed 2026-11-23; in progress at census) · [#13087 — first 10× run](https://github.com/developing-today/code/issues/13087) · [#13088 — 100× feasibility](https://github.com/developing-today/code/issues/13088) · [#5685 — DoS suite and benchmark programme](https://github.com/developing-today/code/issues/5685).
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
- **Status (census 2026-11-23):** prototype done; the adoption decision was open at census and has since been taken — #9082 closed as completed on 2026-11-23 (see item 16). What remains is production wiring. The verified prototype verdict: per-batch whole-database atomic scope, quota of about 10.7 GB, `persisted: false` (headless Chromium conformance suite, `pkgs/id/browser/`).
- **Most related:** [#10213 — IndexedDB adapter prototype](https://github.com/developing-today/code/issues/10213) (closed, PR #13219) · [#9082 — store abstraction: the adopt/defer/reject act](https://github.com/developing-today/code/issues/9082) (closed, completed 2026-11-23) · [#10191 — conformance fixtures](https://github.com/developing-today/code/issues/10191) (closed; its `indexeddb` entry stays `reserved` by design until #9082 acts — #9082 has since acted, closing as completed on 2026-11-23) · [#6377 — decouple the Web UI from core](https://github.com/developing-today/code/issues/6377) (open, in review) → [#6381 — AI file management](https://github.com/developing-today/code/issues/6381) (blocked on #6377).
- **Timing:** #10213 closed via PR #13219 after both its blockers (#10160, #10191) closed — all in the 2026-11-23 window. The adoption decision had no date in the census record; #9082 closed as completed on 2026-11-23.
- **Ordering rationale:** the prototype de-risked the seed; what remains is one decision (#9082) plus production wiring — small, and it is the prerequisite half of the offline seed (item 23).

## Item 22 — Dynamic Android platform: many apps, push, touch, GPS, driver scope

- **Type:** shift goal. A seed item from Drew's list on #13905.
- **Description:** One dynamic Android platform hosting many ID apps, with push notifications, touchscreen, GPS and driver scope exposed to the hosted apps — and the same shape for the Bevy/native shell and the web app: one shell contract, many surfaces.
- **Status (census 2026-11-23):** in flight, early. Android v1 slice 1 landed; the dynamic multi-app platform with the full driver scope (push, GPS) is designed at outline level, not built. The Bevy shell exists as the native reference shell speaking the same contract (the shell contract of record is `pkgs/id/contract/shell-contract.v1.json`).
- **Most related:** [#1831 — Android app input interface and proof of concept](https://github.com/developing-today/code/issues/1831) (enqueued in ID-100 at priority 70, task 21480) · [#7938 — native Android client v1](https://github.com/developing-today/code/issues/7938) (already tasked — task 21350 done; slice 1 landed PR #13445 via #13403) · [#6297 — more shells: mobile, native, hardware](https://github.com/developing-today/code/issues/6297) (v2 outline landed 2026-11-23; the shells core topic is #6279) · [#10930 — shells notification capability provider](https://github.com/developing-today/code/issues/10930) (ID-100, priority 70) · [#10931 — shells conformance-suite packaging](https://github.com/developing-today/code/issues/10931) · [#12817 — shells second native target](https://github.com/developing-today/code/issues/12817) · [#1071 — native TUI client](https://github.com/developing-today/code/issues/1071) · [#5781 — Bevy incorporation](https://github.com/developing-today/code/issues/5781) (design adopted 2026-11-23, PR #7672 as design of record) · [#12657 — rich presentation surfaces and Bevy renderers](https://github.com/developing-today/code/issues/12657) (step 2a landed PR #13214; 2b audio and 2c widget remain).
- **Timing:** #7938 slice 1 landed (PR #13445) in the 2026-11-23 window; #1831 was enqueued 2026-11-23 (task 21480, priority 70); #5781's Bevy design was adopted 2026-11-23 — a recorded decision, ending its design phase. No platform ship date is in the record.
- **Ordering rationale:** the shell programme is where ID becomes tangible on the devices Drew actually carries; it is ranked after the store and hosting items because every shell is a client of them — but its contract work (already landing) should not pause.

## Item 23 — Service-worker offline and local-first web apps

- **Type:** capability set. A seed item from Drew's list on #13905.
- **Description:** Web apps that keep working offline: a service-worker shell plus the IndexedDB cache (item 21), syncing when the network returns — the web expression of ID's local-first principle.
- **Status (census 2026-11-23):** not started as a named item. The IndexedDB half is prototyped; no service-worker work was found in the ID census. At census time this seed had **no single owning issue** — it was the least-issued item in the census, and the census recorded filing a dedicated issue as a finding. That issue has since been filed by this programme: [#13918 — ID: service-worker offline / local-first web app — design and first slice](https://github.com/developing-today/code/issues/13918).
- **Most related:** [#13918](https://github.com/developing-today/code/issues/13918) (the owning issue, filed by this programme) · the substrate [#9082](https://github.com/developing-today/code/issues/9082) and [#10213](https://github.com/developing-today/code/issues/10213) (both closed — #9082 as completed on 2026-11-23, after the census snapshot), and the Phase-14 local-first principle recorded on [#6312](https://github.com/developing-today/code/issues/6312) and [#6304](https://github.com/developing-today/code/issues/6304) · the web layer itself is `id-web` and [#6377](https://github.com/developing-today/code/issues/6377).
- **Timing:** no timing in the record — and, at census, no owning issue (see the status above). #13918 now carries the item.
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
- **Item 24 — ESP32 hardware platform line** (lab primary; ID's hardware shell crate `id-hw-shell` and the shells programme, item 22, are the ID side): [Lab Book](https://developing-today.github.io/code/lab/).
- **Item 25 — mcpx completion** (mcpx primary; ID's MCP bridge and code-mode interop are the ID side): [mcpx book — High-level roadmap](https://developing-today.github.io/code/program/high-level-roadmap.html).
- **Item 29 — Design-register burn-down** (PM primary; the ID design families are part of the register): the PM book is carried by its programme tracker [#13900](https://github.com/developing-today/code/issues/13900); the merged list lives in the [Code Book](https://developing-today.github.io/code/code/).
- **Item 30 — The books and Spaces themselves** (PM primary as programme coordination; this chapter is the ID book's section): programme tracker [#13905](https://github.com/developing-today/code/issues/13905) and the [Code Book](https://developing-today.github.io/code/code/).
