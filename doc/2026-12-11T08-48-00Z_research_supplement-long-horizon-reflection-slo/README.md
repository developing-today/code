# Supplement — The Long-Horizon Reflection Loop (3 Months / 1 / 2 / 5 Years): SRE Error Budgets, Burn-Rate Alerting, and ADR Governance

- **Programme:** ID Research Fan-Out (`developing-today/code#18437`) — research-supplement workstream, tracked by `developing-today/code#21513` (under `developing-today/code#20785`)
- **Annotates:** Track H record, §3 — [`doc/2026-12-02T19-30-00Z_research_track-h-scale-hosting-reflection/README.md`](../2026-12-02T19-30-00Z_research_track-h-scale-hosting-reflection/README.md)
- **Cells covered:** `H10`–`H12` (batch `21513-b9`)
- **Date (UTC):** `2026-12-11`
- **Method & citation discipline:** Every external claim cites a live-verified primary operational-engineering reference URL (all URLs in §7 verified HTTP 200 on `2026-12-11`). Inference is marked as inference. Strictly additive: edits no frozen track record, changes no inventory status, closes nothing.

## 1. Why this supplement exists

Track H §3 inaugurates ID's standing **Routine-User Long-Horizon Reflection Memo** across four time horizons: **3 months** (first-contact friction), **1 year** (accumulation and entropy), **2 years** (ecosystem and multi-device maturity), and **5 years** (long-term durability and digital commons). It cites `SLO` 25 times across Track H.

However, a term census of the frozen Track H record (`2026-12-11`) shows that the operational enforcement mechanisms that keep multi-year systems healthy are entirely absent: `error budget` = **0**, `burn rate` = **0**, `ADR` = **0**, `postmortem` = **0**, `game day` = **0**, and `toil` = **0**. Without quantitative error-budget triggers, telemetry contracts, and decision-record hygiene, periodic reflection memos decay into unread prose while operational entropy compounds silently.

## 2. Google SRE error budgets, burn-rate alerting, and toil ceilings

### History and purpose

The **Google SRE Book** (source S1) and **SRE Workbook** (source S2) codified how long-lived production services balance feature velocity against reliability over multi-year horizons:

- **Error budgets (source S1):** An SLO of 99.9% monthly availability defines an explicit 0.1% (~43.2 min/month) error budget. When the budget is exhausted, feature launches pause in favor of reliability and debt reduction — turning "should we fix entropy?" from a subjective debate into a mechanical gate.
- **Multi-window, multi-burn-rate alerting (source S2):** Alerting on instantaneous threshold spikes creates alert fatigue; alerting on raw monthly totals reacts too slowly. Pairing a fast-burn window (e.g., 2% of 30-day budget burned in 1 hour) with a slow-burn window (5% burned in 6 hours) catches real regressions early with minimal false pages.
- **Toil budgets (source S1):** Capping manual, repetitive operational work (certificate renewals, manual compaction, stuck-peer restarts) at <= 50% of operator time prevents small community hubs (Hosting Shape 3) from burning out volunteer maintainers by Year 1.

### Learnings for Track H §3's four horizons

- **3-Month Horizon:** Measure first-contact SLOs (time-to-first-world, pre-flight refusal clarity, P2P ticket join success rate) via standardized **OpenTelemetry** traces/metrics/logs (source S4) — keeping telemetry strictly opt-in and privacy-preserving per `21513-b6`.
- **1-Year Horizon:** Enforce explicit **toil & compaction error budgets** (SQLite WAL growth, blob GC lag, journal replay time) so storage entropy triggers automated remediation before hitting Track H §1's scaling cliffs.
- **2-Year Horizon:** Run scheduled **evacuation & graduation game days** (moving a live test world from Shape 4 central hub -> Shape 3 community hub -> Shape 1 laptop and back) every quarter; an untested evacuation protocol (`Track H §2.4`) is guaranteed to fail when a real host shuts down.

## 3. Architecture Decision Records (ADRs) — preventing 5-year institutional amnesia

### History and purpose

**Architecture Decision Records (ADRs, source S3)** capture each consequential architectural choice in a short, immutable, version-controlled Markdown file (`Status: Proposed | Accepted | Deprecated | Superseded by ADR-NNNN`, `Context`, `Decision`, `Consequences`).

### Mistakes and failure modes

- **Design-doc sprawl without supersession links.** Over a 2-to-5-year horizon, teams accumulate hundreds of dated design docs (ID already has hundreds in `doc/`) without a machine-readable graph of which decisions remain active vs. superseded. New contributors or agents then re-implement rejected designs or contradict active invariants.
- **Concrete rule for the 5-Year Horizon:** Pair every quarterly/annual Track H reflection memo with an **ADR audit** that links newly superseded decisions (`Superseded by`) and verifies that every active `IDEA-####` invariant still has an automated conformance or benchmark receipt.

## 4. Extracted ideas — mapping to ID

| Precedent mechanism                       | Track H §3 horizon         | Verdict for ID                                                               |
| ----------------------------------------- | -------------------------- | ---------------------------------------------------------------------------- |
| SRE Error Budget freeze policy            | 3-month & 1-year horizons  | **Steal** mechanical feature-vs-reliability gate tied to §1/§3 SLOs          |
| Multi-window multi-burn-rate SLO alerts   | 1-year community hub ops   | **Steal** low-noise alerting for Shapes 3 & 4 hubs                           |
| Quarterly evacuation/graduation Game Days | 2-year ecosystem maturity  | **Steal** recurring live drills of §2.4 Shape 4 -> 3 -> 1 evacuation         |
| OpenTelemetry standard signals            | All 4 horizons             | **Adopt** standard metric/trace names for cross-host benchmark comparability |
| Immutable ADR supersession ledger         | 2-year & 5-year durability | **Steal** explicit `Accepted`/`Superseded` links across `doc/` records       |

## 5. Annotations on the frozen Track H record

- **Annotation H10 (Track H §3 — Missing error-budget and burn-rate governance):** Track H mentions `SLO` 25 times but has **0** occurrences of `error budget` or `burn rate`. Defining SLOs without an error-budget policy leaves the 3-month and 1-year reflection memos advisory rather than actionable.
- **Annotation H11 (Track H §2.4 & §3.3 — Missing evacuation Game Days and toil tracking):** `game day`, `postmortem`, and `toil` each appear **0** times in Track H. Hosting portability (`IDEA-0455`) stays credible over 2–5 years only if Shape 4 -> 3 -> 1 evacuation is rehearsed on a recurring game-day cadence and volunteer hub toil is measured.
- **Annotation H12 (Track H §3.4 — Missing ADR supersession discipline):** `ADR` appears **0** times in Track H. At 5-year scale, coupling the standing reflection loop to a lightweight ADR supersession index prevents institutional amnesia across hundreds of dated `doc/` records.

## 6. Verified sources (checked HTTP 200 on 2026-12-11)

- **S1.** Google SRE Book (Error Budgets, Eliminating Toil, Postmortem Culture): <https://sre.google/sre-book/table-of-contents/>
- **S2.** Google SRE Workbook — Alerting on SLOs (Multi-Window, Multi-Burn-Rate Alerts): <https://sre.google/workbook/alerting-on-slos/>
- **S3.** Architecture Decision Records (ADR) community hub and templates: <https://adr.github.io/>
- **S4.** OpenTelemetry Concepts — Signals (Traces, Metrics, Logs): <https://opentelemetry.io/docs/concepts/signals/>
- **Repo primary:** `doc/2026-12-02T19-30-00Z_research_track-h-scale-hosting-reflection/README.md` (§2.4, §3).
  | Precedent mechanism | Track H §3 horizon | Verdict for ID |
  | --- | --- | --- |
  | SRE Error Budget freeze policy | 3-month & 1-year horizons | **Steal** mechanical feature-vs-reliability gate tied to §1/§3 SLOs |
  | Multi-window multi-burn-rate SLO alerts | 1-year community hub ops | **Steal** low-noise alerting for Shapes 3 & 4 hubs |
  | Quarterly evacuation/graduation Game Days | 2-year ecosystem maturity | **Steal** recurring live drills of §2.4 Shape 4 -> 3 -> 1 evacuation |
  | OpenTelemetry standard signals | All 4 horizons | **Adopt** standard metric/trace names for cross-host benchmark comparability |
  | Immutable ADR supersession ledger | 2-year & 5-year durability | **Steal** explicit `Accepted`/`Superseded` links across `doc/` records |
