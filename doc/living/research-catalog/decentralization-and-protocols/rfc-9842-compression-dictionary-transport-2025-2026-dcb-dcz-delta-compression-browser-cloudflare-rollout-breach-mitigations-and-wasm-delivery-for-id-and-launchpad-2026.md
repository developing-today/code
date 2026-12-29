# RFC 9842 Compression Dictionary Transport (2025–2026): `dcb`/`dcz` Delta Compression, Browser & Cloudflare Rollout, BREACH Mitigations, and WASM Delivery for `id` and `launchpad`

- **Category:** Decentralization & Protocols (HTTP Transport, Edge Compression & Delta Delivery)
- **Status:** Living Research Entry — Last verified December 28, 2026
- **Primary Issue Reference:** `Refs #20785`
- **Relevant Targets in `developing-today/code`:** `id` web/WASM shells, `launchpad` edge static/bundle delivery, `roc-arcade` WASM cartridges, Cloudflare/Pingora edge proxies

## Executive Summary

Published on September 30, 2025, [RFC 9842 (Compression Dictionary Transport)](https://www.rfc-editor.org/info/rfc9842/) standardizes HTTP-native delta compression using client-cached responses or dedicated files as shared compression dictionaries for Brotli (`dcb`) and Zstandard (`dcz`). Unlike legacy Shared Dictionary Compression over HTTP (SDCH), RFC 9842 embeds a 32-byte SHA-256 dictionary digest directly inside a fixed wire header, enforces HTTPS-only transport and strict same-origin/CORS boundaries to close cross-origin side channels, and negotiates cleanly via standard HTTP content coding so non-supporting clients fall back transparently to `br`, `zstd`, or `gzip`.

Through 2026, Chromium-based browsers (Chrome and Edge `130+`) have shipped production support, Cloudflare launched [Shared Dictionaries](https://blog.cloudflare.com/shared-dictionaries) in April 2026 with passthrough caching keyed on `Vary: Accept-Encoding, Available-Dictionary`, and lab benchmarks published by Cloudflare and independent web performance engineers show up to ~97% transfer reductions over `gzip` on incremental asset deploys (for example, a `272 KB` JavaScript bundle shrinking from `92.2 KB` under `gzip` to `2.6 KB` under `dcz` against the previous release). For `id`, `launchpad`, and `roc-arcade`, RFC 9842 offers a zero-client-JS mechanism for shipping incremental JS/CSS/WASM updates over standard HTTP/2 and HTTP/3—provided deployments enforce strict BREACH isolation (public, secret-free assets only) and keep `Vary` headers intact across CDNs and reverse proxies.

## 1. Protocol Mechanics & Header Contract (RFC 9842)

RFC 9842 adds three Structured Fields HTTP headers and two new content encodings (`dcb` and `dcz`) to turn ordinary HTTP cache entries into reusable compression dictionaries ([RFC 9842](https://www.rfc-editor.org/info/rfc9842/), [MDN Web Docs](https://developer.mozilla.org/en-US/docs/Web/HTTP/Guides/Compression_dictionary_transport)).

### 1.1 Dictionary Registration (`Use-As-Dictionary`)

An origin marks a response as eligible for use as a future dictionary by sending the `Use-As-Dictionary` response header (a Structured Field Dictionary):

```http
Use-As-Dictionary: match="/assets/app-*.js", match-dest=("script"), id="app-2026-12-28"
Cache-Control: public, max-age=31536000, immutable
```

| Parameter    | Required | Semantics & Constraints                                                                                                                                                                             |
| :----------- | :------- | :-------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `match`      | Yes      | A [WHATWG `URLPattern`](https://www.rfc-editor.org/info/rfc9842/) string (relative to the dictionary URL) defining which subsequent request URLs may advertise this dictionary.                     |
| `match-dest` | No       | Structured Field inner list of Fetch request destinations (e.g., `("document")`, `("script")`, `("style")`). Restricting `match-dest` avoids advertising a JS dictionary on HTML or image fetches.  |
| `id`         | No       | Opaque server-chosen identifier (up to `1024` characters) echoed back by the client in `Dictionary-ID` to help origins or CDNs locate the dictionary without maintaining a full hash-to-path index. |
| `type`       | No       | Dictionary format; defaults to `raw` (an unformatted byte sequence).                                                                                                                                |

**Freshness & Precedence Rules:**

1. A stored dictionary MUST be fresh—or permitted to be served stale under RFC 5861—at the time a matching request is issued. Evicting or expiring the HTTP cache entry invalidates the dictionary.
2. When multiple cached dictionaries match a request URL, RFC 9842 defines deterministic selection precedence: **explicit `match-dest` match > longest `match` pattern > most recently fetched dictionary**.

### 1.2 Request Negotiation (`Accept-Encoding`, `Available-Dictionary`, `Dictionary-ID`)

When a browser issues a request matching a stored dictionary, it advertises `dcb` and/or `dcz` in `Accept-Encoding` alongside the dictionary's SHA-256 hash as a Structured Field Byte Sequence (wrapped in colons):

```http
GET /assets/app-v2.js HTTP/3
Accept-Encoding: gzip, br, zstd, dcb, dcz
Available-Dictionary: :u5abH3+...<base64-encoded 32-byte SHA-256>...=:
Dictionary-ID: "app-2026-12-28"
```

Crucially, RFC 9842 requires servers to **verify `Available-Dictionary` (the SHA-256 digest)** rather than trusting `Dictionary-ID` alone. `Dictionary-ID` is purely a lookup hint; if a server compresses with a dictionary whose raw bytes do not match the client's SHA-256 digest, decompression fails deterministically at the wire-header check.

### 1.3 Cache Key Hygiene (`Vary`)

Section 6.2 of [RFC 9842](https://www.rfc-editor.org/info/rfc9842/) mandates that any cacheable dictionary-compressed response include:

```http
Content-Encoding: dcz
Vary: Accept-Encoding, Available-Dictionary
```

Omitting `Available-Dictionary` from `Vary` causes shared HTTP caches (CDNs, corporate proxies, or self-hosted Pingora/Envoy layers) to serve a `dcz`/`dcb` payload compressed against dictionary A to a client that holds dictionary B—or no dictionary at all—resulting in hard decode errors.

## 2. Wire Framing: `dcb` (Brotli) vs. `dcz` (Zstandard)

RFC 9842 defines two distinct content codings so servers and CDNs can choose between Brotli's web ecosystem penetration and Zstandard's fast decompression and bounded-memory streaming ([RFC 9842](https://www.rfc-editor.org/info/rfc9842/), [HTTP Toolkit](https://httptoolkit.com/blog/dictionary-compression-performance-zstd-brotli/), [HTTP.dev](https://http.dev/compression)).

| Property                | `dcb` (Dictionary-Compressed Brotli, Sec. 4)                                        | `dcz` (Dictionary-Compressed Zstandard, Sec. 5)                                                                                                                                   |
| :---------------------- | :---------------------------------------------------------------------------------- | :-------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **Fixed Header Size**   | `36` bytes (`4`-byte magic + `32`-byte SHA-256)                                     | `40` bytes (`8`-byte magic + `32`-byte SHA-256)                                                                                                                                   |
| **Magic Bytes**         | `0xff, 0x44, 0x43, 0x42` (`\xffDCB`)                                                | `0x5e, 0x2a, 0x4d, 0x18, 0x20, 0x00, 0x00, 0x00` (Zstd skippable frame)                                                                                                           |
| **Digest Verification** | `32`-byte SHA-256 of raw prefix dictionary immediately follows magic                | `32`-byte SHA-256 of raw dictionary immediately follows magic                                                                                                                     |
| **Window Semantics**    | Full raw prefix dictionary is available independent of Brotli's sliding window size | Standard Zstd window applies; setting window to `1.25×` dictionary size enables full delta compression for resources growing up to 25% between releases while bounding client RAM |
| **Typical Strength**    | Highest static pre-compressed ratio on text/JS/CSS when build time is offline       | Significantly faster compression/decompression for dynamic or on-the-fly CDN/edge compression and large WASM binaries                                                             |

### Delivery Modes

Per [MDN Web Docs](https://developer.mozilla.org/en-US/docs/Web/HTTP/Guides/Compression_dictionary_transport) and [Cloudflare Speed Docs](https://developers.cloudflare.com/speed/optimization/content/shared-dictionaries/), origins adopt one of two patterns:

1. **Self-Bootstrapping Versioned Assets (Delta-on-Deploy):** Every versioned release (`app-v1.js`, `app-v1.wasm`) ships with `Use-As-Dictionary: match="/assets/app-*.js"`. Returning users already have `v1` in their HTTP cache, so `v2` arrives as a tiny binary diff without any extra dictionary download.
2. **Dedicated Idle-Fetched Dictionary (Cross-Page / First-Visit Cohort):** A site preloads a trained shared dictionary (for example, common HTML templates or shared framework chunks) using either an HTML link tag or an HTTP `Link` header:
   ```html
   <link rel="compression-dictionary" href="/dictionaries/site-v1.dat" />
   ```
   ```http
   Link: </dictionaries/site-v1.dat>; rel="compression-dictionary"
   ```
   Browsers fetch `<link rel="compression-dictionary">` at low priority during idle time, subject to the page's Content Security Policy (`connect-src` must allow the dictionary URL).

## 3. 2026 Ecosystem Rollout, Benchmarks & Interoperability

### 3.1 Browser Support Matrix (Late 2026)

| Engine / Browser                                       | RFC 9842 (`dcb` / `dcz`) Status (Dec 2026) | Operational Notes                                                                                                                                                                                                     |
| :----------------------------------------------------- | :----------------------------------------- | :-------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **Chromium (Chrome / Edge / Opera / Android WebView)** | **Shipped (`130+`)**                       | Full `Use-As-Dictionary`, `Available-Dictionary`, `dcb`, `dcz`, and `<link rel="compression-dictionary">` support ([MDN](https://developer.mozilla.org/en-US/docs/Web/HTTP/Guides/Compression_dictionary_transport)). |
| **Gecko (Firefox)**                                    | **In development (active bug)**            | Not yet enabled by default; negotiates standard `zstd`/`br`/`gzip` cleanly.                                                                                                                                           |
| **WebKit (Safari)**                                    | **Not announced**                          | No public ship timeline; negotiates standard `br`/`gzip` cleanly.                                                                                                                                                     |

Because RFC 9842 is **not yet Web Platform Baseline**, deployments must treat `dcb`/`dcz` as a progressive enhancement on top of `zstd`/`br`/`gzip`. Non-supporting clients never send `Available-Dictionary` and never advertise `dcb`/`dcz` in `Accept-Encoding`.

### 3.2 CDN & Proxy Rollout

- **Cloudflare Shared Dictionaries (April–August 2026):** Cloudflare [announced Shared Dictionaries](https://blog.cloudflare.com/shared-dictionaries) in April 2026 and documented production support in [Cloudflare Speed Docs](https://developers.cloudflare.com/speed/optimization/content/shared-dictionaries/) (updated August 14, 2026). Cloudflare's cache honors `Vary: Accept-Encoding, Available-Dictionary` for origin-compressed passthrough responses and supports automated dictionary compression workflows on supported plans.
- **Measured Transfer Savings:** In Cloudflare's published benchmark ([Cloudflare Blog](https://blog.cloudflare.com/shared-dictionaries), echoed by [Dan Holloran](https://danholloran.me/posts/compression-dictionaries-ship-only-the-diff-when-your-bundle-changes) and [DebugBear](https://www.debugbear.com/blog/shared-compression-dictionaries)), an updated `272 KB` JavaScript asset compressed to `92.2 KB` with `gzip`, and dropped to **`2.6 KB`** with `dcz` against its prior version (~97% reduction vs. `gzip`). Real-world incremental JS/CSS/WASM builds routinely see 70%–95% wire-size reductions on repeat visits, eliminating the primary performance penalty of frequent continuous deployment.
- **Custom Proxies (Pingora / Envoy):** When fronting origins with Rust proxies such as Pingora (see [`./cloudflare-pingora-080-to-090-rust-async-http-proxy-smuggling-h2-cves-boring5-and-graceful-upgrades-2026.md`](./cloudflare-pingora-080-to-090-rust-async-http-proxy-smuggling-h2-cves-boring5-and-graceful-upgrades-2026.md)) or QUIC/HTTP/3 stacks (see [`./cloudflare-quiche-026-to-0302-boring5-pq-zero-copy-datagrams-and-ffi-hardening-2026.md`](./cloudflare-quiche-026-to-0302-boring5-pq-zero-copy-datagrams-and-ffi-hardening-2026.md)), verify that upstream cache keys incorporate `Available-Dictionary` (or bypass shared-dictionary passthrough when the cache layer only keys on `Accept-Encoding`).

## 4. Security & Privacy Hardening (BREACH, CRIME & Cross-Origin Isolation)

Compression side-channel attacks (BREACH and CRIME) exploit length oracles when attacker-controlled input is compressed alongside secret data in the same compression context. RFC 9842 addresses SDCH's historical vulnerabilities through hard protocol invariants ([RFC 9842 Sec. 8–9](https://www.rfc-editor.org/info/rfc9842/), [MDN](https://developer.mozilla.org/en-US/docs/Web/HTTP/Guides/Compression_dictionary_transport)):

1. **HTTPS-Only Transport (Section 8):** Clients MUST NOT store or advertise dictionaries over plaintext HTTP. This blocks active network intermediaries from injecting poisoned dictionaries or silently stripping/corrupting `dcb`/`dcz` frames.
2. **Same-Origin Default & Explicit CORS Opt-In (Section 9.3.1):** Dictionaries are strictly same-origin scoped by default. Using a dictionary hosted on a separate CDN origin (e.g., `cdn.example.com` compressing responses for `app.example.com`) requires **both** the dictionary response and the compressed response to pass CORS (`Access-Control-Allow-Origin`), preventing cross-site tracking or dictionary probing.
3. **Storage Partitioning:** Modern browsers partition stored compression dictionaries by top-level site alongside the HTTP cache, preventing third-party trackers from using dictionary presence as a cross-site supercookie.
4. **Application-Level BREACH Rules (Origin Responsibility):**
   - **Never** apply `dcb`/`dcz` to authenticated HTML or JSON responses that embed CSRF tokens, OAuth codes, session identifiers, or per-user secrets alongside user-supplied query parameters or headers.
   - Restrict `Use-As-Dictionary` to **public, immutable, secret-free static assets** (JS, CSS, WASM, fonts, public game data) or, if compressing HTML shells, serve a static secret-free shell and fetch authenticated state separately via API calls with randomized CSRF tokens and `SameSite=Lax`/`Strict` cookies.

## 5. Architectural Applicability to `developing-today/code`

### 5.1 `id` & `launchpad` Static/WASM Asset Delivery

For `launchpad` and `id` web frontends served through Cloudflare or a self-hosted Pingora edge:

- **Precomputed Release Deltas (`dcz`):** At build/CI time, keep the last `N` (e.g., `N = 3`) production builds of `app-*.js` and `app-*.wasm` in object storage (R2/GCS). Generate offline `dcz` deltas (with Zstd window `1.25×` dictionary size) from each of the `N` prior versions to the new release, keyed by the prior release's SHA-256 digest (`Available-Dictionary`).
- **Edge Routing:** When a request arrives with `Accept-Encoding` containing `dcz` and a matching `Available-Dictionary` digest, serve the precomputed `.dcz` object with `Content-Encoding: dcz` and `Vary: Accept-Encoding, Available-Dictionary`. On cache miss or unknown hash, fall back immediately to precomputed `.zst` / `.br` / `.gz` without invoking expensive on-the-fly CPU compression at the edge.
- **Self-Bootstrapping Headers:** Emit `Use-As-Dictionary: match="/assets/app-*.wasm", match-dest=(""), id="<git-short-sha>"` (note: Fetch `fetch()` WASM requests have empty destination `""`, whereas `<script>` uses `"script"`—verify `match-dest` in Chromium DevTools before locking it down).

### 5.2 Relationship to P2P, Verified Streaming & Web Bundles

RFC 9842 solves **HTTP client-server edge delta delivery** over standard HTTP/2 and HTTP/3, complementing—rather than replacing—the P2P and local-first protocols tracked in this catalog:

- **vs. Bao / Iroh Verified Streaming** ([`./bao-tree-16kib-outboard-bitfields-and-willow25-range-reconciliation-2026.md`](./bao-tree-16kib-outboard-bitfields-and-willow25-range-reconciliation-2026.md)): Bao/Iroh provides chunk-level cryptographic verification and partial-range P2P sync for large mutable or peer-replicated blobs; RFC 9842 gives ordinary browsers zero-JS delta updates for immutable HTTP/WASM releases.
- **vs. DASL / MASL Self-Certified Web Bundles** ([`./dasl-masl-stabilising-nov-2026-self-certified-web-bundles-http-headers-and-car-vs-webxdc-for-id-and-roc-arcade-2026.md`](./dasl-masl-stabilising-nov-2026-self-certified-web-bundles-http-headers-and-car-vs-webxdc-for-id-and-roc-arcade-2026.md)): MASL bundles package entire offline-first `roc-arcade` cartridges with content-addressed manifests; RFC 9842 can transport incremental MASL/WASM cartridge patches over HTTPS to Chromium clients with minimal wire overhead.
- **vs. Braid-HTTP Subscriptions** ([`./braid-http-draft-05-subscriptions-209-multiresponse-dag-versions-and-merge-types-2026.md`](./braid-http-draft-05-subscriptions-209-multiresponse-dag-versions-and-merge-types-2026.md)) and **HTTP/3 MASQUE** ([`./http3-masque-cloudflare-privacy-proxy-mesh-and-envoy-hardening-late-2026-refresh.md`](./http3-masque-cloudflare-privacy-proxy-mesh-and-envoy-hardening-late-2026-refresh.md)): Braid-HTTP models structured state-version DAGs and live subscriptions, while RFC 9842 operates strictly at the HTTP content-coding layer and traverses HTTP/3/MASQUE tunnels transparently as end-to-end HTTPS payloads.

## 6. Verification Checklist for Adoption

1. Confirm `Use-As-Dictionary` is emitted **only** on `Cache-Control: public` static assets (never on personalized or token-bearing HTML/JSON).
2. Verify `Vary: Accept-Encoding, Available-Dictionary` is preserved end-to-end from origin through Cloudflare/Pingora to the client.
3. Validate `dcz` frame headers (`40` bytes: `5e 2a 4d 18 20 00 00 00` + `32`-byte SHA-256) and `1.25×` dictionary window sizing in CI before uploading precomputed deltas.
4. Test fallback paths explicitly with `Accept-Encoding: gzip, br` (simulating Safari/Firefox) and with a stale/unknown `Available-Dictionary` hash (must return `200` with `br`/`zstd`/`gzip`, never `406` or corrupted `dcz`).

## Primary References

- [RFC 9842: Compression Dictionary Transport](https://www.rfc-editor.org/info/rfc9842/) — IETF, September 30, 2025.
- [MDN Web Docs — Compression Dictionary Transport Guide](https://developer.mozilla.org/en-US/docs/Web/HTTP/Guides/Compression_dictionary_transport) — Updated December 8, 2026.
- [Cloudflare Speed Docs — Shared Dictionaries](https://developers.cloudflare.com/speed/optimization/content/shared-dictionaries/) — Updated August 14, 2026.
- [Cloudflare Blog — Shared Dictionaries](https://blog.cloudflare.com/shared-dictionaries) — April 17, 2026.
- [Dan Holloran — Compression Dictionaries: Ship Only the Diff When Your Bundle Changes](https://danholloran.me/posts/compression-dictionaries-ship-only-the-diff-when-your-bundle-changes) — September 27, 2026.
- [HTTP Toolkit — Dictionary Compression Performance (Zstd & Brotli)](https://httptoolkit.com/blog/dictionary-compression-performance-zstd-brotli/) — February 2026.
- [HTTP.dev — HTTP Compression](https://http.dev/compression) — Updated December 22, 2026.
- [DebugBear — Shared Compression Dictionaries Guide](https://www.debugbear.com/blog/shared-compression-dictionaries).
