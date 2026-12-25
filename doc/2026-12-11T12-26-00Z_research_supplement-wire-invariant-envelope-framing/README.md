# Supplement — Wire-Invariant Canonical Envelope Framing (`ID-ENV/1`) & Deterministic Encoding

- **Programme:** ID Research Fan-Out (`developing-today/code#18437`) — research-supplement workstream, tracked by `developing-today/code#21513` (under `developing-today/code#20785`)
- **Annotates:** Track E record, §2.3 (`ID-ENV/1` over `#5808` Postcard Wire Schema v1) — [`doc/2026-12-02T19-30-00Z_research_track-e-protocols-transports-audit/README.md`](../2026-12-02T19-30-00Z_research_track-e-protocols-transports-audit/README.md)
- **Cells covered:** `E16`–`E18` (batch `21513-b16`)
- **Date (UTC):** `2026-12-11`
- **Method & citation discipline:** Every external claim cites a live-verified primary specification or canonical reference URL (all URLs in §6 verified HTTP 200 on `2026-12-11`). Inference is marked as inference. Strictly additive: edits no frozen track record, changes no inventory status, closes nothing.

## 1. Why this supplement exists

Track E §2.3 defines **`ID-ENV/1`**, a canonical transport-independent message envelope layered over `#5808` Postcard Wire Schema v1 so that a signed ID message retains identical semantics and cryptographic digests whether delivered over QUIC/iroh, WebSocket, HTTP/2, REST, or sneakernet files. This supplement grounds `ID-ENV/1`'s deterministic encoding, cryptographic envelope wrapping, and carrier-framing boundaries in five primary wire specifications.

## 2. Deterministic encoding & compact binary schemas — Postcard vs. RFC 8949 CBOR (`E16`)

- **Postcard Wire Format (source S5):** A `no_std`-friendly, non-self-describing binary format for Rust `serde` types using LEB128 varints, zig-zag signed integers, and length-prefixed slices/strings with zero field tags on the wire. Because Postcard omits field names and schema tags, it achieves minimal byte overhead — but **both sender and receiver must agree on the exact schema version** out of band (or via an explicit version discriminator in the outer envelope header).
- **CBOR Core Deterministic Encoding (RFC 8949 §4.2, source S1):** Specifies exact canonicalization rules for self-describing binary data: shortest-form integer/length encodings, canonical map key sorting (by encoded bytewise lexicographic order), and prohibition of indefinite-length items.
- **Inference for ID:** Keeping `ID-ENV/1` outer headers small and explicitly versioned (`schema_version`, `envelope_kind`, `payload_len`) while preserving canonical byte representation for any signed payload bytes avoids re-serialization ambiguity when bridging between Postcard-native Rust nodes and CBOR/JSON external gateways.

## 3. Detached & wrapped cryptographic signatures — RFC 9052 COSE (`E17`)

- **COSE (RFC 9052, source S2):** Standardizes `COSE_Sign1` and `COSE_Sign` envelopes with an explicit split between **protected headers** (serialized as a byte string `bstr` and covered by the signature) and **unprotected headers** (transport-mutable metadata like relay hints or counter-signatures), plus a domain-separated `Sig_structure` (`["Signature1", body_protected, external_aad, payload]`) so signatures cannot be reinterpreted across contexts.
- **Lesson for `ID-ENV/1` (inference for ID):** Separating immutable, signed envelope fields (`sender_id`, `world_id`, `seq`, `payload_digest`) from carrier-mutable routing hints (such as relay hops or HTTP delivery timestamps) ensures that an intermediate bridge can forward an `ID-ENV/1` packet across WebSocket, HTTP/2, and iroh without invalidating its end-to-end signature.

## 4. Carrier framing boundaries — WebSocket (RFC 6455) & HTTP/2 (RFC 9113) (`E18`)

| Carrier                    | Native Framing Unit                                                                  | Ordering & Multiplexing                                  | Envelope Mapping Rule                                                                                                        | Source |
| :------------------------- | :----------------------------------------------------------------------------------- | :------------------------------------------------------- | :--------------------------------------------------------------------------------------------------------------------------- | :----- |
| **WebSocket**              | Binary/text message frames (with continuation fragments)                             | Single ordered stream per TCP connection                 | Carry one complete `ID-ENV/1` record per binary WebSocket message (`opcode 0x2`)                                             | S3     |
| **HTTP/2**                 | Typed frames (`HEADERS`, `DATA`, `SETTINGS`, `WINDOW_UPDATE`) on multiplexed streams | Independent logical streams with per-stream flow control | Length-prefix `ID-ENV/1` inside `DATA` frames (gRPC-style `1B flags + 4B len`) so multiple envelopes survive proxy buffering | S4     |
| **Stream / File Carriers** | Raw byte stream (TCP, stdio, sneakernet file)                                        | No native message boundaries                             | Always wrap `ID-ENV/1` with an explicit varint or fixed `u32` frame length + magic/version prefix                            | S5     |

- **Why carrier framing must stay outside the signed bytes (inference for ID):** Because proxies and relays may re-fragment WebSocket messages or coalesce HTTP/2 `DATA` frames, `ID-ENV/1` digests and signatures must cover strictly the canonical inner envelope bytes, never carrier frame headers.

## 5. Primary sources (all live-verified HTTP 200 on `2026-12-11`)

- **S1:** IETF RFC 8949 — _Concise Binary Object Representation (CBOR)_: <https://datatracker.ietf.org/doc/html/rfc8949>
- **S2:** IETF RFC 9052 — _CBOR Object Signing and Encryption (COSE): Structures and Process_: <https://datatracker.ietf.org/doc/html/rfc9052>
- **S3:** IETF RFC 6455 — _The WebSocket Protocol_: <https://datatracker.ietf.org/doc/html/rfc6455>
- **S4:** IETF RFC 9113 — _HTTP/2_: <https://datatracker.ietf.org/doc/html/rfc9113>
- **S5:** Postcard Specification — _Wire Format_: <https://postcard.jamesmunns.com/wire-format.html>
  | Carrier | Native Framing Unit | Ordering & Multiplexing | Envelope Mapping Rule | Source |
  | :--- | :--- | :--- | :--- | :--- |
  | **WebSocket** | Binary/text message frames (with continuation fragments) | Single ordered stream per TCP connection | Carry one complete `ID-ENV/1` record per binary WebSocket message (`opcode 0x2`) | S3 |
  | **HTTP/2** | Typed frames (`HEADERS`, `DATA`, `SETTINGS`, `WINDOW_UPDATE`) on multiplexed streams | Independent logical streams with per-stream flow control | Length-prefix `ID-ENV/1` inside `DATA` frames (gRPC-style `1B flags + 4B len`) so multiple envelopes survive proxy buffering | S4 |
  | **Stream / File Carriers** | Raw byte stream (TCP, stdio, sneakernet file) | No native message boundaries | Always wrap `ID-ENV/1` with an explicit varint or fixed `u32` frame length + magic/version prefix | S5 |
- **S1:** IETF RFC 8949 — _Concise Binary Object Representation (CBOR)_: <https://datatracker.ietf.org/doc/html/rfc8949>
- **S2:** IETF RFC 9052 — _CBOR Object Signing and Encryption (COSE): Structures and Process_: <https://datatracker.ietf.org/doc/html/rfc9052>
- **S3:** IETF RFC 6455 — _The WebSocket Protocol_: <https://datatracker.ietf.org/doc/html/rfc6455>
- **S4:** IETF RFC 9113 — _HTTP/2_: <https://datatracker.ietf.org/doc/html/rfc9113>
- **S5:** Postcard Specification — _Wire Format_: <https://postcard.jamesmunns.com/wire-format.html>
