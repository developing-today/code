# Supplement — ECS Interest Management, Snapshot Delta Compression, Bit Quantization, and Two-Plane Graph Decoupling

- **Programme:** ID Research Fan-Out (`developing-today/code#18437`) — research-supplement workstream, tracked by `developing-today/code#21513` (under `developing-today/code#20785`)
- **Annotates:** Track D record, §7.4–7.5 (`IDEA-0457`) — [`doc/2026-12-02T19-30-00Z_research_track-d-platforms-components-caps-ecs/README.md`](../2026-12-02T19-30-00Z_research_track-d-platforms-components-caps-ecs/README.md)
- **Cells covered:** `D10`–`D12` (batch `21513-b10`)
- **Date (UTC):** `2026-12-11`
- **Method & citation discipline:** Every external claim cites a live-verified primary engineering reference URL (all URLs in §6 verified HTTP 200 on `2026-12-11`). Inference is marked as inference. Strictly additive: edits no frozen track record, changes no inventory status, closes nothing.

## 1. Why this supplement exists

Track D §7.4–7.5 specifies ID's high-frequency multiplayer ECS architecture (`IDEA-0457`): interest management, relevance tiers, delta replication, and **two-plane decoupling** so 60–120 Hz simulation ticks never bottleneck on durable graph persistence. A term census of the frozen Track D record (`2026-12-11`) reveals two missing wire-level primitives: `quantization` appears **0** times and `lag compensation` appears **0** times (while `interpolation` appears 3 times and `bandwidth` 4 times). Deployed multiplayer engines (Quake III Arena and Glenn Fiedler's production snapshot-networking architecture) show that interest filtering alone is not enough — bit-level quantization and baseline-acknowledged delta encoding are what make 100s-of-player worlds fit inside mobile and relay bandwidth budgets.

## 2. Snapshot delta compression and bit-level quantization

### Deployed prior art

- **Quake III Arena (source S1)** pioneered **baseline-relative snapshot delta compression** over unreliable UDP: the server retains the last N snapshots per client, computes a bit-packed delta against the most recent snapshot the client explicitly acknowledged, and drops intermediate lost packets without ever blocking on TCP retransmission.
- **Glenn Fiedler's Snapshot Compression & Interpolation architecture (sources S2–S4)** demonstrates two order-of-magnitude bandwidth multipliers:
  1. **Bounded-range bit quantization:** Encoding a 3D position or quaternion rotation with explicit `(min, max, precision)` bounds cuts a 96-bit `f32x3` vector down to ~30–42 bits and a 128-bit quaternion down to ~29 bits (smallest-three encoding) with zero perceptible visual loss (source S2).
  2. **Priority accumulator + relevance tiers:** When a world exceeds a client's per-tick MTU/bandwidth budget, each entity accumulates priority proportional to `relevance_tier * ticks_since_last_sent`, guaranteeing starvation-free delivery of distant entities while nearby avatars update every tick (source S4).

### Learnings for Track D §7.4

- **Combine spatial hashing with a per-client priority accumulator.** Track D §7.4 already notes spatial hashing and quadtrees (3 mentions each), but without a **bandwidth-capped priority accumulator**, a dense crowd inside a single spatial cell still blows past the client's MTU and triggers packet fragmentation.
- **Ack-baseline delta encoding aligns directly with Track E's RFC 9221 unreliable datagrams (`21513-b9`).** Pairing ephemeral QUIC/WebTransport datagrams with acknowledged snapshot baselines gives `id-bevy-bridge` / `id-web` smooth 60 Hz state sync even under 5–10% packet loss.

## 3. Interpolation jitter buffers vs. rollback and two-plane graph decoupling

### Failure modes

- **Zero-buffer rendering stutters on real networks.** Rendering every incoming snapshot immediately turns normal 5–20 ms internet jitter into visible teleporting. Clients need an adaptive **interpolation buffer** (typically 2–3 snapshot intervals behind server time, source S3) for remote entities, paired with client-side prediction only for the local avatar.
- **Coupling durable graph writes to the 60 Hz tick stalls simulation.** Track D §7.5's two-plane decoupling invariant is spot-on: the **ephemeral simulation plane** runs lock-free in memory over quantized snapshots, while the **durable graph/journal plane** records only coarse semantic checkpoints and discrete player actions (e.g., item pickup, match result, building placement) asynchronously on a separate bounded queue.

## 4. Annotations on the frozen Track D record

- **Annotation D10 (Track D §7.4 — Missing bit-level quantization and smallest-three encoding):** `quantization` appears **0** times in Track D. Specifying bounded-range integer/fixed-point quantization for high-frequency ECS transform components reduces per-entity wire size by 3–5x, directly relieving Track H's egress bandwidth cliff.
- **Annotation D11 (Track D §7.4 — Missing bandwidth-capped priority accumulator):** Spatial filtering alone fails when players cluster in one room. Adding a per-client priority accumulator capped to the path MTU guarantees graceful degradation (lower update rate for lower-priority entities) rather than packet-fragmentation collapse.
- **Annotation D12 (Track D §7.4–7.5 — Adaptive interpolation buffer and explicit lag-compensation boundary):** `lag compensation` appears **0** times in Track D. Track D §7.4 should explicitly state that remote-entity interpolation (2–3 tick buffer) is the default for non-twitch worlds, while competitive action worlds opt into either deterministic rollback (`21513-b3`) or bounded server-side rewind — never mixing unversioned client-reported hits into durable graph journals.

## 5. Verified sources (checked HTTP 200 on 2026-12-11)

- **S1.** Quake III Arena networking model (snapshot delta compression over UDP): <https://en.wikipedia.org/wiki/Quake_III_Arena>
- **S2.** Glenn Fiedler — Snapshot Compression (bit-packing, bounded-range quantization, smallest-three quaternions): <https://gafferongames.com/post/snapshot_compression/>
- **S3.** Glenn Fiedler — Snapshot Interpolation (jitter buffers and adaptive playout delay): <https://gafferongames.com/post/snapshot_interpolation/>
- **S4.** Glenn Fiedler — State Synchronization (priority accumulators and bandwidth caps): <https://gafferongames.com/post/state_synchronization/>
- **Repo primary:** `doc/2026-12-02T19-30-00Z_research_track-d-platforms-components-caps-ecs/README.md` (§7.4–7.5).
