# Supplement — Bao Verified Streaming, Convergent Encryption, and Content-Addressed Blob Deduplication

- **Programme:** ID Research Fan-Out (`developing-today/code#18437`) — research-supplement workstream, tracked by `developing-today/code#21513` (under `developing-today/code#20785`)
- **Annotates:** Track B record, §4.3–4.6 — [`doc/2026-12-02T19-30-00Z_research_track-b-data-stores-blobs-journals/README.md`](../2026-12-02T19-30-00Z_research_track-b-data-stores-blobs-journals/README.md)
- **Cells covered:** `B13`–`B15` (batch `21513-b12`)
- **Date (UTC):** `2026-12-11`
- **Method & citation discipline:** Every external claim cites a live-verified primary specification or canonical reference URL (all URLs in §6 verified HTTP 200 on `2026-12-11`). Inference is marked as inference. Strictly additive: edits no frozen track record, changes no inventory status, closes nothing.

## 1. Why this supplement exists

Track B §4 proposes unifying ID's blob primitives around BLAKE3 content addressing, Bao verified streaming, cross-world deduplication, and tiered peer/HTTP delivery. Two operational subtleties routinely trip up production blob stores: (1) choosing the right Bao tree granularity (1 KiB chunks vs. 16 KiB chunk groups) so outboard metadata does not bloat storage or bandwidth, and (2) understanding why naive cross-world convergent encryption leaks file existence to untrusted hubs and peers.

## 2. BLAKE3 & Bao verified streaming — random-access integrity

**BLAKE3** (source S1) builds a binary Merkle tree over 1 KiB chunks with domain-separation flags, meaning the root hash itself commits to the entire chunk hierarchy without a separate manifest. **Bao** (sources S2–S3) exploits this tree structure to stream verified slices:

- **Combined vs. outboard encodings:** A **combined** Bao stream interleaves parent chaining values inline with content chunks so a receiver verifies bytes on the fly with zero extra seeks; an **outboard** `.bao` sidecar keeps the original blob untouched on disk (allowing zero-copy `sendfile` or HTTP Range serving) while supplying Merkle proof nodes on demand (source S3).
- **Chunk-group granularity (`iroh-blobs`, source S4):** Storing an outboard tree at 1 KiB leaf resolution adds ~6.25% overhead (64 bytes per 1 KiB chunk). Raising the outboard leaf size to 16 KiB chunk groups (as in `iroh-blobs`, source S4) cuts outboard overhead to ~0.39% while keeping verification latency sub-millisecond for media seeking and partial downloads.
- **HTTP Range interoperability (RFC 9110, source S5):** When a hosted hub serves blobs over CDN/object storage via HTTP `Range` requests, serving the blob alongside its compact outboard tree lets any HTTP client verify arbitrary byte ranges against the BLAKE3 root without trusting the CDN edge.

## 3. Cross-world deduplication vs. privacy — the convergent encryption trap

**Convergent encryption** (Message-Locked Encryption, source S6) derives a blob's symmetric encryption key deterministically from its plaintext hash ($K = H( ext{plaintext})$) so two users uploading identical files produce identical ciphertexts and deduplicate automatically on untrusted storage.

### Why naive global convergent encryption breaks privacy in ID

- **Confirmation-of-a-file attack:** Any adversary who already knows a candidate plaintext $P$ (such as a sensitive document, whistleblowing leak, or copyrighted asset) can compute $C = E_{H(P)}(P)$ and probe whether a hub or peer already stores $C$ (source S6).
- **Learn-the-remaining-information attack:** On low-entropy structured payloads (short JSON records, templated forms), an attacker can brute-force missing fields by hashing candidate plaintexts and matching ciphertexts.
- **Safe boundary for ID:**
  - **Public / shared-world blobs:** Plain BLAKE3 content addressing with global deduplication is safe and maximizes cache hit rates.
  - **Private / capability-scoped blobs:** Never deduplicate globally across unrelated worlds. Derive per-world or per-namespace key salt ($K = ext{KDF}( ext{world\_secret}, H( ext{plaintext}))$) so deduplication still works **within** a world/team without leaking cross-world file existence to hub operators or external peers.

## 4. Design Matrix — Blob Verification & Encryption Modes

| Blob Class                                          | Addressing / Verification                       | Encryption / Dedup Scope                       | Delivery Path                                   |
| --------------------------------------------------- | ----------------------------------------------- | ---------------------------------------------- | ----------------------------------------------- |
| Public world assets (tilesets, audio, starter apps) | Raw BLAKE3 + 16 KiB Bao outboard (S1–S4)        | Unencrypted; global dedup                      | `iroh-blobs` P2P + HTTP Range CDN (S5)          |
| Private world blobs (user notes, private media)     | Ciphertext BLAKE3 + Bao outboard                | World-salted AEAD; intra-world dedup only (S6) | Authenticated `iroh-blobs` or signed HTTP Range |
| Small inline records (< 16 KiB)                     | Single-chunk BLAKE3 digest (no outboard needed) | Inline in graph/journal envelope               | Journal / graph sync                            |

## 5. Concrete Recommendations for ID

1. **Standardize 16 KiB Bao chunk-group outboards for blobs > 16 KiB:** Matches `iroh-blobs` (source S4), keeps outboard storage overhead under 0.4%, and enables verified random-access streaming over both QUIC and HTTP `Range`.
2. **Enforce a hard policy split between public-dedup and private-salted blobs:** Document in `id.blob/v1` that convergent encryption without a per-world secret is forbidden for capability-restricted blobs.

## 6. Verified Primary Sources

- **S1:** BLAKE3 Team, _BLAKE3 Cryptographic Hash Function Specification_ — <https://github.com/BLAKE3-team/BLAKE3-specs/blob/master/blake3.pdf>
- **S2:** Jack O'Connor, _Bao: Verified Streaming for BLAKE3_ — <https://github.com/oconnor663/bao>
- **S3:** Jack O'Connor, _Bao Specification_ — <https://github.com/oconnor663/bao/blob/master/docs/spec.md>
- **S4:** n0-computer, _iroh-blobs (BLAKE3 / Bao Verified Blob Transfer)_ — <https://github.com/n0-computer/iroh-blobs>
- **S5:** IETF, _RFC 9110: HTTP Semantics (Range Requests)_ — <https://www.rfc-editor.org/info/rfc9110/>
- **S6:** Wikipedia, _Convergent Encryption (Message-Locked Encryption & Confirmation Attacks)_ — <https://en.wikipedia.org/wiki/Convergent_encryption>
  **Convergent encryption** (Message-Locked Encryption, source S6) derives a blob's symmetric encryption key deterministically from its plaintext hash ($K = H( ext{plaintext})$) so two users uploading identical files produce identical ciphertexts and deduplicate automatically on untrusted storage.
  - **Private / capability-scoped blobs:** Never deduplicate globally across unrelated worlds. Derive per-world or per-namespace key salt ($K = ext{KDF}( ext{world\_secret}, H( ext{plaintext}))$) so deduplication still works **within** a world/team without leaking cross-world file existence to hub operators or external peers.
    | Blob Class | Addressing / Verification | Encryption / Dedup Scope | Delivery Path |
    |---|---|---|---|
    | Public world assets (tilesets, audio, starter apps) | Raw BLAKE3 + 16 KiB Bao outboard (S1–S4) | Unencrypted; global dedup | `iroh-blobs` P2P + HTTP Range CDN (S5) |
    | Private world blobs (user notes, private media) | Ciphertext BLAKE3 + Bao outboard | World-salted AEAD; intra-world dedup only (S6) | Authenticated `iroh-blobs` or signed HTTP Range |
    | Small inline records (< 16 KiB) | Single-chunk BLAKE3 digest (no outboard needed) | Inline in graph/journal envelope | Journal / graph sync |
- **S1:** BLAKE3 Team, _BLAKE3 Cryptographic Hash Function Specification_ — <https://github.com/BLAKE3-team/BLAKE3-specs/blob/master/blake3.pdf>
- **S2:** Jack O'Connor, _Bao: Verified Streaming for BLAKE3_ — <https://github.com/oconnor663/bao>
- **S3:** Jack O'Connor, _Bao Specification_ — <https://github.com/oconnor663/bao/blob/master/docs/spec.md>
- **S4:** n0-computer, _iroh-blobs (BLAKE3 / Bao Verified Blob Transfer)_ — <https://github.com/n0-computer/iroh-blobs>
- **S5:** IETF, _RFC 9110: HTTP Semantics (Range Requests)_ — <https://www.rfc-editor.org/info/rfc9110/>
- **S6:** Wikipedia, _Convergent Encryption (Message-Locked Encryption & Confirmation Attacks)_ — <https://en.wikipedia.org/wiki/Convergent_encryption>
