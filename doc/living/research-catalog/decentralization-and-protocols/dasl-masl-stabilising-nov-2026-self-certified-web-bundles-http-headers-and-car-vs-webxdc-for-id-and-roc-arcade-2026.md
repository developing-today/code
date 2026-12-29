# DASL MASL (`Stabilising`, Nov 2026): Self-Certified Web Bundles, Verifiable HTTP Headers, and CAR/RASL vs. Webxdc for `id` and `roc-arcade`

- **Slug**: `dasl-masl-stabilising-nov-2026-self-certified-web-bundles-http-headers-and-car-vs-webxdc-for-id-and-roc-arcade-2026`
- **Lane**: Research Library Lane 2 — Decentralization & Protocols
- **Status**: Completed
- **Last Researched**: `2026-12-25`
- **Next Refresh**: `2027-03-25`
- **Related Issues**: `Refs #20785`
- **Related Catalog Articles**:
  - [DASL STAR (STreaming ARchives) vs. DASL-CAR (CARv1) and BAO-Tree Verified Streaming (2026)](./dasl-star-streaming-archives-vs-carv1-and-bao-tree-verified-streaming-for-id-and-cloudflare-r2-2026.md)
  - [Webxdc ZIP Sandbox over Iroh vs. ROC Arcade Cartridge Distribution for `id` (2026)](./webxdc-zip-sandbox-over-iroh-vs-roc-arcade-cartridge-distribution-for-id-2026.md)
  - [Delta Chat v2 (2.48–2.69.1): Chatmail Relays & Webxdc Sandboxed P2P Mini-Apps over Iroh (2026)](./delta-chat-v2-248-to-2691-chatmail-relays-and-webxdc-sandboxed-p2p-mini-apps-over-iroh-2026.md)
  - [UCAN 1.0 Delegation & Invocation: DAG-CBOR, Varsig, Policy Attenuation & Offline Capabilities (2026)](./ucan-10-delegation-and-invocation-2025-2026-dag-cbor-varsig-policy-attenuation-and-offline-capabilities-2026.md)
  - [rsky Rust ATProto PDS Router and ATProto Spaces Alpha (LtHash) (2026)](./rsky-rust-atproto-pds-router-and-atproto-spaces-alpha-lthash-permissioned-data-for-id-and-cloudflare-2026.md)

---

## Executive Summary

**MASL (Metadata for Arbitrary Structures & Links)** (`https://dasl.ing/masl.html`, updated **November 20, 2026**, status **`Stabilising`**, edited by Robin Berjon & Juan Caballero) is the DASL suite's CBOR/DRISL metadata layer for **self-contained, self-certified content distribution**. Rather than treating decentralized web apps and documents like lossy filesystems (as `.zip` / Webxdc archives do), MASL inserts a deterministic DRISL document _between_ a CID and its resource(s), cryptographically binding **verifiable HTTP response headers**, **Web App Manifest** metadata, **DAG version history (`prev`)**, and optional **CAR header compatibility** to exact content-addressed payloads.

For `developing-today/code`, MASL cleanly solves a missing piece between **Webxdc** (monolithic ZIP mini-apps) and **`iroh-blobs` / Cloudflare R2** (raw content-addressed blobs):

1. **Use MASL Bundle Mode (`resources`)** as the canonical manifest schema when `id` or `roc-arcade` distributes multi-asset web/Wasm cartridges over content-addressed storage (`iroh-blobs`, R2, RASL, or CAR), unlocking **lazy, parallel, on-demand asset fetching** and verifiable `content-type` / CSP / `permissions-policy` headers without downloading a full ZIP upfront.
2. **Keep Webxdc (`.xdc`)** when strict single-file offline portability or Delta Chat interop is required, while mapping its metadata cleanly to MASL's Web App Manifest subset.
3. **Do NOT rely on MASL alone for runtime sandboxing**: MASL explicitly flags inline `sourceMappingURL` comments as an unverified gap and reminds implementers that host runtimes must enforce their own overriding CSP and opaque-origin isolation.

---

## 1. Architecture & Specification Design (Verified from `dasl.ing/masl.html`, Nov 20, 2026)

### 1.1 Single Mode (`src`) vs. Bundle Mode (`resources`)

A MASL document is a **DRISL** (deterministic CBOR) object wrapping one or more tag-42 DASL CIDs:

- **Single Mode (`src`)**: Top-level `src` field holds the resource's tag-42 CID; HTTP headers (and optional Web App Manifest fields for standalone documents like PDFs) sit at the root.
- **Bundle Mode (`resources`)**: Top-level `resources` map maps full `/`-prefixed URL paths to per-resource objects containing `src` (CID) and HTTP headers (`content-type`, etc.). If both `src` and `resources` appear, `src` **must be ignored**. HTTP headers placed on the root in Bundle Mode **must be ignored**.

### 1.2 Web-Native Bundle Processing Rules

MASL explicitly rejects filesystem metaphors in favor of web semantics:

- **Default Entry**: Strictly path `"/"` — implementations **must not** guess or fall back to `"/index.html"`.
- **Opaque Origin**: Loaded bundles receive an opaque origin; all internal links resolve relative to it.
- **No Directories**: Having `"/cats/reds/kitsune.jpg"` does **not** create `"/cats/"` or `"/cats/reds/"`. Full-path exact matching only.
- **Query Strings Ignored**: Internal bundle URL resolution uses only the pathname and ignores `?query=...`, enabling client-side internal parameter passing without breaking content-addressed lookups.
- **Transport Agnostic & Lazy**: CIDs can be fetched via **RASL** (`dasl.ing/rasl.html`), bundled in a **CAR** (`dasl.ing/car.html`), or resolved from `iroh-blobs` / Cloudflare R2—enabling partial, parallel, on-demand loading of arbitrarily large asset sets.

### 1.3 Verifiable HTTP Header Allowlist & `content-encoding` Ban

All HTTP header keys **must be lowercase** (other casings must be ignored). MASL defines a tight allowlist of 12 decentralized-safe headers:
`content-disposition`, `content-language`, `content-security-policy`, `content-type`, `link`, `permissions-policy`, `referrer-policy`, `service-worker-allowed`, `sourcemap`, `speculation-rules`, `supports-loading-mode`, `x-content-type-options`.

- **`content-encoding` is explicitly unsupported and MUST be ignored**: Every CID must address the canonical, uncompressed payload bytes; compression belongs strictly at the transport layer (HTTP/3, QUIC, or CDN transfer).
- **Internal-Only Reference Checks**: Both `sourcemap` and `speculation-rules` headers **must** point to another path in `resources` (otherwise ignored).

### 1.4 Web App Manifest, CAR, ATProto, Versioning & Namespacing

- **Web App Manifest**: Guarantees `background_color`, `categories`, `description`, `icons`, `id`, `name`, `screenshots`, `short_name`, and `theme_color`. In `icons` and `screenshots`, `src` must match a `resources` path, and `type` **must not be used** (MIME type comes solely from the referenced `resources` entry).
- **CAR Header Compatibility**: Embedding MASL directly in a CARv1 header requires setting `version: 1` and `roots: []` (array of tag-42 CIDs; neither has meaning to MASL, nor must `roots` match `resources`).
- **ATProto Compatibility**: Uses `$type: "ing.dasl.masl"` (already observed live on ATProto PDS hosts such as `pdsls.dev`). Notably, the spec points out that ATProto Lexicon cannot strictly validate `resources` because Lexicon lacks schemas for arbitrary map keys (`"resources": { "type": "unknown" }`).
- **DAG History & Extensions**: Optional `prev` (tag-42 CID) links to the prior MASL version; custom vocabularies should live under namespaced top-level keys (e.g., Storacha's content credentials with UCAN permissions, inclusion attestations, and CID equivalences).

---

## 2. Design Trade-Offs: MASL vs. Webxdc (ZIP) vs. CAR vs. STAR

| Dimension                      | DASL MASL (`Stabilising`, Nov 2026)                       | Webxdc (`.xdc` ZIP)                              | DASL-CAR (`.car`)                                | DASL STAR (`.star`)                                        |
| ------------------------------ | --------------------------------------------------------- | ------------------------------------------------ | ------------------------------------------------ | ---------------------------------------------------------- |
| **Primary Role**               | Self-certified web/app metadata & path-to-CID map         | Self-contained offline P2P mini-app archive      | Content-addressed DAG block stream               | Ordered flat `(key, value)` stream                         |
| **HTTP Semantics**             | 12 verifiable lowercase headers + opaque origin           | Implicit MIME by file extension; no HTTP headers | None (unless MASL is placed in CAR header)       | None (profile-defined `$type`)                             |
| **Partial / Parallel Loading** | **Yes** (fetch subset of CIDs on demand via RASL/Iroh/R2) | **No** (monolithic ZIP archive)                  | Sequential stream (CARv2 index rarely adopted)   | Sequential stream only                                     |
| **Compression Model**          | Uncompressed canonical CIDs; transport compression only   | ZIP deflate inside archive                       | Uncompressed blocks; outer transport compression | Uncompressed pairs; outer zstd/gzip (~2x smaller than CAR) |
| **Versioning & Provenance**    | Native `prev` CID chain + namespaced UCAN/attestations    | Out-of-band / chat-message scoped                | `roots` CIDs only (no built-in `prev`)           | External commitment (`LtHash` / BLAKE3)                    |

---

## 3. Failure Modes, Security Gaps & Spec Caveats

1. **Inline `sourceMappingURL` Escape Hatch**: MASL requires verifying that the `sourcemap` HTTP header resolves inside `resources`, _but_ the spec candidly notes that a JS/CSS file can still embed a `sourceMappingURL` comment pointing to an external URL—host CSP must block outbound fetches.
2. **CSP Override & Header Reflection Attacks**: Reflecting arbitrary unlisted HTTP headers from an untrusted MASL document opens XSS/origin-confusion surfaces; hosts **must** enforce the 12-header allowlist and intersect any bundle-declared `content-security-policy` with a stricter host policy.
3. **Unfinished Fetch/Scheme Section**: As of November 20, 2026, `dasl.ing/masl.html` still contains an editorial TODO (`Specify a scheme and fetch rules properly.`), meaning URI scheme conventions and Service Worker fetch interception details are not yet finalized.
4. **ATProto Lexicon Validation Gap**: Because `resources` is typed as `"unknown"` in `ing.dasl.masl`, ATProto relays/PDSs will not reject malformed `resources` maps at Lexicon validation time—consumers must run a dedicated MASL/DRISL validator.
5. **Fact vs. Speculation**: All MASL rules, field names, header allowlists, `content-encoding` ban, and Lexicon limitations are directly verified from `https://dasl.ing/masl.html` (2026-11-20) and live `ing.dasl.masl` PDS records (`pdsls.dev`). No independent performance benchmarks comparing MASL+RASL vs. Webxdc ZIP load times exist yet.

---

## 4. Cross-Platform, Wasm, Android & Cloudflare Implications

- **Android & Browser (`id` / `roc-arcade`)**: Because MASL bans `content-encoding` inside CIDs and mandates opaque-origin `/` routing, a single Rust/Wasm or Kotlin/Android `WebViewAssetLoader` (or browser Service Worker) can verify every fetched asset against its CID (or BLAKE3/BAO-Tree hash) before serving it with the exact MASL `content-type` and CSP headers—without unpacking a ZIP to disk.
- **Cloudflare R2 & Workers**: Storing individual assets by CID/hash in R2 and serving a tiny DRISL MASL manifest lets Cloudflare Workers edge-cache immutable assets forever (`Cache-Control: immutable`) while applying gzip/brotli at the HTTP/3 transport layer.

---

## 5. Concrete Relevance to `developing-today/code`

| Surface / Project                               | Decision / Action                                                                                  | Rationale                                                                                                                                                 |
| ----------------------------------------------- | -------------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **`roc-arcade` Cartridge Manifests (`#28437`)** | **Adopt MASL Bundle Mode (`resources` + Web App Manifest + `prev` CID)** alongside `iroh-blobs`/R2 | Eliminates filesystem-guessing (`index.html`), supports lazy streaming of large Wasm/audio/sprite assets, and gives cryptographic `prev` version lineage. |
| **`id` Sandboxed Mini-Apps & Shared Docs**      | **Use MASL for content-addressed web bundles; keep Webxdc only for Delta Chat interop**            | Verifiable `content-type` and `permissions-policy` headers + UCAN content-credential namespacing fit `id`'s capability model cleanly.                     |
| **Cloudflare Workers / R2 Asset Gateway**       | **Enforce MASL's 12-header allowlist + host-side CSP + ignore `content-encoding`**                 | Prevents header-reflection attacks and `sourceMappingURL` leaks while maximizing R2/CDN deduplication across versions.                                    |

---

## 6. Primary Sources

1. Robin Berjon & Juan Caballero, _MASL — Metadata for Arbitrary Structures & Links_ (DASL, `Stabilising`, updated 2026-11-20): https://dasl.ing/masl.html
2. Robin Berjon & Juan Caballero, _CAR — Content-Addressable aRchives_ (DASL, `Stable`, updated 2026-02-11): https://dasl.ing/car.html
3. Live ATProto `ing.dasl.masl` record example on PDSls (2026-02-21): https://pdsls.dev/at://did:plc:2tqqxubv2lu4ahj35ysjer2r/ing.dasl.masl/3mfebv6bezy2a
4. Boris Mann, _Metadata for Arbitrary Structures & Links (MASL) notes_ (2026-10-08): https://bmannconsulting.com/notes/masl/
