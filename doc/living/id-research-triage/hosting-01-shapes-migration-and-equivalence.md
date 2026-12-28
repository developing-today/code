# Research-Inventory Triage — Hosting Part 1: Four Shapes, Migration/Evacuation, & Equivalence

- **Snapshot commit**: `9198bf5c85e48d85a3ad0d3a1af11a8d26623219`
- **Generated (UTC)**: `2026-12-09T21:04:43Z`
- **Tracking**: Refs #20788, Refs #18437, Refs #20785
- **Scope**: 9 un-issued `hosting` entries from `pkgs/id/book/research/idea-inventory.toml` (`IDEA-0021`, `IDEA-0052`, `IDEA-0423`, `IDEA-0424`, `IDEA-0455`, `IDEA-0483`, `IDEA-0520`, `IDEA-0521`, `IDEA-0630`).
- **Dedupe evidence**: Checked live open GitHub issues (`#20627`, `#20766` closed, `#2046`, `#9078`, `#13744`) and `pkgs/id/hosted-worker/src/export.ts`, `pkgs/id/book/reference/mail-worker.md`.
- **Producer verification**: `compiled_by_producer: false` (`statically_audited_only`).

## 1. Entry Accounting Table (9 Entries)

| Entry ID    | Tier | Disposition                  | Target Packet / Existing Issue / Reason                                                                                                                              |
| ----------- | ---- | ---------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `IDEA-0021` | 1    | **Clustered -> Packet H1-A** | Peer/hosted equivalence fixture (identical signed inputs, policy snapshot, causal cut -> identical admitted IDs, projections, refusal classes).                      |
| `IDEA-0052` | 2    | **Clustered -> Packet H1-A** | Hosted edition Cloudflare Workers/Durable Objects peer equivalence (`#2046`, `#9078`; currently local-only scaffold).                                                |
| `IDEA-0423` | 3    | **Clustered -> Packet H1-A** | Differential peer/hosted operation histories comparing canonical admitted events, projections at common frontier, refusal classes, and hashes.                       |
| `IDEA-0424` | 3    | **Clustered -> Packet H1-D** | Mail worker production environment bootstrap (`mail-worker-production` protected GitHub environment + `CLOUDFLARE_ACCOUNT_ID` secret).                               |
| `IDEA-0455` | 3    | **Clustered -> Packet H1-B** | Ticket-based friend hosting flow (Shape 2: run simple local server, invite friend by iroh ticket/ID with zero central infrastructure).                               |
| `IDEA-0483` | 3    | **Clustered -> Packet H1-B** | Journaled host succession protocol moving a world's hosting and registration to a new operator so worlds outlive their first host.                                   |
| `IDEA-0520` | 2    | **Clustered -> Packet H1-B** | The four-shape hosting contract (solo, friend-by-ticket, community hub, hosted backstop): shape changes are ops events, never app changes.                           |
| `IDEA-0521` | 3    | **Clustered -> Packet H1-C** | Capacity honesty for operators: report distance-to-cap (members, storage, fan-out) from measured curves before refusals occur.                                       |
| `IDEA-0630` | 2    | **Clustered -> Packet H1-B** | 4-shape world graduation/evacuation CLI (`id world migrate`, `id world evacuate`, signed `WorldMoved` petname handoff) and `hosted-worker` `POST /v1/import` parity. |

## 2. Issue-Ready Packets

### Packet H1-A: Peer/hosted differential equivalence fixture and Cloudflare Workers/DO peer parity (`#2046`, `#9078`)

- **Proposed title**: `feat(hosted-worker): implement peer/hosted differential equivalence suite and Cloudflare Workers/DO peer parity (#2046/#9078)`
- **Covers**: `IDEA-0021`, `IDEA-0052`, `IDEA-0423`
- **Problem statement**: `hosted-worker` is still a local-only scaffold without full peer equivalence, and no differential test suite runs identical signed inputs and operation histories across native peer and hosted Workers/DO backends to assert identical admitted event IDs, frontier projections, refusal classes, and retrievable hashes.
- **Dedupe evidence**: `#20766` (closed) covered hosted ID Explorer design; peer/hosted differential equivalence and Workers/DO peer parity remain un-issued.
- **Acceptance sketch**:
  1. Build the differential peer-vs-hosted test harness comparing admitted IDs, projections, refusal classes, and blob hashes on identical signed histories.
  2. Close peer-parity gaps in `hosted-worker` until the differential suite passes cleanly.

### Packet H1-B: Four-shape hosting contract, friend-by-ticket flow, `id world migrate`/`evacuate` (`WorldMoved`), host succession, and `POST /v1/import`

- **Proposed title**: `feat(id-cli,hosted-worker): implement 4-shape hosting contract (friend-by-ticket, id world migrate/evacuate, WorldMoved host succession, POST /v1/import)`
- **Covers**: `IDEA-0520`, `IDEA-0630`, `IDEA-0483`, `IDEA-0455`
- **Problem statement**: Worlds must move seamlessly across all four hosting shapes (solo, friend-by-ticket, community hub, hosted backstop) as an operations event without app changes, including hostile-hub evacuation (`id world evacuate`), journaled host succession (`WorldMoved` petname handoff), and the missing `POST /v1/import` route in `hosted-worker/src/export.ts`.
- **Dedupe evidence**: `#20627` covers hosted worlds v3 R1 live host-to-host migration, while the 4-shape contract, friend-by-ticket CLI flow, hostile-hub `evacuate` + `WorldMoved` handover, and `hosted-worker` `POST /v1/import` remain un-issued.
- **Acceptance sketch**:
  1. Ship `id world migrate`, `id world evacuate`, ticket-based friend hosting (`id serve --ticket`), and journaled `WorldMoved` host succession.
  2. Implement `POST /v1/import` in `hosted-worker` and add a round-trip Shape 1 -> 2 -> 3 -> 4 -> 1 test.

### Packet H1-C: Operator capacity honesty (distance-to-cap forecasts)

- **Proposed title**: `feat(id-worlds): report operator capacity honesty (distance-to-cap forecasts for members, storage, and fan-out)`
- **Covers**: `IDEA-0521`
- **Problem statement**: Operators currently hit silent walls on member count, storage, and fan-out caps instead of receiving distance-to-cap forecasts derived from measured host curves prior to refusal.
- **Dedupe evidence**: `#18847` covers the six-cliff load-test programme that produces measured curves; operator-facing distance-to-cap telemetry/forecasts are un-issued.
- **Acceptance sketch**:
  1. Expose distance-to-cap metrics (members, storage, fan-out) in host status/CLI with configurable warning thresholds before refusal caps trip.

### Packet H1-D: Bootstrap `mail-worker-production` protected GitHub environment

- **Proposed title**: `ops(mail-worker): bootstrap protected mail-worker-production GitHub environment and CLOUDFLARE_ACCOUNT_ID secret`
- **Covers**: `IDEA-0424`
- **Problem statement**: `pkgs/id/book/reference/mail-worker.md` documents that the mail Worker's deploy workflows target a protected `mail-worker-production` GitHub environment that does not yet exist and cannot be dispatched until created and configured with `CLOUDFLARE_ACCOUNT_ID`.
- **Dedupe evidence**: Checked open ops issues; no open issue tracks bootstrapping `mail-worker-production`.
- **Acceptance sketch**:
  1. Create and protect the `mail-worker-production` GitHub environment, configure `CLOUDFLARE_ACCOUNT_ID` (by secret name only), and run one dry-run/staging deploy check.
     | Entry ID | Tier | Disposition | Target Packet / Existing Issue / Reason |
     | --- | --- | --- | --- |
     | `IDEA-0021` | 1 | **Clustered -> Packet H1-A** | Peer/hosted equivalence fixture (identical signed inputs, policy snapshot, causal cut -> identical admitted IDs, projections, refusal classes). |
     | `IDEA-0052` | 2 | **Clustered -> Packet H1-A** | Hosted edition Cloudflare Workers/Durable Objects peer equivalence (`#2046`, `#9078`; currently local-only scaffold). |
     | `IDEA-0423` | 3 | **Clustered -> Packet H1-A** | Differential peer/hosted operation histories comparing canonical admitted events, projections at common frontier, refusal classes, and hashes. |
     | `IDEA-0424` | 3 | **Clustered -> Packet H1-D** | Mail worker production environment bootstrap (`mail-worker-production` protected GitHub environment + `CLOUDFLARE_ACCOUNT_ID` secret). |
     | `IDEA-0455` | 3 | **Clustered -> Packet H1-B** | Ticket-based friend hosting flow (Shape 2: run simple local server, invite friend by iroh ticket/ID with zero central infrastructure). |
     | `IDEA-0483` | 3 | **Clustered -> Packet H1-B** | Journaled host succession protocol moving a world's hosting and registration to a new operator so worlds outlive their first host. |
     | `IDEA-0520` | 2 | **Clustered -> Packet H1-B** | The four-shape hosting contract (solo, friend-by-ticket, community hub, hosted backstop): shape changes are ops events, never app changes. |
     | `IDEA-0521` | 3 | **Clustered -> Packet H1-C** | Capacity honesty for operators: report distance-to-cap (members, storage, fan-out) from measured curves before refusals occur. |
     | `IDEA-0630` | 2 | **Clustered -> Packet H1-B** | 4-shape world graduation/evacuation CLI (`id world migrate`, `id world evacuate`, signed `WorldMoved` petname handoff) and `hosted-worker` `POST /v1/import` parity. |
