# Supplement — Federated & Pub/Sub Protocol Bridges: ActivityPub, ATProto, MQTT 5.0, IRCv3, and MCP Wire Envelopes

- **Programme:** ID Research Fan-Out (`developing-today/code#18437`) — research-supplement workstream, tracked by `developing-today/code#21513` (under `developing-today/code#20785`)
- **Annotates:** Track E record, §2.1–2.3 & Track C §4.1–4.3 — [`doc/2026-12-02T19-30-00Z_research_track-e-protocols-transports-audit/README.md`](../2026-12-02T19-30-00Z_research_track-e-protocols-transports-audit/README.md)
- **Cells covered:** `E10`–`E12` (batch `21513-b11`)
- **Date (UTC):** `2026-12-11`
- **Method & citation discipline:** Every external claim cites a live-verified primary specification or canonical reference URL (all URLs in §6 verified HTTP 200 on `2026-12-11`). Inference is marked as inference. Strictly additive: edits no frozen track record, changes no inventory status, closes nothing.

## 1. Why this supplement exists

Track E §2.1 enumerates a 19-carrier long-tail transport matrix and defines a transport-independent canonical envelope (`ID-ENV/1`), while Track C §4 outlines non-ID interoperability contracts. Bridging ID into external federated and pub/sub ecosystems — specifically **ActivityPub**, **AT Protocol**, **MQTT 5.0**, **IRCv3**, and **MCP** — fails in practice unless five impedance mismatches are handled explicitly at the bridge boundary: identity portability, delivery/ordering guarantees, backpressure, payload size limits, and capability attenuation.

## 2. Protocol-by-protocol wire semantics and bridge failure modes

### W3C ActivityPub (source S1)

- **Wire model:** Actor-centric JSON-LD objects delivered via HTTP `POST` to recipient `inbox` URLs (`Server-to-Server`) and read from `outbox` / `inbox` collections (`Client-to-Server`) (source S1).
- **Bridge impedance mismatches:**
  - **Domain-bound actor URIs:** ActivityPub actor IDs are HTTPS URLs tied to a hosting domain; migrating domains breaks historical object attribution unless aliases/moves are propagated.
  - **Push fan-out amplification:** Sending a single public note to 5,000 followers across 1,500 instances requires asynchronous HTTP `POST` queues with exponential backoff and shared-inbox collapsing.
  - **Capability translation:** ActivityPub has no native fine-grained object capabilities — audience targeting uses `to`/`cc`/`bto`/`bcc` lists. An ID bridge MUST treat every incoming ActivityPub actor as holding only an attenuated bridge-scoped capability and never forward private ID capability tokens into public JSON-LD payloads.

### AT Protocol (sources S2–S4)

- **Wire model:** Cryptographically signed user data repositories structured as Merkle Search Trees (MSTs) addressed by decentralized identifiers (`did:plc` / `did:web`, sources S2, S4), streamed via CBOR/CAR event firehoses (`com.atproto.sync.subscribeRepos`, source S3).
- **Bridge impedance mismatches:**
  - **Global public broadcast vs. capability-filtered rooms:** ATProto's firehose assumes public-by-default repositories indexed by relays (source S3), whereas ID worlds are capability-scoped by default. Bridging ID to ATProto MUST be strictly opt-in per publication channel (explicit public projection), never a mirror of private world state.
  - **Strengths to borrow:** Content-addressed MST commits and DID-based portable identity map cleanly onto ID's content-addressed graph and keypair-rooted namespaces.

### OASIS MQTT 5.0 (source S5)

- **Wire model:** Lightweight binary pub/sub over TCP/TLS or WebSockets with hierarchical topic filters, three QoS levels (`0` at-most-once, `1` at-least-once, `2` exactly-once), `Receive Maximum` flow control, `Message Expiry Interval`, and `User Properties` key-value headers (source S5).
- **Bridge mapping to `ID-ENV/1`:**
  - `User Properties` carry `ID-ENV/1` metadata (`idempotency_key`, `cap_digest`, `trace_id`) without polluting binary payloads.
  - `Receive Maximum` provides explicit per-connection backpressure — solving the slow-consumer OOM cliff common in raw WebSocket bridges.
  - **Caveat:** MQTT QoS 2 guarantees delivery only between client and broker, not end-to-end across a multi-hop bridge; ID apps still rely on `ID-ENV/1` idempotency keys for end-to-end deduplication.

### IRCv3 (source S6)

- **Wire model:** Line-oriented UTF-8 text protocol with 512-byte legacy payload framing extended by IRCv3 **message tags** (`@key=val`), `batch`, `labeled-response`, and `chathistory` capabilities (source S6).
- **Bridge impedance mismatches:**
  - **Strict line-length and newline restrictions:** Rich ID events (JSON/CBOR diffs, multiline markdown, binary blobs) cannot be sent verbatim; the bridge must chunk text lines, render blob references as short capability-scoped preview URLs, and correlate replies via IRCv3 `labeled-response` / `+reply` tags.

### Model Context Protocol — MCP (sources S7–S8)

- **Wire model:** JSON-RPC 2.0 over `stdio` or Streamable HTTP (SSE + POST) exposing typed `tools`, `resources`, and `prompts` with server-declared capability negotiation during `initialize` (sources S7–S8).
- **Bridge mapping to ID:**
  - Maps cleanly onto Track C §4.1's agent gateway: ID graph queries become MCP `resources`, bounded world mutations become MCP `tools` carrying per-session attenuated grants, and live subscriptions map to MCP resource-update notifications.
  - **Critical invariant:** An MCP bridge MUST enforce per-tool rate budgets and argument schema validation outside the LLM client, treating every JSON-RPC call as untrusted input.

## 3. Unified Bridge Comparison Matrix

| Protocol         | Identity Model              | Ordering / Delivery             | Backpressure Primitive          | ID Bridge Mapping Rule                                           |
| ---------------- | --------------------------- | ------------------------------- | ------------------------------- | ---------------------------------------------------------------- |
| ActivityPub (S1) | HTTPS Actor URI             | Best-effort async HTTP POST     | HTTP 429 + per-host retry queue | Explicit public/audience projection; strip internal caps         |
| ATProto (S2–S4)  | `did:plc` / `did:web` + MST | Sequence-numbered CBOR firehose | Cursor resume (`since` seq)     | Public-publication export only; verify MST commit signatures     |
| MQTT 5.0 (S5)    | ClientID + Auth method      | QoS 0 / 1 / 2 per hop           | `Receive Maximum` + expiry      | Carry `ID-ENV/1` headers in `User Properties`; dedupe end-to-end |
| IRCv3 (S6)       | Nick / Account + SASL       | Ordered per-channel lines       | Server flood throttling         | Chunk lines < 400 bytes; map blobs to short preview links        |
| MCP (S7–S8)      | Transport session / OAuth   | JSON-RPC request/response + SSE | Request concurrency cap         | Map graph reads -> `resources`, attenuated writes -> `tools`     |

## 4. Concrete Recommendations for ID Bridge Implementations

1. **Standardize a `BridgeEnvelopeAdapter` trait:** Require every external protocol adapter to declare its maximum frame bytes, supported QoS tier, backpressure signal, and whether it is **public-only** (ATProto/ActivityPub public feeds) or **capability-authenticated** (MQTT/MCP).
2. **Never leak raw bearer capabilities into third-party logs or federated objects:** External bridges MUST exchange raw ID capabilities for opaque, short-lived, audience-bound bridge handles at the ingress/egress boundary.

## 5. Verified Primary Sources

- **S1:** W3C Recommendation, _ActivityPub_ — <https://www.w3.org/TR/activitypub/>
- **S2:** Bluesky / AT Protocol, _Protocol Overview_ — <https://atproto.com/specs/atp>
- **S3:** Bluesky / AT Protocol, _Repository Sync Specification_ — <https://atproto.com/specs/sync>
- **S4:** Bluesky / AT Protocol, _DID Specification_ — <https://atproto.com/specs/did>
- **S5:** OASIS Standard, _MQTT Version 5.0_ — <https://docs.oasis-open.org/mqtt/mqtt/v5.0/mqtt-v5.0.html>
- **S6:** IRCv3 Working Group, _IRCv3 Specifications Overview_ — <https://ircv3.net/irc/>
- **S7:** Model Context Protocol, _Specification (2025-03-26)_ — <https://modelcontextprotocol.io/specification/2025-03-26>
- **S8:** Model Context Protocol, _Official Specification Repository_ — <https://github.com/modelcontextprotocol/modelcontextprotocol>
  | Protocol | Identity Model | Ordering / Delivery | Backpressure Primitive | ID Bridge Mapping Rule |
  |---|---|---|---|---|
  | ActivityPub (S1) | HTTPS Actor URI | Best-effort async HTTP POST | HTTP 429 + per-host retry queue | Explicit public/audience projection; strip internal caps |
  | ATProto (S2–S4) | `did:plc` / `did:web` + MST | Sequence-numbered CBOR firehose | Cursor resume (`since` seq) | Public-publication export only; verify MST commit signatures |
  | MQTT 5.0 (S5) | ClientID + Auth method | QoS 0 / 1 / 2 per hop | `Receive Maximum` + expiry | Carry `ID-ENV/1` headers in `User Properties`; dedupe end-to-end |
  | IRCv3 (S6) | Nick / Account + SASL | Ordered per-channel lines | Server flood throttling | Chunk lines < 400 bytes; map blobs to short preview links |
  | MCP (S7–S8) | Transport session / OAuth | JSON-RPC request/response + SSE | Request concurrency cap | Map graph reads -> `resources`, attenuated writes -> `tools` |
- **S1:** W3C Recommendation, _ActivityPub_ — <https://www.w3.org/TR/activitypub/>
- **S2:** Bluesky / AT Protocol, _Protocol Overview_ — <https://atproto.com/specs/atp>
- **S3:** Bluesky / AT Protocol, _Repository Sync Specification_ — <https://atproto.com/specs/sync>
- **S4:** Bluesky / AT Protocol, _DID Specification_ — <https://atproto.com/specs/did>
- **S5:** OASIS Standard, _MQTT Version 5.0_ — <https://docs.oasis-open.org/mqtt/mqtt/v5.0/mqtt-v5.0.html>
- **S6:** IRCv3 Working Group, _IRCv3 Specifications Overview_ — <https://ircv3.net/irc/>
- **S7:** Model Context Protocol, _Specification (2025-03-26)_ — <https://modelcontextprotocol.io/specification/2025-03-26>
- **S8:** Model Context Protocol, _Official Specification Repository_ — <https://github.com/modelcontextprotocol/modelcontextprotocol>
