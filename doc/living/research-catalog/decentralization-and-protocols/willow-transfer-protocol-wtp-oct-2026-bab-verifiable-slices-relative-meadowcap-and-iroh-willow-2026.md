# Willow Transfer Protocol (WTP Oct 2026 Proposal): Bab-Verifiable Slices, Relative Meadowcap Encodings & `willow-go` / `iroh-willow` Readiness

> **Status**: Living Research Reference (`Lane 2 — Decentralization & Protocols`)
> **Verified**: 2026-12-24
> **Primary Targets**: `id`, `fleet`, `super`, `atlas` (local-first sync, verifiable partial payload streaming, capability-scoped replication)
> **Related Catalog Entries**:
>
> - [Willow Protocol & Meadowcap Final 2026 (3D RBSR, LCMUX, Drop Format & Willow'25)](./willow-protocol-and-meadowcap-final-2026-3d-rbsr-lcmux-drop-format-and-willow25-2026.md)
> - [Willow Protocol Codeberg Migration, `willow-go` Gomobile & Test Vectors (2026 Refresh)](./willow-protocol-codeberg-migration-willow-go-gomobile-and-test-vectors-2026-refresh.md)
> - [Bao-Tree 16 KiB Outboard Bitfields & Willow'25 Range Reconciliation (2026)](./bao-tree-16kib-outboard-bitfields-and-willow25-range-reconciliation-2026.md)
> - [Meadowcap Capabilities vs. Keyhive and UCAN for `id`](./meadowcap-capabilities-vs-keyhive-and-ucan-for-id.md)
> - [Willow Test Vectors Conformance and Rust vs. Go for `id` Starter](./willow-test-vectors-conformance-and-rust-vs-go-for-id-starter.md)

## Executive Summary

The [Willow Transfer Protocol (WTP) specification](https://willowprotocol.org/specs/wtp/) reached **Proposal** status on **October 16, 2026**, closing the transport-layer specification gap between the abstract Willow data model and concrete peer-to-peer replication of `Entries` and verifiable partial `Payload` streams. Unlike bulk blob-transfer layers that force full-object retrieval before verification, WTP mandates that `hash_payload` belong to the **Bab** hash family (for example, `WILLIAM3` / `bab_rs`) so peers can stream and cryptographically verify arbitrary payload slices using chunk coordinates (`start`, `length`, `k`-grouping, `left_skip`, and `right_skip`), while dynamically toggling eager versus lazy delivery via `UpdatePayloadLazyness` and compressing repeated authorization material through relative Meadowcap encodings.

On the implementation side as of late December 2026, ecosystem readiness splits cleanly by runtime and transport scope:

- **Rust + Iroh (`n0-computer/iroh-willow`)**: Provides the minimal Rust reference combining Willow, Meadowcap, and Confidential Sync directly over `iroh` (Apache-2.0/MIT) ([n0-computer/iroh-willow](https://github.com/n0-computer/iroh-willow)), making Rust the primary integration target for `id` and `fleet` sync daemons that need Confidential Sync today.
- **Pure-Go + Android AAR (`Deln0r/willow-go`)**: Achieves byte-for-byte conformance with `willow_rs v0.7.0` across 54 upstream Rust harness fixtures (including 4 Meadowcap delegation chains) and **3,592 official `willow_test_vectors`** (tracked from Codeberg after the GitHub mirror archived in August 2026), and builds a 4-ABI Android AAR via `gomobile bind` (`arm64-v8a`, `armeabi-v7a`, `x86`, `x86_64` on NDK 27 + OpenJDK 26) ([Deln0r/willow-go](https://github.com/Deln0r/willow-go); [meadowcap Go package](https://pkg.go.dev/github.com/Deln0r/willow-go/meadowcap)). However, Confidential Sync remains **Phase 2 / not yet implemented** (`cmd/willow-sync-demo` is ad-hoc), so Go/Android builds cannot yet replace `willow_rs` or `willow-js` for full Confidential Sync.

## 1. Willow Transfer Protocol (WTP) Architecture (Oct 16, 2026 Proposal)

The [Willow Transfer Protocol (WTP) spec](https://willowprotocol.org/specs/wtp/) defines how two peers synchronize `Entries` and `Payload` slices across a connection while keeping wire-encoding details modular (defined separately/last in the spec).

### 1.1 Bab Hash-Family Requirement for `hash_payload`

WTP imposes an explicit cryptographic parameter constraint: `hash_payload` **must** be a member of the **Bab** family of hash functions (such as `WILLIAM3` / `bab_rs`). This requirement unlocks verified streaming of arbitrary sub-ranges without requiring a peer to fetch or buffer an entire payload before validating bytes, aligning Willow's transfer layer with outboard/verified-slice patterns documented in [Bao-Tree 16 KiB Outboard Bitfields & Willow'25 Range Reconciliation](./bao-tree-16kib-outboard-bitfields-and-willow25-range-reconciliation-2026.md).

### 1.2 The 8 Core Logical Messages

WTP organizes peer exchange around eight logical message types:

| Message                        | Direction / Role      | Key Semantics & Control Fields                                                                                                                                                                                                       |
| :----------------------------- | :-------------------- | :----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `RequestEntries`               | Requester → Responder | Requests entries within an `AreaSlice`; carries `allow_symmetric_rbsr` flag and optional `WtpMessageId` provenance metadata to track symmetric RBSR progress.                                                                        |
| `RespondToRequestEntries`      | Responder → Requester | Responds to an entry request, initiating or coordinating entry delivery for the requested area.                                                                                                                                      |
| `RequestPayloadSlice`          | Requester → Responder | Requests a specific verifiable byte/chunk slice of an entry's payload.                                                                                                                                                               |
| `RespondToRequestPayloadSlice` | Responder → Requester | Responds to an explicit payload slice request.                                                                                                                                                                                       |
| `SendEntry`                    | Sender → Receiver     | Transmits an authorized `Entry` record (using relative capability encodings to reduce per-entry overhead).                                                                                                                           |
| `SendPayloadSlice`             | Sender → Receiver     | Streams Bab-verifiable slice bytes parameterized by `start` and `length` (in Bab chunks), `k`-grouping, `left_skip`, and `right_skip`. The first `SendPayloadSlice` for a `SendEntry` uses `start=0`, `left_skip=0`, `right_skip=0`. |
| `UpdatePayloadLazyness`        | Receiver → Sender     | Dynamically adjusts eager vs. lazy payload transfer preferences mid-session so receivers can suppress or resume automatic payload pushes.                                                                                            |
| `CancelOwnRequest`             | Requester → Responder | Cancels an in-flight request cleanly without tearing down the underlying transport session.                                                                                                                                          |

### 1.3 Relative Meadowcap Encodings

To avoid repeating full capability delegation chains on every transmitted `Entry` or request, WTP pairs with two relative encoding primitives specified in the [WTP proposal](https://willowprotocol.org/specs/wtp/):

1. **`EncodeMeadowcapAuthorisationTokenRelative`**: Encodes an authorization token relative to the previously transmitted token and the current `Entry`, stripping redundant namespace, subspace, and delegation prefixes across adjacent entries.
2. **`EncodeReadCapabilityRelative`**: Encodes read-mode `McCapabilities` relative to prior session state, minimizing capability overhead on repeated `RequestEntries` and `RequestPayloadSlice` exchanges.

## 2. Implementation Readiness Matrix (Late 2026)

| Implementation                         | Language / License                          | Scope & Sync Support                                                                                                                                        | Conformance & Mobile / Runtime Notes                                                                                                                                                                                                                                                                                                                                             | Primary Source                                                                                                        |
| :------------------------------------- | :------------------------------------------ | :---------------------------------------------------------------------------------------------------------------------------------------------------------- | :------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | :-------------------------------------------------------------------------------------------------------------------- |
| **`n0-computer/iroh-willow`**          | Rust (Apache-2.0 / MIT)                     | Minimal implementation combining Willow, Meadowcap, and **Confidential Sync** over `iroh`.                                                                  | Preferred Rust foundation for `id` / `fleet` when Confidential Sync over QUIC/Iroh is required today.                                                                                                                                                                                                                                                                            | [GitHub](https://github.com/n0-computer/iroh-willow)                                                                  |
| **`Deln0r/willow-go`**                 | Pure Go, no cgo (MIT; mirrored on Codeberg) | Willow data model, Meadowcap capabilities, and Willow'25 bundle. **Confidential Sync is Phase 2 / not yet implemented** (`cmd/willow-sync-demo` is ad-hoc). | Byte-for-byte compatible with `willow_rs v0.7.0` across 54 Rust harness fixtures (4 Meadowcap delegation chains) and **3,592 official `willow_test_vectors`** (358 yay + 584 nay area codec vectors, 242 area grouping vectors). Builds 4-ABI Android AAR via `gomobile bind` (`arm64-v8a`, `armeabi-v7a`, `x86`, `x86_64`, NDK 27 + OpenJDK 26, `classes.jar` + `libgojni.so`). | [GitHub](https://github.com/Deln0r/willow-go), [pkg.go.dev](https://pkg.go.dev/github.com/Deln0r/willow-go/meadowcap) |
| **Upstream `willow_rs` / `willow-js`** | Rust / JS                                   | Reference implementations recommended by `willow-go` README for Confidential Sync.                                                                          | Canonical baseline (`willow_rs v0.7.0`) against which `willow-go` verifies wire conformance; Codeberg hosts active `willow_test_vectors` after the Aug 2026 GitHub mirror archive.                                                                                                                                                                                               | [WTP Spec](https://willowprotocol.org/specs/wtp/), [willow-go README](https://github.com/Deln0r/willow-go)            |

### Negative Test Vectors as a Production Gate

The `willow-go` conformance run against the 3,592 official `willow_test_vectors` (including 584 negative area codec vectors) demonstrates why negative-vector fuzzing is non-negotiable for any Willow parser we ship in `developing-today/code`: negative vectors directly surfaced two real decoder bugs in `willow-go`—a huge component length panic and an out-of-reference relative area decode—both subsequently fixed ([Deln0r/willow-go](https://github.com/Deln0r/willow-go)). Any future Rust or Go WTP / relative-Meadowcap decoder in `id` should enforce both positive and negative Codeberg vector suites in CI.

## 3. Architectural Implications for `developing-today/code`

1. **Adopt Rust (`iroh-willow` / `willow_rs`) as the Sync Authority; Use `willow-go` Only Where Confidential Sync Is Out of Scope**: Because `willow-go` explicitly defers Confidential Sync to Phase 2, `id` and `fleet` sync services should anchor on Rust (`iroh-willow` / `willow_rs`) for peer reconciliation, while tracking `willow-go` (`gomobile bind` 4-ABI AAR) as a candidate pure-Go codec/capability library or future Android client option once Confidential Sync lands.
2. **Gate WTP Adoption on Wire-Encoding Stabilization and Bab Hash Alignment**: Because the October 16, 2026 [WTP spec](https://willowprotocol.org/specs/wtp/) is at **Proposal** status with wire encoding finalized separately, avoid freezing long-term on-wire WTP framing in `id` until the wire encoding section stabilizes. Meanwhile, design internal storage/chunking abstractions around Bab-compatible verifiable slices (`start`, `length`, `k`-grouping, `left_skip`, `right_skip`) and lazy-vs-eager payload policies (`UpdatePayloadLazyness`) so adopting WTP requires minimal storage rework.
3. **Exploit Relative Meadowcap Encodings for High-Density Area Sync**: For `id` workloads syncing thousands of small entries under a shared namespace/subspace delegation, `EncodeMeadowcapAuthorisationTokenRelative` and `EncodeReadCapabilityRelative` provide the primary bandwidth win; preserve entry sort order across `SendEntry` batches so relative encoding achieves maximum prefix reuse.
4. **Track Codeberg Upstream Vectors in CI**: Because the GitHub mirror of `willow_test_vectors` was archived in August 2026, pin conformance harnesses to the active Codeberg upstream and include negative codec vectors alongside positive vectors.

## 4. Verification & Sources

- [Willow Transfer Protocol (WTP) Specification — Proposal (16.10.2026)](https://willowprotocol.org/specs/wtp/)
- [Deln0r/willow-go — Pure-Go Willow, Meadowcap & Willow'25 Implementation](https://github.com/Deln0r/willow-go)
- [pkg.go.dev — `github.com/Deln0r/willow-go/meadowcap` (Published Nov 3, 2026)](https://pkg.go.dev/github.com/Deln0r/willow-go/meadowcap)
- [n0-computer/iroh-willow — Minimal Rust Willow, Meadowcap & Confidential Sync over Iroh](https://github.com/n0-computer/iroh-willow)
