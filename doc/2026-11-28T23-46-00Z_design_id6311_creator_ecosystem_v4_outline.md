# Creator tooling & insight — creator ecosystem v4 outline (#6311)

- **Issue:** [#6311](https://github.com/developing-today/code/issues/6311), core topic [#6282](https://github.com/developing-today/code/issues/6282), Phase 14 plan of record [#6312](https://github.com/developing-today/code/issues/6312).
- **Predecessors:** [v1 owner basics design (#6308)](2026-11-18_design_id6308_creator_owner_basics_v1.md); [v2 cross-world outline (#6309)](2026-11-23T21-00-00Z_design_id6309_creator_cross_world_v2_outline.md); [v3 public-world safety outline (#6310)](2026-11-24T16-12-00Z_design_id6310_creator_public_world_safety_v3_outline.md).
- **Date:** 2026-11-28.
- **Status:** refined outline for review. Outline only; no code in this record.
- **Entry condition:** verified met. Gate #6310 is CLOSED (closed 2026-11-24 as completed; v3 outline landed on main via PR #14469, and its breakdown #14464–#14467 was filed). The v3 open questions are answered with recommendations or explicitly deferred to their own slices (appeal-link representation to the appeals slice; announcement/review coupling as operator policy) — none is deferred to this step, so the "answered or explicitly deferred" condition is discharged. Gates #6308 and #6309 are also CLOSED (2026-11-18 and 2026-11-24). The full chain #6308 → #6309 → #6310 → #6311 was re-verified on 2026-11-28.
- **Principles:** #1240 — local-first always; hostable by anyone at any scale; P2P behavior identical to hosted; our hosted instance is a public backstop, never a requirement.

## Decision in brief

V4 adds the **creator ecosystem surface**: an author dashboard served from the author's own node (and mirrored on the public endpoint for the author's hosted worlds), featured-placement signals computed from registry facts any operator can recompute, and growth/retention views built only from aggregate counts the author's node already holds. The no-surveillance line from the core topic is the design constraint, not a disclaimer: no per-visitor tracking, no cross-world identity stitching, no engagement scoring of people. An author learns how their worlds are doing; nobody — including us — learns what an individual visitor did. Our hosted instance publishes placement signals for its own listings only, computed by the same public rules a self-hoster can run; placement is never sold, never boosted by payment, and never a protocol-level ranking that peers must accept.

"Ecosystem" here means _the author's view across their own worlds plus the registry's public placement signals_, not a platform growth engine. A peer with no hosted instance gets the same dashboard over its own journal, the same signal definitions, and the same retention views; only the data volume differs.

## 1. Scope and non-goals

**In scope**

- Author dashboard: a per-author view over the author's own worlds and programs — visits, joins, and program runs as aggregate counts; publication state (v2 draft/published facts); moderation queue state (v3) as counts only. Computed as a local projection over the author's journal, served by the author's node; the public endpoint serves the same view for worlds the author hosts there.
- Featured placement signals: registry-level signals (e.g. recently updated, complete safety record per the v3 transparency shape, sustained publication history) defined as deterministic functions over registry facts (#6277). Any operator can recompute them; a listing's signal set is explainable from public facts.
- Growth views: joins and runs over time for the author's own worlds, as bucketed counts (day granularity or coarser), derived from journal facts the author's node already holds.
- Retention views: return-visit counts at aggregate level only — counts of returning keys per bucket, never a per-person timeline, never exported per-visitor.
- Author controls: the author chooses which of their worlds appear on their public-endpoint dashboard and whether their listings carry placement signals at all (opt-out per listing).

**Out of scope**

- Per-visitor analytics, session replay, funnel tracking of individuals, or any cross-world identity resolution. This is the no-surveillance line; it is not revisited here.
- A global ranking, leaderboard, or recommendation engine. Placement signals are per-listing facts, not an ordering imposed on anyone's client.
- Paid placement, promoted listings, or any placement input that is not a recomputable public fact.
- Audience demographics, geography, or device profiling of visitors.
- Changing the registry listing protocol (#6277) or the v3 moderation shapes. V4 consumes their outputs; it references listings and log shapes, never rewrites them.
- Notifications or outreach tooling aimed at visitors (no "win-back" messaging); growth tooling speaks to the author about their worlds, never to visitors about the author.

## 2. Answers to the scope questions the issue raises

- **Dashboards for authors on the public endpoint.** Answered: the dashboard is one view with two servings — the author's node serves it from the local journal projection; the public endpoint serves the identical view for the author's hosted worlds from the same projection code. An author who never touches our endpoint loses nothing. Counts shown are the v2/v3 facts the node already holds (publication state, joins, runs, queue counts); the dashboard adds no new collection.
- **Featured placement signals from the registry.** Answered: signals are deterministic, documented functions over registry facts (listing age and update recency, publication continuity, v3 transparency-log completeness for the listing's operator). They are computed by whoever serves a listing surface, from public facts, and the computation is inspectable. No editorial hand-picking by our hosted instance beyond applying the same functions; no signal depends on data only we hold.
- **Growth and retention tooling that respects the no-surveillance line.** Answered: growth = bucketed aggregate counts of joins/runs over time on the author's own worlds. Retention = bucketed counts of returning keys, computed on the author's node and shown only as counts per bucket; the underlying keys never leave the node, are never shown per-person, and are dropped after bucketing. Where a bucket is too small to report without singling out individuals, the dashboard suppresses it (minimum-bucket threshold, open question 2). If a metric cannot be computed under these rules, the dashboard omits it rather than weakening the rules.

## 3. Principles check

| Principle (#1240)                    | How V4 satisfies it                                                                                                                    |
| ------------------------------------ | -------------------------------------------------------------------------------------------------------------------------------------- |
| Local-first always                   | Dashboard, growth, and retention views are projections over the author's own journal; bucketing and suppression happen on-node.        |
| Hostable by anyone, any scale        | Same projection and signal code runs on a laptop node and on a hosted endpoint; only data volume differs.                              |
| P2P identical to hosted              | A peer with no hosted instance gets the same dashboard and can recompute the same placement signals for any listing surface it serves. |
| Hosted is a backstop, never required | No feature reads from our instance. Our endpoint's placement signals cover its own listings and never propagate as protocol truth.     |

## 4. Open questions and recommendations

1. **Which placement signals ship first?** Recommendation: start with three recomputable signals — publication continuity (listed and published without gaps over a stated window), update recency, and transparency completeness (operator's v3 log is published for the listing's worlds). Defer any quality/popularity signal until a definition exists that is a pure function of public facts; none is assumed in these slices.
2. **Minimum bucket size for retention reporting.** Recommendation: suppress buckets below a small fixed threshold (proposed 5 returning keys) and show "below reporting threshold" instead of a number. The exact threshold is deferred to the retention slice with this default recorded; it is a display rule on the author's node, not a protocol constant.
3. **Dashboard on the public endpoint: author-authenticated only, or public per-world pages?** Recommendation: the cross-world dashboard is author-authenticated (v1 role model). A per-world public summary, if wanted, is a separate design with its own privacy review; not in these slices.
4. **Signal dispute path.** Recommendation: an author who believes a signal is wrong recomputes it from the public facts and files the discrepancy against the serving operator's v3-style queue; there is no central appeals body for placement. The recompute tool ships with the signals slice so the check is runnable by anyone.
5. **Do placement signals interact with v3 review state?** Recommendation: no coupling in these slices — a listing under review keeps its signals, exactly as v3 kept announcements uncoupled from review. Revisit only if an operator asks.

## 5. Dependencies

- #6308 v1 owner authority and role model: dashboard authentication and author scoping. Hard dependency — already landed.
- #6309 v2 draft/published facts and the author-scoped local index: the publication state and per-world counts the dashboard projects. Hard dependency — already landed.
- #6310 v3 transparency log shape: the transparency-completeness signal input and the dispute queue shape. Hard dependency for the signals slice — outline landed; slices #14464–#14467 in flight, consumed as shapes, not blocked on their completion.
- #6277 discovery/registry: listing facts the signals are computed over. Consumed, not changed; soft dependency.
- #6278 program ecosystem: bundle identity for per-program counts. Consumed, not changed; soft dependency.

## 6. Implementation breakdown (proposed follow-up issues)

To be filed as child issues of #6311. Ordered by dependency; each keeps file ownership narrow.

1. **Author dashboard projection** — local, rebuildable projection over the author's journal producing per-world publication state, join/run counts, and queue counts; served by the author's node. Depends on v2 index shape.
2. **Public-endpoint dashboard serving** — the same projection served for hosted worlds behind v1 author authentication, with per-world author opt-out. Depends on slice 1.
3. **Placement signals** — the three §4-Q1 signals as documented deterministic functions over registry facts, plus the recompute tool anyone can run. Depends on #6277 listing shape and the v3 log shape.
4. **Growth and retention views** — bucketed join/run series and returning-key counts with minimum-bucket suppression, computed and displayed on the author's node only. Depends on slice 1; parallel-safe with slice 3 if owned files are disjoint.

Slices 1 and 3 can start in parallel. Slice 2 depends on 1; slice 4 depends on 1. No visitor-facing outreach or notification wiring is in these four slices.

## 7. Acceptance for this design

- Entry condition recorded on #6311 with the correct gate-closed date (2026-11-24).
- This outline is linked from #6311 and from core topic #6282.
- Child implementation issues filed and linked from #6311.
- Consistent with the #1240 principles as recorded on #6312.
- Docs build for this record passes; exact command and counts are recorded on #6311 in the outcome note.
