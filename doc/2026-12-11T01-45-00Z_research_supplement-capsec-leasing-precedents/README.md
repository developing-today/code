# Supplement — Capability-Security & Distributed Leasing Operational Precedents: KeyKOS, E, and Jini

- **Programme:** ID Research Fan-Out (`developing-today/code#18437`) — research-supplement workstream, tracked by `developing-today/code#21513` (under the no-compile handoff epic `developing-today/code#20785`)
- **Annotates:** Track A record, §4.5–4.6 ("Jini" & "Mandatory Deep Architectural Evaluation: Jini Distributed Leasing Applied to ID") and §5.6A–B ("The Capability-Security Lineage: KeyKOS, E, and Joule") — [`doc/2026-12-02T19-30-00Z_research_track-a-history-prior-art/README.md`](../2026-12-02T19-30-00Z_research_track-a-history-prior-art/README.md)
- **Date (UTC):** `2026-12-11`
- **Method & citation discipline:** Every external claim cites a live-verified URL (all URLs in §6 verified HTTP 200 on `2026-12-11`); inference and design projections are marked explicitly. This supplement **adds** documentation only: it edits no frozen track record, changes no inventory status, and closes nothing.

## 1. Why this supplement exists

Track A §4.5–4.6 and §5.6A–B make two strong architectural bets for ID: (1) adopt Jini's distributed leasing (`Lease.DURATION`, `LeaseMap`, `LeaseRenewalService`) as a unified expiry primitive (`IDEA-TA-01`), and (2) inherit KeyKOS's Factory discreetness verification (`IDEA-TA-03`) and E's Membrane pattern (`IDEA-TA-04`) for transitive revocation and confinement. The track record summarizes the positive mechanisms well, but it leaves out two things an implementer needs before writing `id-lease` or `id-caps` membranes:

1. **KeyKOS's resource-accounting primitives (Meters and Space Banks)** — Track A §5.6A covers KeyKOS's Factory/Sense-Key confinement and dual-disk checkpointing, yet omits how KeyKOS bound CPU and storage exhaustion via revocable, hierarchical resource capabilities.
2. **Deployed failure modes of Jini and E membranes** — where Jini's multicast discovery, codebase mobile-code servers, and lease-renewal storms actually broke in production, and where E's membrane pattern stops protecting against data that already crossed the boundary.

This supplement supplies that operational record and records three targeted annotations (A1–A3) on Track A.

## 2. Extracted useful ideas, history, and purpose

### 2.1 KeyKOS (Tymshare / Key Logic, 1983–1988; CapROS lineage)

**History and purpose.** KeyKOS was a commercial microkernel operating system designed by Norm Hardy and colleagues at Tymshare to run mutually untrusting customer workloads on shared IBM 370 hardware with strict fault and security isolation (S1, S2). Unlike Unix or capability-bolt-on systems, every kernel-mediated interaction — memory pages, CPU scheduling, storage allocation, and IPC — was mediated exclusively by unforgeable kernel capabilities ("keys") (S1).

**Two ideas Track A §5.6A omitted that matter directly to ID:**

- **Hierarchical Meters (CPU) and Space Banks (Storage) as Capabilities:** In KeyKOS, a domain cannot burn CPU cycles or allocate disk pages ambiently. Every domain runs under a **Meter** key (a revocable tree of CPU time budgets) and allocates persistent pages from a **Space Bank** key (a revocable storage quota) (S1). Destroying a Space Bank reclaims every page allocated from it atomically without walking application data structures; revoking a Meter freezes an entire subtree of runaway domains immediately.
- **Explicit Distinction Between Confinement and Revocation:** KeyKOS's **Factory** proved _confinement_ (a freshly spawned domain holds no write/exfiltration keys outside a declared set, S1), while **Forwarder / Red Segment** keys provided _revocation_ (interposing an indirection node whose target can be severed). Confinement prevents initial leakage; revocation cuts future authority.

### 2.2 The E Language & CapTP (Mark Miller et al., Electric Communities / ERights, 1997–2006)

**History and purpose.** E grew out of Electric Communities' attempt to build decentralized virtual worlds (the successor lineage to Habitat) where strangers could run interactive objects together without a trusted central referee (S3, S4). Mark Miller's 2006 dissertation _Robust Composition_ formalized E's object-capability security model, demonstrating why ACLs fail under delegation (the Confused Deputy) and why object capabilities compose cleanly across trust boundaries (S4, S5).

**Core operational primitives:**

- **Communicating Event-Loop Vats:** Each vat owns a single-threaded event loop and heap; inter-vat calls are strictly asynchronous eventual sends (`<-`), eliminating shared-memory data races and re-entrancy hazards (plan interference) across untrusted objects (S3, S4).
- **Membranes for Transitive Revocation:** A Membrane wraps every object crossing a boundary in a revocable caretaker proxy; any new object passed _through_ a wrapped object is recursively wrapped in the same membrane, so flipping one revocation switch severs the entire transitive graph of capabilities exchanged across that boundary (S4).
- **Granovetter Introduction & Sealer/Unsealer:** Rights amplification (analogous to public-key envelopes inside a single vat) allows two untrusted parties to cooperate via a trusted introducer without exposing raw internals (S4).

### 2.3 Sun Jini / Apache River (Waldo, Wollrath, Scheifler et al., 1998–present)

**History and purpose.** Jini was designed around Jim Waldo et al.'s thesis that distributed computing cannot mask partial failure, network partitions, or unbounded latency. Its **Distributed Leasing Specification** (`LE.1`–`LE.4`, S6) and **Lease Renewal Service Specification** (`LR.1`–`LR.4`, S8) made time-bounded resource grants the default across service registration, event listeners, and distributed state (S6, S7, S8).

**Key mechanism details beyond Track A §4.5:**

- **Grantor-Capped Duration & Renewal Rejection (`LE.2.1`–`LE.2.2`):** Lease renewal is never guaranteed; a grantor may shorten a requested duration or deny renewal outright (`LeaseDeniedException`), making revocation-by-non-renewal a normal protocol path rather than an exceptional error (S6).
- **Lease Renewal Service (`LeaseRenewalSet`, S8):** A delegated renewal service manages a _set_ of leases under its own outer lease, emitting `RenewalFailureEvent` when a grantor denies renewal and `ExpirationWarningEvent` before the outer set lease expires — preventing silent abandonment when a sleeping client fails to return (S8).

## 3. Mistakes, failure modes, and operational limits

1. **Jini Multicast Discovery & Codebase Fragility:** In real enterprise and WAN networks, Jini's UDP multicast discovery failed across routed VLANs, firewalls, and NAT boundaries, forcing operators back to static unicast lookup locators (S7). Worse, Jini's mobile-code service proxies depended on HTTP codebase servers staying reachable whenever a client deserialized a proxy — if the service's codebase URL went offline or served mismatched bytecode, clients failed with classloading errors even when the service itself was up.
2. **Lease-Renewal Storms on Hub Restart:** When a central lookup service or hub restarts with thousands of active clients holding synchronized short leases, clients can stampede renewal RPCs simultaneously. Even with `LeaseMap` batching (S6), grantors must jitter granted durations (`granted_ttl_ms`) so expirations spread evenly across time.
3. **E Membranes Cannot Un-Read Already-Copied Data:** A Membrane revokes _future_ invocations on wrapped objects cleanly (S4), but any pure value (bytes, strings, decrypted graph records) already read across the membrane before revocation remains in the recipient's local memory. Similarly, if an untrusted guest caches a side-effect outside the membrane, revocation stops new calls but does not roll back external side effects.
4. **KeyKOS Confinement vs. Covert Timing Channels:** KeyKOS's Factory discreetness check blocks overt storage/IPC channels cleanly, but covert timing channels (modulating CPU/cache usage observed by a colluding domain) remain physically hard to eliminate on shared multi-tenant hosts (S1, S2).
5. **KeyKOS Whole-RAM Persistence Doesn't Merge Across Peers:** Single-level store checkpointing solves local crash recovery (S1) but cannot reconcile concurrent edits from two offline peers — validating ID's separation of signed causal journals (Track B §5) from ephemeral session checkpoints.

## 4. Potential use and concrete consequences for the ID stack

1. **Bind `QuotaCap` (Track I §4) to KeyKOS Space-Bank & Meter Semantics:** Instead of treating storage/CPU quotas as global admin-table config rows, model a world's or guest's resource budget as a revocable, attenuatable capability (`SpaceBankCap` for blob/journal bytes; `MeterCap` for WASM fuel/ticks). Revoking a guest's `SpaceBankCap` lets a hub reclaim ephemeral scratch blobs in O(1) ownership lookup without scanning every user table.
2. **Add Jittered `granted_ttl_ms` to `id-lease` (`IDEA-TA-01`):** Require grantors in `id-lease` to apply deterministic or bounded random jitter (e.g., ±10% `[Speculation]`) to `granted_ttl_ms` on `RenewBatch` replies so 1,000-user hubs do not suffer synchronized renewal storms after reconnect or failover.
3. **Pair `LeaseRenewalService` Delegated Renewal with Explicit Failure Events:** When a sleeping personal node delegates namespace/discovery lease renewal to a friend's relay (`id-sync/src/relay_gate.rs`), emit signed `RenewalFailure` / `OuterLeaseExpiring` notices (following Jini `LR.2`, S8) into the owner's offline mailbox so the owner learns immediately upon reconnect if a relay dropped a registration.
4. **Content-Address All Mobile Code (Avoid Jini's Codebase-URL Trap):** Never resolve guest/proxy code via mutable runtime HTTP URLs. ID's content-addressed signed `.idpb` / BLAKE3 WASM bundles already avoid Jini's codebase-availability and classloader-drift failures; preserve that invariant strictly when adding any remote presenter or bridge proxy.
5. **State Membrane Revocation Limits Honestly in UX (`#12921` / `#14050`):** When a user revokes a Membrane/grant on a running world or agent, surface clearly that _future_ capability calls are severed immediately (plus lease non-renewal), whereas data already disclosed to that guest before revocation cannot be un-read.

## 5. Annotations on Track A

- **A1 — Track A §5.6A omits KeyKOS Meters and Space Banks.** Track A §5.6A highlights KeyKOS's Factory discreetness check (`IDEA-TA-03`) and dual-disk checkpointing, but omits KeyKOS's Meters (CPU) and Space Banks (storage) — the exact capability-native resource-accounting primitives that connect Track A to Track I §4 (`QuotaCap`). This supplement supplies that link; `IDEA-TA-03` stands and is strengthened by pairing confinement with revocable resource budgets.
- **A2 — Track A §4.5–4.6 omits Jini's operational failure modes (renewal storms, multicast/NAT limits, codebase-URL fragility).** Track A §4.6's `LeaseToken` + `LeaseMap` design is sound, but an implementation targeting 1,000-user hubs needs grantor-side TTL jitter and Jini `LR.2`-style `RenewalFailure`/`OuterLeaseExpiring` reporting to avoid synchronized thundering herds and silent delegated-renewal expiry.
- **A3 — Track A §5.6B treats E Membranes as complete transitive revocation without stating the already-disclosed-data boundary.** Membranes sever all future transitive capability invocations atomically, which closes `#5989`'s live-handle revocation gap, but Track A should note (matching Track C §3.3's CAP/FLP honesty) that already-read plaintext and already-emitted external side effects cannot be recalled by a membrane flip.

## 6. Sources (all live-verified HTTP 200 on `2026-12-11`)

- S1 — Norm Hardy, _KeyKOS Architecture_ archive (`cap-lore.com` — keys, domains, Factories, Meters, Space Banks, checkpointing): http://www.cap-lore.com/CapTheory/KK/
- S2 — KeyKOS overview and CapROS lineage reference: https://en.wikipedia.org/wiki/KeyKOS
- S3 — ERights.org (_E: Open Source Distributed Capabilities_ — vats, eventual sends, CapTP): http://www.erights.org/
- S4 — Mark S. Miller (2006), _Robust Composition: Towards a Unified Approach to Access Control and Concurrency Control_ (PhD dissertation, Johns Hopkins University — object capabilities, Membranes, Granovetter introducer, vats): http://www.erights.org/talks/thesis/
- S5 — Tyler Close / Mark Miller et al., _Capability Myths Demolished_ / _ACLs Don't_ (Confused Deputy and delegation analysis): https://waterken.sourceforge.net/aclsdont/current.pdf
- S6 — Apache River (Sun Jini), _Jini Distributed Leasing Specification_ (`LE.1`–`LE.4`: `Lease.DURATION`, `Lease.ABSOLUTE`, `LeaseMap`, renewal/cancellation): https://river.apache.org/release-doc/current/specs/html/lease-spec.html
- S7 — Apache River (Sun Jini), _Jini Architecture Specification_ (discovery, lookup, mobile-code proxies, distributed failure model): https://river.apache.org/release-doc/current/specs/html/jini-spec.html
- S8 — Apache River (Sun Jini), _Jini Lease Renewal Service Specification_ (`LR.1`–`LR.4`: `LeaseRenewalSet`, `RenewalFailureEvent`, `ExpirationWarningEvent`): https://river.apache.org/release-doc/current/specs/html/lrs-spec.html
- Internal — Track A record §4.5–4.6 & §5.6A–B (annotated text, frozen 2026-12-02): [`../2026-12-02T19-30-00Z_research_track-a-history-prior-art/README.md`](../2026-12-02T19-30-00Z_research_track-a-history-prior-art/README.md)
