# Design: id-sync hosted/native bridge semantics and Workers rendezvous/relay with self-host parity

- Date: 2026-12-16
- Status: **specification record.** It states, as one normative contract, the
  sync semantics across the hosted (HTTPS/WebSocket) and native (Iroh/QUIC)
  editions and the interface a Workers rendezvous/relay and its self-hosted
  equivalent must both serve. It changes no code. Where the contract is
  already implemented, the section names the implementing file so the
  contract and the code can be checked against each other.
- Issue: #22862 (from research packet #20788, item 13). Covers IDEA-0089
  (issue #22143) and IDEA-0090 (issue #22144).
- Sources this record consolidates (it re-decides nothing they settled):
  - `doc/2026-10-29T11-27-00Z_investigation_bridge_semantics_hosted_native/`
    (the bridge investigation, #2058), cited below as **BS**.
  - `doc/2026-11-05T15-10-00Z_design_cloudflare_workers_rendezvous_relay.md`
    (#5794), cited as **WR**.
  - `doc/2026-11-10_rendezvous_discovery_udp_denied_design.md` (#5793),
    cited as **RD**.
  - `doc/2026-11-01_design_id2046.md` (serverless edition v1), cited as
    **SE**.
  - `doc/2026-11-08T11-08-53Z_design_id5813_relay_proxy_protocol/` (relay
    service boundary), cited as **RP**.

## Why one record

BS and WR were written a week apart for different parents and never cross
reference each other, yet they meet at one seam: a hosted user's data has to
reach their native nodes, and a native node behind UDP-denied egress has to
be found and reached. Since then the bridge has been built on both legs
(`pkgs/id/hosted-worker/src/bridge-*.ts`, `pkgs/id/crates/id-sync/src/bridge.rs`
and `bridge_http.rs`) and the transport advertisement has been built on the
client side (`pkgs/id/crates/id-core/src/transport_advertisement.rs`), while
the Workers rendezvous and relay roles have no implementation. This record
fixes what an implementer of the missing parts must match, and closes the
BS open questions that the implementation has in fact answered.

## Part A. Bridge sync semantics (normative)

### A1. The three invariants

These carry over from BS unchanged and are the acceptance bar for any bridge
leg, hosted or native:

1. **No bridge-assigned order.** Neither leg sequences, timestamps or
   renumbers events. Per-author order is the author's chain (sequence number
   plus backlink); cross-author order is the signed `after` frontier or
   undefined. Receipt time is never an ordering input or tiebreak. The hosted
   store's `bridge_waiting.arrival` column orders only the release scan of
   held rows, never the applied set (`bridge-store.ts`).
2. **No bridge-held trust.** Every leg verifies signatures as any store does
   (canonical CBOR, strict Ed25519, id = BLAKE3 of received bytes). A leg may
   refuse, delay or withhold, but cannot forge, alter or re-sign. No custodial
   signing key exists on the hosted side.
3. **No authoritative snapshot.** The hosted store runs the same ingest,
   waiting, fork-proof and resolve rules as a native store. It is a replica.
   A Durable Object point-in-time restore is disaster recovery for that one
   copy and is repaired by re-sync, never presented as the journal.

### A2. Session shape

One ordered binary message channel per session (a WebSocket in production).
Both implementations speak the same one-byte-tagged wire, and the Rust module
states that it mirrors the TypeScript reference client step for step, pinned
by the cross-language fixtures in `pkgs/id/tests/bridge_fixtures.rs`:

| Stage             | Frames                     | Rule                                                                                                                                                                                                                         |
| ----------------- | -------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Authenticate      | CHALLENGE, AUTH            | Nothing moves before an Ed25519 proof by the binding's ID key over `id.bridge-auth.v1\n<binding>\n<nonce>\n<context>\n<body hash>`. Nonces are single-use and live 5 minutes. A store with no bound key refuses every route. |
| Announce          | HELLO                      | Each side announces its chain heads: the frontier evidence for withholding detection (A5).                                                                                                                                   |
| Resume (optional) | RESUME, RESUMED            | A returning peer presents its last session's token (24 h TTL) and its positions. Positions are evidence only; the range exchange re-derives the truth either way.                                                            |
| Reconcile         | RANGE flights              | The proof-carrying range protocol of `id_events::event_store::range`, never a height comparison.                                                                                                                             |
| Transfer          | WANT, BATCH, WANT_END, ACK | Bounded batches, each acknowledged with per-event ingest outcomes, so a sender retries exactly what was refused and a re-sent event is a duplicate, not a copy.                                                              |
| Close             | DONE, TOKEN                | The store issues the next resume token.                                                                                                                                                                                      |

Bounds are enforced on receipt and a broken bound ends the session with a
named error. Current values (`bridge-session.ts` `DEFAULT_LIMITS`,
`range.ts` `DEFAULT_RANGE_PARAMS`): 64 KiB per event, 64 events or 1 MiB per
batch, 512 ids per WANT, 4 MiB range frame budget, 64 MiB range session
budget, 16 MiB hard frame cap. These are tunables of the implementation, not
semantics: changing them must not change any applied set.

Blob bytes never travel in the event session. They move on a separate HTTPS
leg by content hash (R2 on the hosted side), and the event layer treats them
as content-addressed references.

### A3. Ordering, conflict and replay

- An event whose predecessor is missing waits; it is never applied out of
  order. Scrambled, duplicated or late delivery produces waiting rows and
  catch-up, never a different history.
- Two signed events by one author at one sequence are a fork. Both legs keep
  the applied prefix to the fork point and hold the fork proof (the two
  headers); the hosted table is `bridge_forks`.
- The Durable Object's single-writer serialization does not prevent forks: an
  author signing from a browser and a native node can fork across the seam
  exactly as two native devices can. A "last arrival wins" shortcut on the
  hosted side is forbidden.
- Replay is ingest of the signed events into an empty store under the normal
  rules. Hosted replay runs in batch-sized chunks across invocations with the
  store's own `(author, seq)` positions as the cursor; the result must equal a
  native one-pass replay of the same set.

### A4. Closing the BS open questions

| BS question                                           | Answer this record states                                                                                                                                                                                                                              | Where it comes from                            |
| ----------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ | ---------------------------------------------- |
| Q1: how often must the proof-carrying exchange run?   | **Every session.** The bridge has no height-only mode: reconciliation is always the range protocol, so `LogSync` fork blindness cannot arise on the bridge. The cost question becomes the range session budget, already bounded.                       | `bridge-session.ts` header, `bridge.rs` header |
| Q2: is a WorldDO the serialized writer for its world? | **Deferred, unchanged.** SE keeps shared worlds out of v1. Any later WorldDO is a replica under A1 unless a world-level design explicitly adds a serialization rule; the bridge itself never supplies one.                                             | SE "Not in v1"                                 |
| Q3: chat journal/ephemeral boundary                   | Owned by the chat design. The bridge rule stands: if it is not signed, it is not synced or replayed.                                                                                                                                                   | BS §7                                          |
| Q4: hosted-leg retrieval of linked objects            | Blob leg over HTTPS by hash (A2). Whether boards need a native gateway stays with the boards design.                                                                                                                                                   | BS §2, SE                                      |
| Q5: withholding thresholds                            | See A5: evidence is produced per session; turning evidence into an alert is a policy layer above the bridge.                                                                                                                                           | `detectWithholding`                            |
| Q6: read scope for a dual-homed node                  | **Owner-only in v1.** Every bridge context, `pull` and `heads` included, requires the binding's own ID-key proof. No unauthenticated or third-party pull of a UserDO exists. Widening read scope to other keys is a new decision, not a configuration. | `bridge-auth.ts` `AuthContext`                 |

### A5. Withholding is evidence, not silence

At session end each leg compares the heads the peer announced with its own
applied frontier and the set actually delivered, and records any announced
head that never arrived (`detectWithholding` in TypeScript, `Withholding` in
Rust). That is an availability signal with proof, never an integrity event.
How many such records make an alert is a policy for the owning surface and is
out of scope here.

## Part B. Workers rendezvous and relay with self-host parity (normative)

### B1. Two roles, no third

From WR, unchanged: a **rendezvous** role that stores and serves signed
transport advertisements, and a bounded **relay** role that pairs two
outbound WebSockets and forwards opaque end-to-end-encrypted frames. The
Workers component is never an ID transport peer: no QUIC, no UDP, no native
wire, no payload decryption.

### B2. Rendezvous interface (the contract both shapes serve)

The client side is built and fixes the read interface
(`transport_advertisement.rs`):

- **Fetch:** `GET <base>/v1/advertisement/<H(subject)>`, where `H(subject)`
  is the lowercase hex SHA-256 of the subject fingerprint string
  (`subject_hash`). The rendezvous learns only that hash. The response body is the signed
  advertisement bytes, unchanged.
- **Push:** the server, or a broker on its behalf, sends a new signed
  advertisement for the same key. The rendezvous must verify the signature
  against the advertisement's own subject key, check that the subject hashes
  to the path key, and refuse a sequence not greater than the one it holds,
  before storing anything. It stores the bytes as received.
- **Expiry:** it stops serving an advertisement past its `expires_at`
  (TTL at most 24 h, `MAX_TTL_SECONDS`). It may hold an expired one only to
  enforce sequence monotonicity.
- **Trust:** clients verify every advertisement end to end and take the valid
  one with the highest sequence across all substrates (RD disagreement rule).
  A rendezvous can therefore withhold or serve stale bytes, never forge.

The push method and status codes are the one part of this interface no code
fixes yet. The implementation issue must choose them and add them to this
record's addendum, together with a conformance suite (B4).

### B3. Relay interface

- Both ends connect out over 443 and present a pairing capability that names
  both endpoints; there is no open relay and no anonymous pairing.
- One Durable Object per live pair, using hibernatable WebSockets so idle
  pairs cost almost nothing.
- Frames are opaque; the application frame cap is 1 MiB, matching the shared
  ID frame limit RP inherits. Chunking above the cap is the endpoints' job.
- Backpressure closes or pauses the flooding side; nothing is buffered
  without bound. Per-identity and per-IP rate limits, pairing-duration caps
  and idle reaping exist before any public endpoint does (WR invariant 5).
- A relay receipt confirms one transport step, never storage or acceptance
  (RP).
- Networks that pass HTTPS but block WebSocket upgrades are outside the relay's
  supported environment; the rendezvous role still reaches them.

### B4. Self-host parity

Parity is one conformance suite run against both shapes, not two
implementations kept similar by hand:

1. **Same bytes.** A self-hosted `id` node serving the rendezvous role
   answers `GET /v1/advertisement/<H(subject)>` with the identical signed
   object its `.well-known/id-transport-advertisement` endpoint serves
   (RD: a mirror, not a fourth format).
2. **Same push rules.** Verify before store, hash-matches-path, sequence
   monotonic, expiry honoured.
3. **Same relay contract.** Capability-gated pairing, opaque frames, the same
   frame cap, explicit refusal under load.
4. **Same configuration surface.** A client names an ordered list of
   rendezvous/relay bases of either shape; switching shape is a
   configuration change, never a client change.
5. **Stated non-parity.** Only the self-hosted shape may later add UDP/QUIC
   relaying or inbound TCP. The Workers shape is frozen at HTTPS rendezvous
   plus WebSocket pairing.

The suite is written once against an abstract base URL and run in CI against
the Workers implementation (with the `node --test` harness the hosted
worker's suites already use) and against the self-hosted role. A client must not be able to
tell which shape answered except by address and latency.

### B5. How Part A and Part B meet

The bridge (Part A) and the relay (Part B) are separate layers. The bridge is
an authenticated sync session between an owner's native node and their
hosted store; it needs no relay because the hosted endpoint is always
reachable over HTTPS. The relay carries end-to-end-encrypted traffic between
two native endpoints that cannot reach each other; it never sees bridge
frames in clear and never runs a sync session itself. A future design that
routes bridge sessions through the relay must keep both rule sets: Part A
inside the encrypted tunnel, Part B outside it.

## Acceptance tests for the remaining implementation

Already covered by code and tests on both bridge legs (not repeated here):
authentication, range reconciliation, bounded batches, resume, withholding
evidence and the cross-language fixtures.

Still to be written, as the implementation issues for #22144:

1. Rendezvous conformance suite (B2, B4 items 1 and 2): hostile push with a
   bad signature is refused; a push whose subject does not hash to the path
   is refused; an older sequence is refused; an expired advertisement is not
   served; the served bytes equal the pushed bytes.
2. Relay conformance suite (B3, B4 item 3): unpaired or uncapable connections
   are refused; frames above the cap are refused; a flooding side is paused
   or closed; an idle pair is reaped; the relay holds no key material.
3. Parity run: suites 1 and 2 pass against both the Workers and self-hosted
   shapes from one configuration list.
4. Bridge replay equivalence (A3): one journal replayed into an empty hosted
   store in chunks and into an empty native store in one pass yields the same
   applied set, waiting set and fork proofs.

## Out of scope

Shared-world hosting and WorldDO authority (SE), chat's ephemeral boundary,
widening bridge read scope beyond the owner, who pays for a shared hosted
relay, and the parent wire-format decisions RP defers to #5674 and its
siblings.
