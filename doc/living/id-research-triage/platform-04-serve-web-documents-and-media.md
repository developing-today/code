# Research-Inventory Triage — Platform & Language Part 4: `id serve` Web Hosting, Documents, & Media

- **Snapshot commit**: `2ef13b9bbc30f240ab01d0cdcf7c272167e92957`
- **Generated (UTC)**: `2026-12-09T23:07:08Z`
- **Tracking**: Refs #20788, Refs #18437, Refs #20785
- **Scope**: 16 un-issued `platform-and-language` entries from `pkgs/id/book/research/idea-inventory.toml` (`IDEA-0289`, `IDEA-0290`, `IDEA-0293`, `IDEA-0299`, `IDEA-0314`, `IDEA-0317`, `IDEA-0318`, `IDEA-0320`, `IDEA-0321`, `IDEA-0322`, `IDEA-0324`, `IDEA-0328`, `IDEA-0329`, `IDEA-0334`, `IDEA-0335`, `IDEA-0605`).
- **Dedupe evidence**: Checked live open GitHub issues (`#21555`, `#2146`, `#7569`, `#1794`, `#5800`) and `pkgs/id/book/research/idea-inventory.toml`.
- **Producer verification**: `compiled_by_producer: false` (`statically_audited_only`).

## 1. Entry Accounting Table (16 Entries)

| Entry ID    | Tier | Disposition                  | Target Packet / Existing Issue / Reason                                                                                          |
| ----------- | ---- | ---------------------------- | -------------------------------------------------------------------------------------------------------------------------------- |
| `IDEA-0289` | 3    | **Clustered -> Packet P4-C** | Document events written from ProseMirror live collab snapshots on explicit save and idle close.                                  |
| `IDEA-0290` | 3    | **Clustered -> Packet P4-C** | Represent documents as a session frame pair for web/CLI parity.                                                                  |
| `IDEA-0293` | 3    | **Clustered -> Packet P4-E** | Ephemeral live data (presence, cursors, media) with intermittent-signature chains and explicit weaker guarantee.                 |
| `IDEA-0299` | 3    | **Clustered -> Packet P4-C** | Focus preservation across view refreshes and stale-activation rejection fixture.                                                 |
| `IDEA-0314` | 3    | **Clustered -> Packet P4-E** | P2P media topology: direct mesh for small groups, member acting as selective forwarder (SFU) at scale.                           |
| `IDEA-0317` | 3    | **Clustered -> Packet P4-C** | Pinned-quote branching fixture (pinned revision offsets never silently retargeted across forks).                                 |
| `IDEA-0318` | 3    | **Clustered -> Packet P4-C** | Resolve `presence.set` MCP tool mismatch (pinned in v1 list but refused with `NoFrameMapping`, WEB-13).                          |
| `IDEA-0320` | 3    | **Clustered -> Packet P4-A** | Programs as websites in `id serve` (`#2146`): web listener bindings and dynamic publication runtime.                             |
| `IDEA-0321` | 3    | **Clustered -> Packet P4-A** | Proper read-only web view page at `/view/*name` (replacing redirect-to-editor stub).                                             |
| `IDEA-0322` | 3    | **Clustered -> Packet P4-A** | Publications slice 3: live-listener wiring, operator meta-protocol control surface, and CLI `publish`/`unpublish`/`list`.        |
| `IDEA-0324` | 3    | **Clustered -> Packet P4-B** | Receiving-side serving caps for public shares (`#5800 §5`) enforced at snapshot-chunk and update boundaries.                     |
| `IDEA-0328` | 3    | **Clustered -> Packet P4-D** | IIIF-style rendition recipe contract (source version, upright crop, dimensions, color/alpha, transform revision; never a grant). |
| `IDEA-0329` | 3    | **Clustered -> Packet P4-A** | Route `id serve` web-binding content targets (`#2146` carried/validated in phase 1, not yet routed).                             |
| `IDEA-0334` | 3    | **Clustered -> Packet P4-B** | Serve-proxy later slices (`#7569`): broker-side stream mapping, priority scheduling, typed `PING` keepalive, resumption.         |
| `IDEA-0335` | 3    | **Clustered -> Packet P4-B** | Server-to-server file sending (`#1794`).                                                                                         |
| `IDEA-0605` | 3    | **Deduped -> open `#21555`** | Bidirectional website equivalents (SSG/SPA ingestion tiers + public-anonymous ID web serving) is verbatim `#21555`.              |

## 2. Issue-Ready Packets

### Packet P4-A: `id serve` programs-as-websites runtime, publications slice 3, content-target routing, and read-only `/view/*name`

- **Proposed title**: `feat(id-serve): complete publications slice 3, route #2146 web-binding content targets, and implement read-only /view/*name page`
- **Covers**: `IDEA-0320`, `IDEA-0322`, `IDEA-0329`, `IDEA-0321`
- **Problem statement**: `id serve` validates `#2146` web-binding content targets without routing them, lacks live-listener publication wiring and CLI `publish`/`unpublish`/`list` controls, and redirects `/view/*name` to the editor instead of rendering a read-only view.
- **Acceptance criteria**:
  1. Route `#2146` web-binding content targets and wire the publication registry to live listeners plus CLI `publish`/`unpublish`/`list`.
  2. Replace the `/view/*name` redirect stub with a dedicated read-only web view page.

### Packet P4-B: Serve-proxy later slices (`#7569`), server-to-server file sending (`#1794`), and receiving-side share caps (`#5800 §5`)

- **Proposed title**: `feat(id-serve,id-sync): add serve-proxy scheduling/keepalive/resumption (#7569), server-to-server send (#1794), and #5800 §5 receiving caps`
- **Covers**: `IDEA-0334`, `IDEA-0335`, `IDEA-0324`
- **Problem statement**: Serve-proxy needs broker stream mapping, priority scheduling, typed `PING` keepalive, and resumption; servers lack direct server-to-server file transfer (`#1794`); and public-share readers need `#5800 §5` receiving-side caps at chunk/update boundaries.
- **Acceptance criteria**:
  1. Implement serve-proxy stream mapping, priority scheduling, `PING` keepalive, and resumption tests.
  2. Add server-to-server file transfer and enforce reader-side snapshot-chunk/update serving caps.

### Packet P4-C: Document session-frame parity, snapshot events, branching/focus fixtures, and `presence.set` MCP resolution

- **Proposed title**: `feat(id-web,id-cli): unify document session-frame parity, emit collab snapshot events, add quote/focus fixtures, and resolve presence.set`
- **Covers**: `IDEA-0289`, `IDEA-0290`, `IDEA-0317`, `IDEA-0299`, `IDEA-0318`
- **Problem statement**: Web and CLI need a shared document session-frame model writing signed snapshot events on save/idle-close, conformance fixtures for pinned-quote branching and focus/stale-activation safety, and resolution of the uncallable `presence.set` MCP tool (WEB-13).
- **Acceptance criteria**:
  1. Unify document session frame pairs and emit signed snapshot events from ProseMirror collab on save and idle close.
  2. Add pinned-quote branching and focus/stale-activation fixtures; remove or wire `presence.set` in the MCP bridge.

### Packet P4-D: IIIF-style rendition recipe contract

- **Proposed title**: `feat(id-store): define IIIF-style rendition recipe contract for content-addressed media derivatives`
- **Covers**: `IDEA-0328`
- **Problem statement**: Image/media derivatives need deterministic addressing by source version, upright crop, dimensions, color/alpha policy, and transform revision without conflating rendition selection with authorization grants.
- **Acceptance criteria**:
  1. Specify the rendition recipe schema and enforce that rendition selectors never confer read grants.

### Packet P4-E: Intermittent-signature live streams and mesh-to-SFU P2P media scaling

- **Proposed title**: `design(id-sync,media): specify intermittent-signature ephemeral live chains and mesh-to-member-SFU P2P media scaling`
- **Covers**: `IDEA-0293`, `IDEA-0314`
- **Problem statement**: High-rate ephemeral streams (presence, cursors, voice/video/screen-share) cannot afford per-frame chained signatures or full mesh fan-out at larger group sizes.
- **Acceptance criteria**:
  1. Specify intermittent-signature chain guarantees for ephemeral live data.
  2. Specify small-group direct mesh with member-hosted selective forwarder escalation for larger groups.
     | Entry ID | Tier | Disposition | Target Packet / Existing Issue / Reason |
     | --- | --- | --- | --- |
     | `IDEA-0289` | 3 | **Clustered -> Packet P4-C** | Document events written from ProseMirror live collab snapshots on explicit save and idle close. |
     | `IDEA-0290` | 3 | **Clustered -> Packet P4-C** | Represent documents as a session frame pair for web/CLI parity. |
     | `IDEA-0293` | 3 | **Clustered -> Packet P4-E** | Ephemeral live data (presence, cursors, media) with intermittent-signature chains and explicit weaker guarantee. |
     | `IDEA-0299` | 3 | **Clustered -> Packet P4-C** | Focus preservation across view refreshes and stale-activation rejection fixture. |
     | `IDEA-0314` | 3 | **Clustered -> Packet P4-E** | P2P media topology: direct mesh for small groups, member acting as selective forwarder (SFU) at scale. |
     | `IDEA-0317` | 3 | **Clustered -> Packet P4-C** | Pinned-quote branching fixture (pinned revision offsets never silently retargeted across forks). |
     | `IDEA-0318` | 3 | **Clustered -> Packet P4-C** | Resolve `presence.set` MCP tool mismatch (pinned in v1 list but refused with `NoFrameMapping`, WEB-13). |
     | `IDEA-0320` | 3 | **Clustered -> Packet P4-A** | Programs as websites in `id serve` (`#2146`): web listener bindings and dynamic publication runtime. |
     | `IDEA-0321` | 3 | **Clustered -> Packet P4-A** | Proper read-only web view page at `/view/*name` (replacing redirect-to-editor stub). |
     | `IDEA-0322` | 3 | **Clustered -> Packet P4-A** | Publications slice 3: live-listener wiring, operator meta-protocol control surface, and CLI `publish`/`unpublish`/`list`. |
     | `IDEA-0324` | 3 | **Clustered -> Packet P4-B** | Receiving-side serving caps for public shares (`#5800 §5`) enforced at snapshot-chunk and update boundaries. |
     | `IDEA-0328` | 3 | **Clustered -> Packet P4-D** | IIIF-style rendition recipe contract (source version, upright crop, dimensions, color/alpha, transform revision; never a grant). |
     | `IDEA-0329` | 3 | **Clustered -> Packet P4-A** | Route `id serve` web-binding content targets (`#2146` carried/validated in phase 1, not yet routed). |
     | `IDEA-0334` | 3 | **Clustered -> Packet P4-B** | Serve-proxy later slices (`#7569`): broker-side stream mapping, priority scheduling, typed `PING` keepalive, resumption. |
     | `IDEA-0335` | 3 | **Clustered -> Packet P4-B** | Server-to-server file sending (`#1794`). |
     | `IDEA-0605` | 3 | **Deduped -> open `#21555`** | Bidirectional website equivalents (SSG/SPA ingestion tiers + public-anonymous ID web serving) is verbatim `#21555`. |
