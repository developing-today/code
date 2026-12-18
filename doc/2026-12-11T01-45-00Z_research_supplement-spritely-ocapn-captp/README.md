# Supplement — Spritely Goblins, CapTP, and OCapN: Distributed Object Capabilities, Transactional Vats, and Wire Hazards

- **Programme:** ID Research Fan-Out (`developing-today/code#18437`) — research-supplement workstream, tracked by `developing-today/code#21513` (under the no-compile handoff epic `developing-today/code#20785`)
- **Annotates:** Track C record, §3 "Deepened OCAP Interop Architecture: p2panda + Willow + Spritely + ID Spine" — [`doc/2026-12-02T19-30-00Z_research_track-c-graph-query-ocap/README.md`](../2026-12-02T19-30-00Z_research_track-c-graph-query-ocap/README.md)
- **Date (UTC):** `2026-12-11`
- **Method & citation discipline:** Every external claim cites a live-verified URL (all URLs in §6 verified HTTP 200 on `2026-12-11`); inference and design projections are marked explicitly. This supplement **adds** documentation only: it edits no frozen track record, changes no inventory status, and closes nothing.

## 1. Why this supplement exists

Track C §3.1–§3.4 assigns **Spritely Goblins / CapTP / OCapN** to Layer 4 of ID's interop stack ("Live Object Capabilities, Promise Pipelining & Naming") and correctly adopts the standing `#6014` watch posture: _adopt OCapN-inspired semantics natively in Rust over iroh first, and keep Syrup/OCapN wire compatibility behind an opt-in bridge until OCapN 1.0 freezes_. However, Track C §3 summarizes OCapN mostly at the opcode-name level (`op:start-session`, `op:deliver`, `op:gc-exports`, `desc:handoff-give`), leaving three high-consequence engineering realities unexamined:

1. **Spritely Goblins' transactional vat model (actormaps)** — how Goblins achieves atomic rollback and time-travel debugging inside a single vat without locking, and how that compares to ID's pure Roc guest execution.
2. **OCapN's exact wire-level invariants** — why OCapN invented **Syrup** (deterministic canonical serialization), how **Crossed Hellos** resolve simultaneous peer connections, and how **Three-Party Handoffs (3PH)** avoid proxying without leaking authority.
3. **Distributed GC (`op:gc-exports` / `op:gc-answers`) failure modes** — why reference-counted distributed GC leaks cross-machine cycles and allows a malicious peer to pin memory indefinitely unless bounded by leases and quotas.

This supplement grounds Layer 4 in the live OCapN/Spritely specifications and records three annotations (C3–C5) on Track C (continuing from C1–C2 in the companion Earthstar→Willow supplement).

## 2. Extracted useful ideas, history, and purpose

### 2.1 Spritely Institute & Goblins

**History and purpose.** The Spritely Networked Communities Institute (founded by Christine Lemmer-Webber and collaborators, S1) builds decentralized social and virtual-world infrastructure rooted in the E / CapTP object-capability lineage. **Spritely Goblins** (implemented in Guile Scheme and Racket, S2) is its distributed actor-model runtime, explicitly designed for peer-to-peer collaborative spaces where peers are mutually suspicious and networks are high-latency (including Tor Onion Services, S1, S2).

**Core architectural ideas:**

- **Transactional Vats via Functional Actormaps:** Every turn inside a Goblins vat executes against a transactional _actormap_ (a copy-on-write map from actor references to current behavior closures, S2). If an exception occurs partway through a synchronous turn, the entire actormap delta rolls back atomically — no half-mutated local actor state ever escapes, and snapshots of the actormap directly enable time-travel debugging (S2).
- **Synchronous-Within-Vat, Asynchronous-Across-Vats:** Calls (`$`) inside the same vat are synchronous and transactional; calls (`<-`) across vats or across CapTP network boundaries return promises immediately and never block the caller's vat (S2).
- **Netlayer Abstraction:** Goblins decouples CapTP sessions from the underlying transport via pluggable **Netlayers** (Tor Onion Services, Noise, pre-shared/local transports, S7), identifying peers by transport-scoped locators rather than IP addresses or DNS names (S3, S4, S7).

### 2.2 OCapN (Object Capability Network): CapTP, Syrup, and 3-Party Handoffs

**History and purpose.** OCapN is the multi-organization standardization effort (Spritely, Agoric, MetaMask, and collaborators, S3, S4) turning E's CapTP into a language-neutral wire protocol suite: **CapTP**, **Locators**, **Netlayers**, and **Syrup** (S3, S4, S5, S6, S7).

**Load-bearing protocol mechanisms:**

- **Syrup Canonical Serialization (S6):** OCapN requires deterministic, unique byte encodings for every signed structure (handshakes, handoff certificates, sturdyrefs) so two implementations hashing or signing a value always produce identical bytes. Syrup encodes integers, byte strings, UTF-8 strings, booleans, lists, sorted sets, sorted dictionaries (lexicographically ordered by encoded key bytes), and tagged records without ambiguous whitespace or non-canonical map ordering (S6).
- **Crossed Hellos Session Deduplication (S5):** When Peer A and Peer B connect to each other simultaneously over a Netlayer, both send `op:start-session` carrying their session key and signed location. CapTP specifies a deterministic tie-break (comparing session public keys) so both sides keep the same winning connection and abort the duplicate without race deadlocks (S5).
- **Promise Pipelining (`op:deliver` + `desc:answer`, S5):** A sender assigns a numeric `answer-pos` to an in-flight `op:deliver` and immediately pipelines subsequent `op:deliver` frames targeting `desc:answer(answer-pos)`. The receiver resolves the pipeline locally in 1 network round-trip instead of N sequential RTTs (S5).
- **Certified Three-Party Handoffs (3PH, S5):** When Vat A holds a live reference to Vat C and wants to introduce Vat B to Vat C without permanently proxying traffic, A sends B a signed `desc:handoff-give` (naming C's location, B's session key, a `handoff-count`, and a withdrawal gift ID); B connects to C and presents `desc:handoff-receive` (wrapping A's `desc:handoff-give` and signed by B). C verifies both signatures and hands B the direct capability — zero man-in-the-middle proxying and single-use replay protection via `handoff-count` (S5).

## 3. Mistakes, failure modes, and operational limits

1. **Cross-Machine Reference Cycles Leak Forever Under `op:gc-exports`:** CapTP's distributed GC (`op:gc-exports` / `op:gc-answers`, S5) is reference-count-based across session tables. It cleanly reclaims acyclic object graphs, but if Vat A exports an object holding a live ref on Vat B that in turn holds a live ref back on Vat A, neither side's reference count ever drops to zero until the session drops.
2. **Untrusted-Peer Export-Table Starvation (Memory DoS):** In a mutually suspicious P2P network or public hub, a malicious peer can simply _refuse_ to send `op:gc-exports` for live query handles or world facets it received, pinning server-side export-table entries and backing actors indefinitely unless every exported handle carries a bounded lease (Track A §4.6) and per-session export-table ceiling.
3. **Ephemeral Live References vs. Offline-First Reconnection:** CapTP live references (`desc:import-object`) die whenever a session partitions or restarts (S5). Re-establishing state after a laptop sleeps requires re-redeeming a **SturdyRef** (or replaying a persistent signed journal) — meaning CapTP alone cannot replace persistent signed capability chains (`IdCapChain` / Meadowcap) or append-only logs (`p2panda`).
4. **Pre-Standardization Spec Drift:** OCapN's `CapTP Specification.md`, `Netlayers.md`, and `Syrup` remain living drafts under active revision (S3, S5, S7); wire-level field names and cryptographic suite identifiers have shifted across revisions, confirming `#6014`'s decision not to hard-code OCapN wire framing into ID's core crates prematurely.
5. **Syrup vs. Postcard/CBOR Dual-Canonicalization Risk:** Supporting both ID's `#5808` deterministic postcard/CBOR framing and OCapN's Syrup framing inside the same verification path risks parser-differential bugs unless the Syrup bridge terminates strictly at the outer gateway boundary and translates into a single canonical `IdCapChain` before admission.

## 4. Potential use and concrete consequences for the ID stack

1. **Cap Every Exported Live Handle with Both a Lease and a Per-Session Ceiling:** Any `/id-captp/1` or `GraphSub` live handle exported by an ID hub MUST enforce a hard `MAX_EXPORTS_PER_SESSION` cap and attach a Jini-style `LeaseToken` (Track A §4.6). Do not rely on `op:gc-exports` from untrusted peers to free hub RAM.
2. **Adopt Deterministic Crossed-Hellos Tie-Breaking in `id-sync` / `/id-captp/1`:** When two iroh peers dial each other concurrently, use CapTP's deterministic public-key ordering tie-break (S5) to collapse duplicate bidirectional sessions cleanly instead of keeping two redundant sync streams open.
3. **Adopt 3-Party Handoff Certificates for Friend-to-Friend World Invites:** When Alice introduces Bob to Carol's hosted world (`#5751`), a 3PH-style signed pair (`handoff-give` signed by Alice over an attenuated `IdCapChain` + `handoff-receive` signed by Bob with a single-use `handoff-count`) eliminates Alice as a permanent proxy while preserving cryptographic proof of who introduced whom.
4. **Preserve Goblins' Transactional-Turn Discipline in Roc World Hosts:** ID's pure Roc world reducers (`(State, Event) -> (State, Effects)`) already mirror Goblins' transactional actormap property (no partial mutation on failure; trivial snapshot/time-travel replay, Track I §1). Keep any future stateful host actors (e.g., `GraphSub` routers) strictly turn-atomic so a failing subscription handler cannot leave half-updated capability filters.
5. **Isolate Any Future Syrup Bridge at the Edge:** Keep ID's native wire protocol strictly on `#5808` minimal-varint postcard / canonical CBOR; treat OCapN Syrup (S6) solely as an external edge-bridge encoding that decodes and re-verifies into `IdCapChain` at admission.

## 5. Annotations on Track C

- **C3 — Track C §3.2 cites `op:gc-exports` / `op:gc-answers` without flagging distributed GC cycle leaks or untrusted-peer table pinning.** Reference-counted CapTP GC cannot collect cross-peer cycles and trusts the remote peer to release exports. Layer 4 in Track C §3.2 MUST pair live handles with Track A's bounded leases and per-session export ceilings so a malicious or stalled peer cannot OOM a 1,000-user hub.
- **C4 — Track C §3.1 lists Spritely Goblins in the header and table but does not capture Goblins' transactional actormap model.** The actormap commit/rollback invariant is the cleanest deployed precedent for combining object capabilities with deterministic time-travel debugging (cross-linking Track C §3 to Track I §1 `IDEA-0456`).
- **C5 — Track C §3.4 allows Syrup or canonical CBOR over OCapN Netlayers without noting the dual-canonicalization boundary.** To prevent signature/parser differentials, Track C §3.4 should require Syrup to terminate strictly at the opt-in OCapN bridge rather than entering `id-core` admission verification directly.

## 6. Sources (all live-verified HTTP 200 on `2026-12-11`)

- S1 — Spritely Networked Communities Institute (mission, decentralized OCAP stack, Tor/P2P focus): https://spritely.institute/
- S2 — Spritely Goblins overview (transactional vats, actormaps, time-travel, Guile/Racket actor model): https://spritely.institute/goblins/
- S3 — OCapN specification repository (`ocapn/ocapn`, Apache-2.0): https://github.com/ocapn/ocapn
- S4 — OCapN project site (standardization working group, architecture overview): https://ocapn.org/
- S5 — OCapN Draft CapTP Specification (`op:start-session`, Crossed Hellos, `op:deliver`, `desc:answer` promise pipelining, `op:gc-exports`/`op:gc-answers`, `desc:handoff-give`/`desc:handoff-receive`): https://github.com/ocapn/ocapn/blob/main/draft-specifications/CapTP%20Specification.md
- S6 — OCapN Syrup canonical serialization specification (`ocapn/syrup`): https://github.com/ocapn/syrup
- S7 — OCapN Draft Netlayers Specification (Tor Onion Services, Noise, transport abstraction): https://github.com/ocapn/ocapn/blob/main/draft-specifications/Netlayers.md
- Internal — Track C record §3 (annotated text, frozen 2026-12-02): [`../2026-12-02T19-30-00Z_research_track-c-graph-query-ocap/README.md`](../2026-12-02T19-30-00Z_research_track-c-graph-query-ocap/README.md); companion supplement [`../2026-12-09T17-31-00Z_research_supplement-earthstar-to-willow/README.md`](../2026-12-09T17-31-00Z_research_supplement-earthstar-to-willow/README.md) (annotations C1–C2).
