# IETF Resumable Uploads for HTTP (2025–2026): `draft-ietf-httpbis-resumable-upload`, `104 Upload Resumption Supported`, `tus` v2 / `tusd` in Nixpkgs, and R2/Mobile Upload Patterns for `id` and `launchpad`

- **Category:** Decentralization & Protocols (HTTP Transport Standards, Resilient Uploads & Edge Storage)
- **Status:** Living Research Entry — Last verified December 28, 2026
- **Primary Issue Reference:** `Refs #20785`
- **Relevant Targets in `developing-today/code`:** `id` Android/web media & blob uploads, `launchpad` Cloudflare Workers/R2 ingestion, Nix/homelab `tusd` deployments

## Executive Summary

HTTP has supported resumable downloads via `Range` requests since HTTP/1.1, but never standardized resumable uploads—leaving mobile apps, browsers, and edge platforms to fragment across bespoke S3 multipart flows, proprietary chunking APIs, and the community **`tus` 1.0** protocol. Evolved directly from `tus` inside the IETF HTTP Working Group, **`draft-ietf-httpbis-resumable-upload`** (advancing from `-10` in October 2025 through `-16` in 2026; [IETF Datatracker](https://datatracker.ietf.org/doc/draft-ietf-httpbis-resumable-upload/10/), [HTML Draft](https://datatracker.ietf.org/doc/html/draft-ietf-httpbis-resumable-upload-10)) standardizes HTTP-native resumable uploads with **zero extra round trips in the happy path**.

Using Structured Field headers (`Upload-Complete`, `Upload-Offset`, `Upload-Length`), the **`104 (Upload Resumption Supported)`** informational interim response, and the `application/partial-upload` media type, a client can send an ordinary `POST`/`PUT`/`PATCH` with `Upload-Complete: ?1` and transparently fall back to offset-based resumption only if the network drops mid-transfer. Meanwhile, the MIT-licensed **`tus` ecosystem** landed `tusd` in **Nixpkgs** (May 2025), shipped ESM-only **`tus-node-server 2.0.0`** (March 2025), and revived the **tus Open Collective** in November 2026 specifically to fund `tus`/IETF interoperability ([tus.io Blog](https://tus.io/blog), [Reviving the tus Collective](https://tus.io/blog/2026/11/04/reviving-the-tus-collective)). For `id` and `launchpad`, IETF Resumable Uploads provide a clean HTTP/2 & HTTP/3 client-to-edge ingestion layer that complements P2P verified streaming (`iroh-blobs` / `bao-tree`) and Cloudflare R2 storage.

## 1. Protocol Architecture (`draft-ietf-httpbis-resumable-upload`)

Unlike `tus` 1.0—which required a mandatory pre-flight `POST` to create an upload resource before transmitting any file bytes—the IETF draft supports **Optimistic Upload Creation** alongside **Careful Upload Creation** ([`draft-ietf-httpbis-resumable-upload-10` Sec. 4 & 12](https://datatracker.ietf.org/doc/html/draft-ietf-httpbis-resumable-upload-10)).

### 1.1 Core Operations & Wire Flow

| Operation | HTTP Method & Key Headers | Server Response & Semantics |
| :--- | :--- | :--- |
| **Optimistic Creation (1-RTT happy path)** | `POST`/`PUT`/`PATCH` + `Upload-Complete: ?1` + full body | Immediately emits **`104 Upload Resumption Supported`** with `Location: <upload-resource-uri>` before the body completes, then returns the final application response (`200`/`201`) once complete. |
| **Careful / Chunked Creation** | `POST`/`PUT`/`PATCH` + `Upload-Complete: ?0` (+ optional first chunk, optional `Upload-Length`) | Creates upload resource and returns `201` (or `104` + `204`) with `Location`, `Upload-Complete: ?0`, and `Upload-Offset: <n>`. |
| **Offset Retrieval (Recovery)** | `HEAD <upload-resource-uri>` | Returns `204 No Content` with `Upload-Offset: <bytes-received>` and `Upload-Complete: ?0` (or `?1`), allowing the client to seek and resume after a drop or `5xx`. |
| **Upload Append** | `PATCH <upload-resource-uri>` + `Content-Type: application/partial-upload` + `Upload-Offset: <n>` + `Upload-Complete: ?0\|?1` | Appends bytes starting at `<n>` and returns updated `Upload-Offset` (or final resource response when `Upload-Complete: ?1`). Rejects concurrent/stale offsets with a **Mismatching Offset** problem type. |
| **Upload Cancellation** | `DELETE <upload-resource-uri>` | Terminates an incomplete upload and frees partial storage. |

### 1.2 Structured Problem Types & Integrity

- **RFC 9457 Problem Types (Sec. 7):** Defines explicit error types for **Mismatching Offset**, **Completed Upload**, and **Inconsistent Length**, eliminating ad-hoc status-code ambiguity across servers.
- **Content & Representation Digests (Sec. 8–10):** Distinguishes `Content-Digest` (per-chunk/transfer verification) from `Representation-Digest` (end-to-end integrity of the assembled upload), allowing HTTP/2 and HTTP/3 proxies to apply transfer or content codings cleanly without invalidating end-to-end checksums.

## 2. Ecosystem Status (2025–2026) & Implementation Reality

| Component | 2025–2026 Status | Relevance & Constraints |
| :--- | :--- | :--- |
| **IETF Draft (`draft-ietf-httpbis-resumable-upload`)** | Progressed from `-10` (Oct 2025) through `-16` (2026), Standards Track in HTTPBIS WG ([Datatracker](https://datatracker.ietf.org/doc/html/draft-ietf-httpbis-resumable-upload-10)) | Temporary IANA `104` status code ([MerginIT Ref](https://merginit.com/reference/http/status-104)); wire header semantics stabilizing rapidly toward RFC publication. |
| **`tusd` (Go Reference Server)** | `v2` supports both `tus` 1.0 and IETF draft; **available in Nixpkgs since May 20, 2025** ([tus.io Blog](https://tus.io/blog)) | MIT-licensed, production-hardened at Transloadit; straightforward to run on Talos/Nix homelab or `fleet` backed by S3/R2. |
| **`tus-node-server 2.0.0`** | Released March 25, 2025; ESM-only, Node `>= 20.19.0`, meta-framework compatible ([tus.io Blog](https://tus.io/blog)) | Clean fit for JS/TS edge or Node gateways; `tus` Open Collective revived Nov 4, 2026 to sustain maintenance & IETF interop ([tus.io](https://tus.io/blog/2026/11/04/reviving-the-tus-collective)). |
| **Cloudflare Stream & R2** | Cloudflare Stream natively supports `tus` for large/resumable video uploads ([Cloudflare Stream Docs](https://developers.cloudflare.com/stream/transform-videos/)) | For raw R2 uploads via Workers, resumable HTTP uploads must buffer or align chunks to R2's multipart minimum part size (`5 MiB` for non-final parts) or stage partial chunks in Durable Objects/temporary R2 objects. |

## 3. Failure Modes & Proxy Pitfalls

1. **`1xx` Interim Response Stripping by Intermediaries:** Legacy HTTP/1.1 reverse proxies, corporate middleboxes, and some serverless runtimes buffer or drop non-`100`/`103` `1xx` responses (including `104 Upload Resumption Supported`). Always test end-to-end `104` propagation over HTTP/2 and HTTP/3 (e.g., through Cloudflare and Pingora; see [`./cloudflare-pingora-080-to-090-rust-async-http-proxy-smuggling-h2-cves-boring5-and-graceful-upgrades-2026.md`](./cloudflare-pingora-080-to-090-rust-async-http-proxy-smuggling-h2-cves-boring5-and-graceful-upgrades-2026.md)), and fall back to **Careful Upload Creation** (`Upload-Complete: ?0` returning `201 Created`) whenever `104` is stripped.
2. **Concurrent Append Races:** Mobile clients retrying aggressively across Wi-Fi-to-cellular handoffs can fire overlapping `PATCH` requests. Servers MUST enforce per-upload-resource locking and return the **Mismatching Offset** problem response rather than silently overwriting or duplicating byte ranges.
3. **Orphaned Partial Storage DoS:** Unauthenticated or abandoned uploads can exhaust disk/R2 storage. Enforce strict per-tenant upload quotas, short TTL garbage collection on incomplete upload resources, and authenticated upload-creation endpoints.
4. **R2 / S3 Multipart Alignment:** S3-compatible object stores require non-final multipart chunks to be at least `5 MiB`. A naive Workers proxy that flushes arbitrary small mobile `PATCH` chunks directly to S3 multipart parts will fail; use either `tusd`'s S3 store (which handles part buffering) or a Durable Object staging buffer before committing `5 MiB` R2 parts.

## 4. Relationship to `developing-today/code` Protocols

- **HTTP Ingestion vs. P2P Verified Streaming:** For peer-to-peer sync in `id`, **Iroh Blobs + BLAKE3 `bao-tree`** ([`./iroh-blobs-0105-store-from-client-and-crash-consistency-redb-2026-refresh.md`](./iroh-blobs-0105-store-from-client-and-crash-consistency-redb-2026-refresh.md), [`./bao-tree-16kib-outboard-bitfields-and-willow25-range-reconciliation-2026.md`](./bao-tree-16kib-outboard-bitfields-and-willow25-range-reconciliation-2026.md)) provides 16 KiB Merkle-verified resumable transfers natively. IETF Resumable Uploads fill the complementary **browser/Android-to-HTTP-edge** gap where standard `fetch()` / `OkHttp` clients upload large media or artifacts to `launchpad` or Blossom-style HTTP blob servers ([`./nostr-blossom-bud01-to-bud13-2025-2026-sha256-http-blob-storage-kind24242-auth-r2-cdn-and-blossom-rs-vs-iroh-blobs-blake3-and-pubky-for-id-and-launchpad-2026.md`](./nostr-blossom-bud01-to-bud13-2025-2026-sha256-http-blob-storage-kind24242-auth-r2-cdn-and-blossom-rs-vs-iroh-blobs-blake3-and-pubky-for-id-and-launchpad-2026.md)).
- **Complementary HTTPBIS Standards:** Pairs naturally with **RFC 9842 Compression Dictionary Transport** for delta downloads ([`./rfc-9842-compression-dictionary-transport-2025-2026-dcb-dcz-delta-compression-browser-cloudflare-rollout-breach-mitigations-and-wasm-delivery-for-id-and-launchpad-2026.md`](./rfc-9842-compression-dictionary-transport-2025-2026-dcb-dcz-delta-compression-browser-cloudflare-rollout-breach-mitigations-and-wasm-delivery-for-id-and-launchpad-2026.md)) and **Braid-HTTP** for state subscriptions ([`./braid-http-draft-05-subscriptions-209-multiresponse-dag-versions-and-merge-types-2026.md`](./braid-http-draft-05-subscriptions-209-multiresponse-dag-versions-and-merge-types-2026.md)).
- **Concrete Recommendation:** For `launchpad` / `fleet` self-hosted blob ingestion, evaluate **`tusd` from Nixpkgs** backed by R2/S3 with `tus` 1.0 + IETF resumable upload dual support, and use **Careful Upload Creation** (`201` + `PATCH`) on paths traversing proxies whose `104` pass-through is unverified.

## Primary References

- [IETF `draft-ietf-httpbis-resumable-upload-10` — Resumable Uploads for HTTP (HTML)](https://datatracker.ietf.org/doc/html/draft-ietf-httpbis-resumable-upload-10) — October 20, 2025 (tracks revisions through `-16` in 2026).
- [IETF Datatracker — `draft-ietf-httpbis-resumable-upload`](https://datatracker.ietf.org/doc/draft-ietf-httpbis-resumable-upload/10/)
- [tus.io — Reviving the tus Collective](https://tus.io/blog/2026/11/04/reviving-the-tus-collective) — November 4, 2026.
- [tus.io Blog (`tusd` in Nixpkgs May 2025, `tus-node-server 2.0.0` Mar 2025, `tusd v2`)](https://tus.io/blog)
- [tus.io — Resumable File Uploads Overview](https://tus.io/)
- [HTTP `104 Upload Resumption Supported` — IANA Temporary Status Code Reference](https://merginit.com/reference/http/status-104) — Verified September 18, 2026.
- [Cloudflare Stream Docs — Resumable and Large Files (`tus`)](https://developers.cloudflare.com/stream/transform-videos/) — September 1, 2026.
