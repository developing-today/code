# DASL STAR (STreaming ARchives) vs. DASL-CAR (CARv1) and BAO-Tree Verified Streaming for `id`, `fleet`, and Cloudflare R2 (2026)

- **Slug**: `dasl-star-streaming-archives-vs-carv1-and-bao-tree-verified-streaming-for-id-and-cloudflare-r2-2026`
- **Lane**: Research Library Lane 2 — Decentralization & Protocols
- **Status**: Completed
- **Last Researched**: `2026-12-25`
- **Next Refresh**: `2027-03-25`
- **Related Issues**: `Refs #20785`
- **Related Catalog Articles**:
  - [BLAKE3 1.8.0–1.8.9 and BAO-Tree Verified Streaming (2026)](./blake3-180-to-189-and-bao-tree-2025-2026-hazmat-api-wasm-simd-supply-chain-and-avx512-hardening-2026.md)
  - [iroh-blobs 0.105 Store-from-Client and Crash-Consistency with redb (2026 Refresh)](./iroh-blobs-0105-store-from-client-and-crash-consistency-redb-2026-refresh.md)
  - [rsky Rust ATProto PDS Router and ATProto Spaces Alpha (LtHash) (2026)](./rsky-rust-atproto-pds-router-and-atproto-spaces-alpha-lthash-permissioned-data-for-id-and-cloudflare-2026.md)
  - [Willow Transfer Protocol (WTP) Oct 2026: BAB Verifiable Slices & iroh-willow](./willow-transfer-protocol-wtp-oct-2026-bab-verifiable-slices-relative-meadowcap-and-iroh-willow-2026.md)
  - [NATS 2.15 JetStream Object Store vs. iroh-blobs 0.105 Verified Streaming (2026)](./nats-215-jetstream-object-store-vs-iroh-blobs-0105-verified-streaming-2026.md)

---

## Executive Summary

On **December 11, 2026**, the DASL specification suite moved **STAR (STreaming ARchives)** (`application/vnd.dasl.star`, `.star`) to **`Stabilising`** status (`https://dasl.ing/star.html`), signaling that no further breaking wire-format changes are expected. Originating from Microcosm's `STAR-lite` experiment for ATProto public repository backfills, STAR strips away content-addressed per-block CIDs and Merkle Search Tree (MST) framing in favor of an explicitly ordered, deterministic stream of length-prefixed `(key, value)` byte pairs framed with a 4-byte magic header (`0x2A 0x6C 0x01 0x00`), a DRISL metadata map carrying a required `$type` profile key, per-pair `0x01` continuation bytes, and a mandatory `0x00` end-of-archive sentinel.

For `developing-today/code`, STAR fills a distinct architectural niche between **DASL-CAR (CARv1)** and **BAO-Tree / `iroh-blobs` verified streaming**:

1. **Use STAR (`.star`)** for flat, ordered key-value snapshots and bulk exports (e.g., `LtHash`-committed permissioned spaces, local-first database checkpoints, and cold Cloudflare R2 archive objects) where per-record 36-byte CIDs are incompressible dead weight and integrity is supplied by an outer BLAKE3 digest or homomorphic set hash (`LtHash`).
2. **Keep BAO-Tree (`iroh-blobs` / BLAKE3 16 KiB outboards)** for large binary artifacts, media, game cartridges, and Nix NARs where untrusted-peer streaming requires **sub-16 KiB tampered-chunk detection** and verified random-access range reads.
3. **Keep DASL-CAR (`.car`)** strictly at IPLD/ATProto DAG interoperability boundaries where content-addressed block graphs and `roots` arrays are mandated by external protocols.

---

## 1. History & Evolution (2025–2026)

- **IPLD CARv1 to DASL-CAR (Feb 11, 2026)**: Originally specified inside IPLD, CARv1 became the default archive format for IPFS and ATProto repository exports (`application/vnd.ipld.car`). A CARv2 specification added an index trailer for random seeks, but saw limited adoption and was intentionally excluded when DASL standardized CAR (`https://dasl.ing/car.html`, status `Stable`, updated 2026-02-11) around strict 36-byte DASL CIDs and DRISL headers.
- **Production Pain in ATProto ("War on CARs", Sep 2026)**: Operating full-network ATProto data services (`microcosm.blue` / `hubble`), Fig Schleihauf documented recurring real-world CAR failure modes: unverified blocks, unlinked/garbage blocks, arbitrary block ordering breaking single-pass streaming, and heavy compression overhead from shipping deterministic MST internal nodes and 36-byte CIDs on every record.
- **STAR-lite to DASL STAR (Sep–Dec 2026)**: Proposed to DASL on September 30, 2026 (`https://tangled.org/dasl.ing/dasl.ing/issues/21`) and iterated with ATProto maintainers (`@dholms.at`, `@bnewbold.net`) to align with **ATProto Spaces** (which replaces the MST with a flat `LtHash` set commitment, leaving no tree or DAG structure for CAR to index). After settling truncation detection (`0x01`/`0x00` control bytes vs. signed varints) in late October 2026, PR #55 merged the `Stabilising` spec at `https://dasl.ing/star.html` on **December 11, 2026**, with interop test vectors at `tangled.org/microcosm.blue/star`, a Rust reference library, a third-party Objective-C implementation, and a Go implementation (`cobalt/star`).

---

## 2. Architecture & Wire Format Comparison

### 2.1 Wire Layouts

**DASL STAR (`application/vnd.dasl.star`, `.star`)** — Verified from `https://dasl.ing/star.html` (2026-12-11):

```text
|------ header ------| |----------- data pairs -----------| | end |
[ magic | len | meta ] [ 0x01 | len | key | len | val ] *   [ 0x00 ]
```

- **Magic**: Fixed 4 bytes `0x2A 0x6C 0x01 0x00` (ASCII `*l` for "star lite", fixed version `1`, null byte). Guaranteed distinct from any valid CARv1 leading byte.
- **Length prefixes**: Strict `multiformats/unsigned-varint` (max 9 bytes / 63 integer bits, minimally encoded — only `0` may end in `0x00`).
- **Header metadata**: Length-prefixed **DRISL** map whose exact encoded byte length matches `len`. Contains one required reserved key: `"$type"` (text string selecting the Application Profile). Additional arbitrary DRISL keys are allowed.
- **Data pairs & terminal byte**: Every record is preceded by `0x01`, followed by `len(key) || key || len(val) || val`. Duplicate keys and empty keys/values are permitted; order is **explicitly significant**. A literal `0x00` byte ends the archive, and **no trailing padding or bytes** are permitted afterward.

**DASL-CAR (`application/vnd.ipld.car`, `.car`)** — Verified from `https://dasl.ing/car.html` (2026-02-11):

```text
|---- Header ----| |-------------------- Body --------------------|
[ len | DRISL ]    [ len | 36-byte DASL CID | block data ] *
```

- **Header**: Unsigned varint length (`> 0`) followed by a DRISL map containing mandatory `version: 1` (integer) and `roots: [CID...]` (array of tag-42 DASL CIDs, may be empty). Authors are encouraged to embed MASL metadata in the header.
- **Body**: Zero or more blocks, each with `len >= 36`, a fixed 36-byte DASL CID, and `len - 36` payload bytes. Stream terminates cleanly on EOF (no explicit end-of-archive sentinel).

**BAO-Tree Verified Streaming (`iroh-blobs` / BLAKE3)** — Verified from `https://www.iroh.computer/blog/blob-store-design-challenges`:

```text
[ Root 32-byte BLAKE3 Hash ]  <-- verified out-of-band / ticket
Data file:     [ 16 KiB chunk group 0 ][ 16 KiB chunk group 1 ] ...  (raw bytes, usable as-is on disk)
Outboard file: [ Flattened BLAKE3 binary Merkle parent hashes down to 16 KiB chunk groups ]
Wire stream:   [ Interleaved parent hash pairs + 16 KiB chunk groups for requested byte ranges ]
```

### 2.2 Side-by-Side Comparison Matrix

| Dimension                        | DASL STAR (`.star`)                                 | DASL-CAR / CARv1 (`.car`)                          | BAO-Tree (`iroh-blobs`)                           |
| -------------------------------- | --------------------------------------------------- | -------------------------------------------------- | ------------------------------------------------- |
| **Primary Data Model**           | Ordered flat `(key, value)` byte pairs              | Unordered/DAG content-addressed blocks             | Single arbitrary byte blob (range-addressable)    |
| **Per-Item Integrity**           | None (delegated to profile / outer hash / `LtHash`) | 36-byte SHA-256 CID per block (optional at parser) | 16 KiB chunk-group BLAKE3 Merkle proof            |
| **Truncation Detection**         | Explicit `0x00` terminal byte; no trailing bytes    | None at format level (EOF ends stream silently)    | Exact byte-length committed in BLAKE3 root        |
| **Ordering Semantics**           | Explicitly significant & deterministic              | Unspecified in CARv1 (ATProto pre-order is WIP)    | Fixed byte-offset order; arbitrary range seeks    |
| **Per-Record Framing Overhead**  | `1 + varint(k) + varint(v)` bytes (~3–5 B)          | `varint(len) + 36` bytes (~38 B + MST nodes)       | ~0.4% outboard overhead (64 B per 16 KiB)         |
| **Random Access / Partial Sync** | Sequential stream only                              | Sequential stream (CARv2 index rarely adopted)     | Native verified byte-range & bitfield resume      |
| **Spec Maturity (Dec 2026)**     | `Stabilising` (`dasl.ing/star.html`)                | `Stable` (`dasl.ing/car.html`)                     | Production Rust crate (`bao-tree` / `iroh-blobs`) |

---

## 3. Design Trade-Offs & Failure Modes

### 3.1 STAR Failure Modes & Security Guards

- **Zero Per-Pair Integrity**: STAR intentionally omits per-pair hashes. If an application streams a `.star` file over untrusted peers or caches it in Cloudflare R2 without an application profile binding an outer digest, `LtHash`, or deterministic tree root, corruption or tampering is undetectable until full consumption (or never).
- **Non-Strict Varint & CBOR Parser Bugs**: The STAR spec explicitly warns that many off-the-shelf LEB128 varint decoders accept overlong encodings (trailing `0x00` bytes or `> 9` bytes / `> 63` bits) and generic CBOR decoders accept non-DRISL types. Where deterministic archive hashing is relied upon (e.g., signing the `.star` bytes), non-strict parsing creates signature-malleability and consensus-split vulnerabilities.
- **Fatal-on-Error & Unbounded Sizes**: Any parser error must abort the entire archive. Like CAR, STAR defines no format-level maximum on header, key, or value byte lengths—every production parser (especially in Cloudflare Workers or mobile clients) **must** enforce configurable hard caps to prevent OOM DoS.
- **No Native Partial-Range Verification**: Unlike BAO-Tree, you cannot verify byte offset `50 MB..51 MB` of a `.star` file without either wrapping the `.star` blob itself in a BAO-Tree outboard or splitting snapshots into chunked archives.

### 3.2 CARv1 Failure Modes Documented in Production

- **Silent Truncation**: Because CARv1 terminates on EOF with no end marker, a truncated HTTP response or dropped disk write can parse as a syntactically valid CAR missing tail blocks unless the consumer verifies full DAG reachability from `roots`.
- **Unlinked & Unverified Blocks**: `dasl.ing/car.html` explicitly notes that roots need not cover the entire DAG, extra unlinked blocks may appear, and parsers often delegate CID verification—meaning naive consumers can ingest forged or garbage blocks.
- **Incompressible Overhead**: Shipping 36-byte random-looking SHA-256 CIDs on every record plus internal MST nodes defeats zstd/gzip compression on small-record repositories.

### 3.3 BAO-Tree Trade-Offs

- **Two-Artifact Storage Complexity**: Keeping raw data separate from the `.bao` outboard lets the OS read media/files directly without database overhead, but requires crash-consistent coordination (e.g., `redb` metadata + filesystem blobs in `iroh-blobs`) and does not natively express structured `(key, value)` collections without an archive layer inside the blob.

---

## 4. Benchmarks, Empirical Adoption & Fact vs. Claim Audit

- **Verified Spec Facts**:
  - STAR magic bytes `0x2A 0x6C 0x01 0x00`, `0x01`/`0x00` control bytes, strict 9-byte/63-bit unsigned varints, DRISL header with required `$type`, media type `application/vnd.dasl.star`, and `Stabilising` status are directly verified in `https://dasl.ing/star.html` (2026-12-11).
  - CARv1's lack of end-of-stream marker, 36-byte fixed DASL CID, exclusion of CARv2, and `Stable` status are directly verified in `https://dasl.ing/car.html` (2026-02-11).
  - BAO-Tree's 16 KiB chunk-group outboard granularity (detecting tampered bytes within at most 16 KiB) and `redb` + filesystem split are verified in `https://www.iroh.computer/blog/blob-store-design-challenges`.
- **Maintainer / Community Operational Reports (Not Independently Benchmarked by Us)**:
  - In DASL issue #21 (`https://tangled.org/dasl.ing/dasl.ing/issues/21`), Microcosm reported serving **260M `STAR-lite` archives vs. 6M CAR archives** from `hubble`, with repositories compressing to **"a bit under half the size compared to CARs"** (~2x smaller, also cited in the FOSDEM 2027 talk abstract). Importantly, the author explicitly caveats that this is _not_ strictly apples-to-apples because `STAR-lite` omits the MST entirely (relying on deterministic client-side reconstruction from the sorted records).
- **Speculation / Open Questions**:
  - The `Application profiles` section of `dasl.ing/star.html` is still marked `TODO` as of December 11, 2026; exact profile conventions for ATProto Spaces (`LtHash` verification metadata) and lossless CAR-in-STAR framing are still being finalized.

---

## 5. Standards, RFCs & Cross-Platform / Wasm / Android Implications

- **Standards & Drafts**:
  - DASL STAR (`https://dasl.ing/star.html`, Dec 11, 2026, `Stabilising`)
  - DASL CAR (`https://dasl.ing/car.html`, Feb 11, 2026, `Stable`), DASL CID (`https://dasl.ing/cid.html`), DASL DRISL (`https://dasl.ing/drisl.html`), DASL MASL (`https://dasl.ing/masl.html`)
  - `multiformats/unsigned-varint` (`https://github.com/multiformats/unsigned-varint`)
  - IETF `draft-holmgren-at-repository-02` (June 2026, `https://datatracker.ietf.org/doc/draft-holmgren-at-repository/02/`), which still specifies CARv1/DRISL for ATProto MST repositories
- **Cross-Platform, Wasm & Android**:
  - **Tiny Parser Footprint**: A compliant STAR streaming reader/writer needs only a strict 9-byte unsigned-varint codec and a DRISL header decoder (zero SHA-256 hashing in the framing loop), making it trivial to compile into a sub-20 KiB Rust `wasm32-unknown-unknown` module for Cloudflare Workers or browsers, and lightweight on Android/iOS (evidenced by early Rust, Go `cobalt/star`, and Objective-C implementations).
  - **Composing STAR + BAO-Tree**: Because a `.star` file is a deterministic flat byte stream, it composes cleanly _inside_ a BAO-Tree / `iroh-blobs` blob: STAR provides the structured `(key, value)` framing and ~2x compression friendliness, while BAO-Tree provides 16 KiB verified streaming and resumable P2P transfer on flaky Android mobile networks.

---

## 6. Concrete Relevance to `developing-today/code`

| Target System                                            | Recommended Format                                                     | Rationale & Guardrails                                                                                                                                                                                                                        |
| -------------------------------------------------------- | ---------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **`id` (Permissioned Spaces & `LtHash` Snapshots)**      | **STAR (`.star`) + `LtHash` / outer BLAKE3**                           | Flat key-value spaces have no DAG/MST for CAR to index. STAR cuts framing overhead and gives deterministic exports with explicit `0x00` truncation detection. Always bind an outer BLAKE3 hash or `LtHash` commitment in the `$type` profile. |
| **`id` / `fleet` (Large Blobs, Media, Game Cartridges)** | **BAO-Tree (`iroh-blobs`)**                                            | Requires 16 KiB verified streaming, resumable bitfield sync, and zero-copy filesystem playback on Android/desktop.                                                                                                                            |
| **Cloudflare R2 & Workers (Cold Snapshots & Sync)**      | **STAR (`.star`) for KV exports; BAO-Tree outboard for large objects** | Workers have strict CPU/memory budgets; STAR streams sequentially with minimal RAM and no per-block SHA-256 overhead, while strict length caps protect Workers from OOM.                                                                      |
| **Cloudflare Nix Binary Cache**                          | **Keep NAR + BLAKE3 / BAO-Tree**                                       | Nix store paths are single-file/directory trees requiring verifiable random-access streaming; STAR adds no benefit over NAR + BAO-Tree here.                                                                                                  |
| **ATProto / IPLD External Interop**                      | **DASL-CAR (`.car`)**                                                  | Required when interoperating with existing ATProto MST relays or IPLD tools; validate all 36-byte CIDs and reject unlinked blocks on ingest.                                                                                                  |

---

## 7. Primary Sources

1. Fig Schleihauf, _STAR — STreaming ARchives_ (DASL, `Stabilising`, updated 2026-12-11): https://dasl.ing/star.html
2. Robin Berjon & Juan Caballero, _CAR — Content-Addressable aRchives_ (DASL, `Stable`, updated 2026-02-11): https://dasl.ing/car.html
3. DASL Issue #21, _STAR: ordered key-value archive format_ (Tangled, 2026-09-30): https://tangled.org/dasl.ing/dasl.ing/issues/21
4. FOSDEM 2027 Schedule, _Get your spec adopted in 10 easy ~~steps~~ months!_ (STAR stabilization & ATProto Spaces adoption): https://fosdem.org/2027/schedule/event/fosdem-2027-11680-get-your-spec-adopted-in-10-easy-steps-months/
5. AT Protocol Specification, _Repository — CAR File Serialization_: https://atproto.com/specs/repository
6. D. Holmgren & B. Newbold, _Authenticated Transfer Protocol: Repository_ (`draft-holmgren-at-repository-02`, IETF Datatracker, 2026-06-04): https://datatracker.ietf.org/doc/draft-holmgren-at-repository/02/
7. Iroh Blog, _Blob store design challenges_ (BAO-Tree 16 KiB chunk groups, outboards & `redb`, 2025-03-12): https://www.iroh.computer/blog/blob-store-design-challenges
