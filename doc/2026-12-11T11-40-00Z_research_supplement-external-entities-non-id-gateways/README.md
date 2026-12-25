# Supplement — External Entity Creation Outside an App & Non-ID Gateway Contracts

- **Programme:** ID Research Fan-Out (`developing-today/code#18437`) — research-supplement workstream, tracked by `developing-today/code#21513` (under `developing-today/code#20785`)
- **Annotates:** Track C record, §1.3 & §4 (`4.1`–`4.3`) — [`doc/2026-12-02T19-30-00Z_research_track-c-graph-query-ocap/README.md`](../2026-12-02T19-30-00Z_research_track-c-graph-query-ocap/README.md)
- **Cells covered:** `C16`–`C18` (batch `21513-b15`)
- **Date (UTC):** `2026-12-11`
- **Method & citation discipline:** Every external claim cites a live-verified primary specification or canonical reference URL (all URLs in §6 verified HTTP 200 on `2026-12-11`). Inference is marked as inference. Strictly additive: edits no frozen track record, changes no inventory status, closes nothing.

## 1. Why this supplement exists

Track C §1.3 highlights the need to create objects, entities, and typed links **outside** a running ID app (e.g., from CLI scripts, automation agents, federated servers, or plain web browsers), and §4 sketches three non-ID gateway contracts: REST-only agents (§4.1), ActivityPub/Fediverse bridges (§4.2), and plain browsers without an ID client (§4.3). This supplement anchors those gateway contracts in five ratified web and IETF standards.

## 2. REST-only agent gateway — idempotency, signatures, and structured refusals (`C16`)

External agents interacting over plain HTTP cannot rely on stateful in-memory OCAP handles. Three IETF RFCs define a clean, stateless bridge:

- **HTTP Semantics & Optimistic Concurrency (RFC 9110, source S1):** Distinguishes safe/idempotent methods (`GET`, `PUT`, `DELETE`) from non-idempotent `POST`, and standardizes `ETag` with `If-Match` / `If-None-Match` preconditions. Requiring `If-Match` on entity mutations and `If-None-Match: *` (or client-generated UUIDs with `PUT`) prevents duplicate entity creation on network retries.
- **HTTP Message Signatures (RFC 9421, source S2):** Provides detached cryptographic signatures covering specific HTTP components (`@method`, `@target-uri`, `content-digest`, custom capability headers) with explicit `created` and `expires` parameters. This lets a gateway bind an attenuated ID capability token to a single HTTP request without inventing a proprietary HMAC scheme.
- **Problem Details for HTTP APIs (RFC 9457, source S3):** Standardizes machine-readable `application/problem+json` error payloads (`type`, `title`, `status`, `detail`, `instance`, plus extension fields). **Inference for ID:** Mapping ID capability refusals (such as expired lease, quota exceeded, or schema validation failure) to RFC 9457 problem types gives non-ID clients deterministic retry/abort behavior while preserving Track C §2.2's zero-leak rule (returning identical `404`/`403` shapes for absent vs. unauthorized entities).

## 3. ActivityPub / Fediverse bridge contract (`C17`)

- **W3C ActivityPub Recommendation (source S4):** Models federation via two endpoints per actor: an **Outbox** (client-to-server submission of ActivityStreams 2.0 activities like `Create`, `Update`, `Delete`, `Follow`) and an **Inbox** (server-to-server delivery of signed activities addressed via `to`, `cc`, `bto`, `bcc`).
- **Impedance mismatches to bridge explicitly (inference for ID):**
  - ActivityPub assumes globally dereferenceable HTTPS URIs and server-managed ACLs, whereas ID uses content-addressed/capability-scoped graph nodes.
  - A bridge should translate inbound `Inbox` activities into **quarantined external graph entities** carrying explicit provenance metadata (`source_actor_uri`, `received_at`, `signature_key_id`) and a narrow attenuated capability scope, never granting ambient write authority over unrelated world subgraphs.

## 4. Solid Protocol & plain browser gateway (`C18`)

- **Solid Protocol Specification (source S5):** Decouples data storage ("Pods") from applications over standard HTTP/LDP containers (`PUT`/`POST`/`PATCH` on RDF/non-RDF resources), using `Link` headers to advertise resource metadata, auxiliary ACL resources, and storage roots, plus WebSockets/SSE notifications for change streams.
- **Lesson for plain browsers without an ID client:** A read/write web gateway can expose a capability-scoped URL (or short-lived HTTP-only session bound to a delegated capability) that serves semantic HTML for browsers and structured JSON/RDF via HTTP content negotiation (`Accept` header, RFC 9110) for external tools, while keeping all writes validated against the exact same typed schema rules as native Roc apps.

## 5. Gateway comparison matrix

| Non-ID Client Class              | Primary Standard(s)            | Auth / Capability Binding                                    | Concurrency & Retry Primitive         | Source     |
| :------------------------------- | :----------------------------- | :----------------------------------------------------------- | :------------------------------------ | :--------- |
| **CLI / Automation Agent**       | RFC 9110 + RFC 9421 + RFC 9457 | Per-request HTTP Message Signature over attenuated cap token | `ETag` + `If-Match` / `If-None-Match` | S1, S2, S3 |
| **Fediverse Server**             | W3C ActivityPub + RFC 9421     | Actor key signature + bridge-scoped write capability         | Activity `id` deduplication in Inbox  | S2, S4     |
| **Plain Web Browser / Pod Tool** | Solid Protocol + RFC 9110      | Scoped capability session + content negotiation              | Conditional `PUT`/`PATCH` + `ETag`    | S1, S5     |

## 6. Primary sources (all live-verified HTTP 200 on `2026-12-11`)

- **S1:** IETF RFC 9110 — _HTTP Semantics_: <https://datatracker.ietf.org/doc/html/rfc9110>
- **S2:** IETF RFC 9421 — _HTTP Message Signatures_: <https://datatracker.ietf.org/doc/html/rfc9421>
- **S3:** IETF RFC 9457 — _Problem Details for HTTP APIs_: <https://datatracker.ietf.org/doc/html/rfc9457>
- **S4:** W3C Recommendation — _ActivityPub_: <https://www.w3.org/TR/activitypub/>
- **S5:** Solid Project — _Solid Protocol Specification_: <https://solidproject.org/TR/protocol>
  | Non-ID Client Class | Primary Standard(s) | Auth / Capability Binding | Concurrency & Retry Primitive | Source |
  | :--- | :--- | :--- | :--- | :--- |
  | **CLI / Automation Agent** | RFC 9110 + RFC 9421 + RFC 9457 | Per-request HTTP Message Signature over attenuated cap token | `ETag` + `If-Match` / `If-None-Match` | S1, S2, S3 |
  | **Fediverse Server** | W3C ActivityPub + RFC 9421 | Actor key signature + bridge-scoped write capability | Activity `id` deduplication in Inbox | S2, S4 |
  | **Plain Web Browser / Pod Tool** | Solid Protocol + RFC 9110 | Scoped capability session + content negotiation | Conditional `PUT`/`PATCH` + `ETag` | S1, S5 |
- **S1:** IETF RFC 9110 — _HTTP Semantics_: <https://datatracker.ietf.org/doc/html/rfc9110>
- **S2:** IETF RFC 9421 — _HTTP Message Signatures_: <https://datatracker.ietf.org/doc/html/rfc9421>
- **S3:** IETF RFC 9457 — _Problem Details for HTTP APIs_: <https://datatracker.ietf.org/doc/html/rfc9457>
- **S4:** W3C Recommendation — _ActivityPub_: <https://www.w3.org/TR/activitypub/>
- **S5:** Solid Project — _Solid Protocol Specification_: <https://solidproject.org/TR/protocol>
