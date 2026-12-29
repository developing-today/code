# High-level roadmap

This chapter is Fleet's section of the whole-project priority list: the merged census of record for the Code Book programme. The full merged list, ordered across the whole project, lives in the [Code Book](https://developing-today.github.io/code/code/); the founding programme tracker [#13905](https://github.com/developing-today/code/issues/13905) closed `COMPLETED` on 2026-11-26. The ordering logic is stated once there and summarised here: execution substrate first (nothing else lands without a trustworthy queue, build capacity, and transport), then the physical substrate, then the data substrate, then search intelligence, then the ID platform build-out, then the gateway, PM and fork surfaces, then the record itself. Within a tier, dependency order wins; ties break on leverage.

Four items are Fleet's own and are given in full below. The remaining Fleet-assigned items belong primarily to another book; they appear as one-line entries at the end, each linking to the primary book's high-level roadmap chapter. This chapter cross-references the [Fleet research and implementation roadmap](program-roadmap.md), which carries the engineering order and acceptance evidence, and the [Fleet issue and blocker map](../operations/program-issue-map.md), which carries issue-by-issue membership; it does not duplicate either. Baseline entries are from the 2026-11-23 census, refreshed with the live `2026-11-30T10:27:07Z` GraphQL read where noted. Timing is taken from the census record: where the record has no timing, this chapter says so rather than projecting a date.

## 1. Fleet queue, claim and placement correctness

- **Type:** problem.
- **Description:** The queue broker, claim/renewal fencing, packet repair, placement, and the Cloudflare-first Workers + D1 cutover must be provably correct — every other programme's work is dispatched through them.
- **Status (`2026-11-30` refresh):** baseline repair and intake items landed and closed `COMPLETED` — [#13191](https://github.com/developing-today/code/issues/13191) (repair verb, closed 2026-11-24; PR [#13218](https://github.com/developing-today/code/pull/13218), 37 production repairs on generation 6), [#13091](https://github.com/developing-today/code/issues/13091) (double-serve defect, PR #13143), [#13146](https://github.com/developing-today/code/issues/13146) (placement sessions, closed 2026-11-23), [#12236](https://github.com/developing-today/code/issues/12236) (intake ladder, closed 2026-11-29), and [#4986](https://github.com/developing-today/code/issues/4986) (placement framework v1, closed 2026-11-30). Active `priority/critical` and `priority/high` execution now centres on the Cloudflare-first Workers + D1 cutover ([#14866](https://github.com/developing-today/code/issues/14866), [#14942](https://github.com/developing-today/code/issues/14942) CF-2 D1 `fleet-queue`, [#14987](https://github.com/developing-today/code/issues/14987) CF-2b door-client cutover), live telemetry/transport reliability ([#16762](https://github.com/developing-today/code/issues/16762) → [#16904](https://github.com/developing-today/code/issues/16904) → [#4919](https://github.com/developing-today/code/issues/4919)), conductor identity ([#16840](https://github.com/developing-today/code/issues/16840) → [#16791](https://github.com/developing-today/code/issues/16791)), and executor placement remainder ([#16987](https://github.com/developing-today/code/issues/16987)).
- **Most related:** [#14866 Workers + D1 Cloudflare-first program](https://github.com/developing-today/code/issues/14866) (`priority/critical`) · [#14942 CF-2 D1 fleet-queue cutover](https://github.com/developing-today/code/issues/14942) · [#14987 CF-2b broker door-client cutover](https://github.com/developing-today/code/issues/14987) · [#13272 fleet programme tracker](https://github.com/developing-today/code/issues/13272) · closed baseline [#13191](https://github.com/developing-today/code/issues/13191), [#13091](https://github.com/developing-today/code/issues/13091), [#13146](https://github.com/developing-today/code/issues/13146), [#4986](https://github.com/developing-today/code/issues/4986), [#12236](https://github.com/developing-today/code/issues/12236) · [Fleet research and implementation roadmap](program-roadmap.md) and [Fleet issue and blocker map](../operations/program-issue-map.md).
- **Timing:** entered the record as the fleet programme [#13272](https://github.com/developing-today/code/issues/13272), 2026-11-23; Cloudflare-first cutover programme [#14866](https://github.com/developing-today/code/issues/14866) and CF-2 [#14942](https://github.com/developing-today/code/issues/14942) / [#14987](https://github.com/developing-today/code/issues/14987) opened 2026-11-25. Nothing was planned against a completion date in the record, and nothing was missed against one.
- **Ordering rationale:** dependency root of the whole project: a queue that double-serves, drops telemetry, or stalls cutover silently corrupts every other item's evidence. Highest leverage in the census.

## 2. Containerised build/compile systems — in the cluster and in Actions

- **Type:** capability-set.
- **Description:** Builds and compiles run in containers with a central coordinator — atomic slots, a true load view, global budgets — plus live short-lived exec sessions inside Actions runners, so no build depends on one laptop.
- **Status (`2026-11-30` refresh):** in flight. Actions exec ([#13774](https://github.com/developing-today/code/issues/13774)) closed `COMPLETED` on 2026-11-26; open follow-ons live on [#15575](https://github.com/developing-today/code/issues/15575) / `dezren39/fleet#127` (`UnknownIssuer`), `dezren39/fleet#128` (`status/in-progress`), and `dezren39/fleet#144` (missing `fleet` binary on `PATH`, exit 127). The compile coordinator ([#13765](https://github.com/developing-today/code/issues/13765) and child [#15900](https://github.com/developing-today/code/issues/15900)) remains OPEN; the in-cluster half waits on the Talos cluster (cross-linked item 6 below).
- **Most related:** [#13765 compile coordinator](https://github.com/developing-today/code/issues/13765) (OPEN) · [#15900 coordinator placement load](https://github.com/developing-today/code/issues/15900) (OPEN) · [#13774 actions-exec](https://github.com/developing-today/code/issues/13774) (CLOSED 2026-11-26) · [The central compile coordinator](../concepts/compile-coordinator.md) · [Temporary builds and custom connections](../concepts/temporary-builds.md) · stream F in the [Fleet research and implementation roadmap](program-roadmap.md).
- **Timing:** [#13765](https://github.com/developing-today/code/issues/13765) and [#13774](https://github.com/developing-today/code/issues/13774) were both filed 2026-11-23 (21:14Z / 21:21Z); [#13774](https://github.com/developing-today/code/issues/13774) closed 2026-11-26. No projected dates in record; the in-cluster half is sequenced behind item 6.
- **Ordering rationale:** build capacity is the second bottleneck after the queue; the Actions half can proceed now, the cluster half sequences behind the cluster itself.

## 3. Transport and P2P auth — one honest transport for agents and ID alike

- **Type:** shift-goal.
- **Description:** Host selection without Tailscale, iroh for non-Muse agents, a generic pool primitive, and capability auth over P2P transport (p2panda-first, honestly compared) — replacing today's accreted per-surface transports.
- **Status (`2026-11-30` refresh):** investigation closed, build-out open. The capability auth + P2P transport investigation ([#13779](https://github.com/developing-today/code/issues/13779)) closed `COMPLETED` on 2026-11-27. Transport & pooling ([#13752](https://github.com/developing-today/code/issues/13752)), iroh pilot/relay/allowlist ([#14718](https://github.com/developing-today/code/issues/14718), [#14719](https://github.com/developing-today/code/issues/14719), [#14720](https://github.com/developing-today/code/issues/14720)), and off-tailnet hosted-door transport ([#17074](https://github.com/developing-today/code/issues/17074)) are OPEN.
- **Most related:** [#13752 fleet transport & pooling](https://github.com/developing-today/code/issues/13752) (OPEN) · [#13779 capability auth + P2P transport investigation](https://github.com/developing-today/code/issues/13779) (CLOSED 2026-11-27) · [#14718](https://github.com/developing-today/code/issues/14718) / [#14719](https://github.com/developing-today/code/issues/14719) / [#14720](https://github.com/developing-today/code/issues/14720) (iroh transport) · [#17074 hosted-door transport](https://github.com/developing-today/code/issues/17074) · mcpx transports incl. [#1384 supervisor design](https://github.com/developing-today/code/issues/1384).
- **Timing:** [#13752](https://github.com/developing-today/code/issues/13752) filed 2026-11-23T21:11Z; [#13779](https://github.com/developing-today/code/issues/13779) closed 2026-11-27; iroh build issues `#14718–#14720` filed 2026-11-25. No projected dates in record.
- **Ordering rationale:** every dynamic-server, federation and remote-exec ambition in the merged list assumes this answer; settling it early prevents three programmes building three transports.

## 28. Fleet secrets, CA and quota plane — the trust and capacity layer

- **Type:** capability-set.
- **Description:** The fleet CA/credentials design completed, the secrets broker hardened (no silent eviction on partial refresh), and the quota plane's staged acceptance (S3 observation history → S4 single-pool trial → S7 recurring activation) finished.
- **Status (`2026-11-30` refresh):** in flight. Secrets-broker defects [#5504](https://github.com/developing-today/code/issues/5504) (partial-refresh eviction) and [#13081](https://github.com/developing-today/code/issues/13081) (cold-restart cadence) both closed `COMPLETED` on 2026-11-24. The quota S3 seven-day observation window elapsed on **2026-11-30 at 02:30:06.420 UTC**; S3/S4 scoring and S7 weekly-review timer activation remain OPEN on [#12694](https://github.com/developing-today/code/issues/12694), [#12698](https://github.com/developing-today/code/issues/12698), and [#13591](https://github.com/developing-today/code/issues/13591). The CA/credentials design mill [#9155](https://github.com/developing-today/code/issues/9155) and the open Fleet CA / secrets family (`#9156–#9160`, `#9162–#9167`, `#13685`, `#13723`, `#13724`, `#13726`) remain OPEN.
- **Most related:** [#9155 Fleet CA, credentials & secrets v0.3 design mill](https://github.com/developing-today/code/issues/9155) (OPEN) · [#12694 quota acceptance](https://github.com/developing-today/code/issues/12694) (OPEN) · [#12698 S4 live trial](https://github.com/developing-today/code/issues/12698) (OPEN) · [#13591 S7 installation follow-up](https://github.com/developing-today/code/issues/13591) (OPEN) · closed baseline [#5504](https://github.com/developing-today/code/issues/5504) and [#13081](https://github.com/developing-today/code/issues/13081) · roadmap order 4–5 in the [Fleet research and implementation roadmap](program-roadmap.md).
- **Timing:** the quota S3 seven-day interval first elapsed **2026-11-30 at 02:30:06.420 UTC** (from the first qualifying record 2026-11-23 02:30 UTC). [#13591](https://github.com/developing-today/code/issues/13591) tracks S7's first scheduled laptop timer invocation; no completion date in record.
- **Ordering rationale:** placed late deliberately: the quota doctrine (burn to 100% at reset; a failed read never idles a pool) means today's manual stewardship works; this item makes it systematic rather than possible.

## Related topic sections in this book

Two Fleet concept chapters adjacent to item 2 above landed under the PM-BOOK programme ([#13900](https://github.com/developing-today/code/issues/13900), closed `COMPLETED` on 2026-11-24) and live directly in this book:

- **[Temporary builds and custom connections](../concepts/temporary-builds.md)** — temporary build capacity, Actions exec, and custom connection shapes for fleet work.
- **[The central compile coordinator](../concepts/compile-coordinator.md)** — the central compile coordinator named in item 2 above (its roadmap entry, issues and timing stay in this chapter).

## Census B2 updates (2026-11-30)

The merged list was re-censused live on 2026-11-30 (Census B2, Code Book).
This chapter's four items changed as follows; the canonical record is the
merged list itself.

- **Item 1:** the placement framework v1 landed — #4986 closed
  2026-11-30 — and the intake-ladder follow-ups (#12236) closed
  2026-11-29.
- **Item 2:** the Actions half landed — actions-exec (#13774) closed
  2026-11-26 with interactive runner access proven live. The compile
  coordinator (#13765) remains designed and open; the in-cluster half
  still waits on item 6.
- **Item 3:** the capability-auth investigation (#13779) closed
  2026-11-27; the transport design (#13752) remains open.
- **Item 28:** the seven-day S3 interval elapsed 2026-11-30 at
  02:30:06.420 UTC. The secrets-broker eviction defect (#5504) and the
  secrets health-gate (#13081) closed 2026-11-24; the S7 verification
  tracker (#13591), the quota epic (#12694) and the CA/credentials design
  mill (#9155) remain open.

## Cross-linked items — primary in another book

Each entry is one line: the item as this book consumes it, linking to the primary book's high-level roadmap chapter, where the item is given in full.

- **6. Talos cluster booted live, accepting data on Cozystack** — Fleet consumes the in-cluster build and hosting half of item 2. [Lab Book high-level roadmap](https://developing-today.github.io/code/lab/roadmap/high-level-roadmap.html)
- **7. Backups + storage automated, one coherent complete backup set** — the fleet and queue Turso stores are part of the estate the backup mesh must cover. [Atlas high-level roadmap](https://developing-today.github.io/code/atlas/design/high-level-roadmap.html)
- **9. All repos / all ID objects into Atlas ingestion** — queue and PM data are named sources. [Atlas high-level roadmap](https://developing-today.github.io/code/atlas/design/high-level-roadmap.html)
- **14. Atlas as a multi-client search service** — `fleet search` is the client of record. [Atlas high-level roadmap](https://developing-today.github.io/code/atlas/design/high-level-roadmap.html)
- **17. Tunnels to spin up ID servers dynamically** — the tunnel and transport leg is item 3 above. [ID high-level roadmap](https://developing-today.github.io/code/id/design/high-level-roadmap.html)
- **19. ID scale and performance hardening** — benchmark placement rides items 1–2 above. [ID high-level roadmap](https://developing-today.github.io/code/id/design/high-level-roadmap.html)
- **25. mcpx completion** — the fleet MCP via mcpx designs (#10389/#10390/#10393/#10405) are Fleet's stake. [mcpx high-level roadmap](https://developing-today.github.io/code/program/high-level-roadmap.html)
- **26. PM stack completion** — queues and dispatch are shared with Fleet (including Workers + D1 cutover [#14866](https://github.com/developing-today/code/issues/14866)). Primary in the PM book; closed founding trackers [#13905](https://github.com/developing-today/code/issues/13905) and [#13900](https://github.com/developing-today/code/issues/13900).
- **27. OpenCode / OpenChamber forks programme** — routing and quota doctrine is shared with Fleet. Primary in the PM book; closed founding trackers [#13905](https://github.com/developing-today/code/issues/13905) and [#13900](https://github.com/developing-today/code/issues/13900).
- **29. Design-register burn-down (AUDIT-7)** — the fleet families are designed in this book's programme chapters. Primary in the PM book as the cross-project register; audit umbrella [#13871](https://github.com/developing-today/code/issues/13871).
- **30. The books and Spaces themselves** — this chapter is the fleet book's deliverable under the Code Book programme ([#13905](https://github.com/developing-today/code/issues/13905), closed 2026-11-26). The merged list lives in the [Code Book](https://developing-today.github.io/code/code/).

## Schedule registry

Recurring backup timers (Item 7), weekly quota-review schedules (Item 28,
`quota-weekly-review.timer` on Surface 2), and scheduled CI/Worker triggers
across the fleet estate are inventoried in
[`doc/fleet-schedule-registry.md`](../../../../doc/fleet-schedule-registry.md).
