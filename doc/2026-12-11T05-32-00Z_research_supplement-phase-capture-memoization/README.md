# Research Supplement: Phase Capture (`ID-PCAP-v1`) & Content-ID Memoization (Track G §3 & §5)

- **Annotates (frozen record)**: `doc/2026-12-02T19-30-00Z_research_track-g-purity-reproducibility-taxonomy/README.md` (§3 _Phase Capture & Deterministic Replay Format (`ID-PCAP-v1`)_ & §5 _Content-ID Memoization & Embed / Reuse / Remix / Transpose_)
- **Tracking**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Cells covered**: `G7` (Domain-separated BLAKE3 commitments for `PhaseRecord` chains), `G8` (Supply-chain & replay attestations — SLSA v1.0 Provenance), `G9` (Content-ID action caching & hermetic memoization — Bazel Remote Caching & Nix)
- **Audit date**: `2026-12-11` (all external primary URLs verified live HTTP 200)

## 1. Purpose & Non-Duplication Boundary

Track G §3 specified `ID-PCAP-v1` for recording non-deterministic phase inputs so higher-level pipelines (`L4`–`L6`) remain deterministically replayable offline, and §5 mapped content-ID memoization across purity levels `L1`–`L6`. This supplement anchors those mechanics in the [BLAKE3 Specification](https://github.com/BLAKE3-team/BLAKE3-specs), [SLSA v1.0 Specification](https://slsa.dev/spec/v1.0/), [Bazel Remote Caching](https://bazel.build/remote/caching), and the [Nix Manual](https://nixos.org/manual/nix/stable/).

## 2. Domain-Separated BLAKE3 Commitments (`G7`)

Per the [BLAKE3 Specification](https://github.com/BLAKE3-team/BLAKE3-specs), BLAKE3 natively supports **keyed hashing** and **key derivation (`derive_key`)** with explicit domain-separation context strings (`"id.pcap.v1.phase-record"`, `"id.pcap.v1.action-key"`, `"id.pcap.v1.redacted-input"`):

- **Preventing Cross-Protocol Hash Confusion**: Using BLAKE3's built-in context-string KDF mode ensures a `PhaseRecord` digest can never collide with a Track B blob hash or a `ProgramSnapshot` hash even if their raw byte payloads happen to be identical.
- **Verified Streaming of Large Phase Payloads**: Because BLAKE3 is internally a binary Merkle tree over 1 KiB chunks, large captured inputs (e.g., an ingested dataset or external HTTP response body) can be streamed and incrementally verified during offline replay without buffering the entire artifact in memory.

## 3. Replay Provenance via SLSA v1.0 (`G8`)

The [SLSA v1.0 Specification](https://slsa.dev/spec/v1.0/) models build/execution provenance as signed **in-toto statements** binding a **subject** (output artifact digest) to its `buildType`, external parameters, resolved dependencies (input digests), and builder identity:

- **Mapping to `ID-PCAP-v1` & `IDEA-0016` Receipts**: Treating each `PhaseRecord` receipt as a SLSA-shaped provenance envelope separates _what was requested_ (`externalParameters`: world manifest + user inputs) from _what actually resolved_ (`resolvedDependencies`: exact `BLAKE3` digests of captured external responses). Verifiers can audit whether a replay matched bit-for-bit without re-contacting external networks.

## 4. Content-ID Memoization: Bazel & Nix Precedents (`G9`)

Both [Bazel Remote Caching](https://bazel.build/remote/caching) and [Nix](https://nixos.org/manual/nix/stable/) prove that sound memoization requires hashing the **complete closure of inputs** (code + toolchain/ABI version + environment + normalized input digests):

| Purity Level (Track G §2)       | Cache Key Composition                                       | Safe Sharing Scope                                                          |
| ------------------------------- | ----------------------------------------------------------- | --------------------------------------------------------------------------- |
| `L1`–`L2` (Pure / Seeded)       | `H(world_wasm_digest, plaza_abi_ver, input_digest, seed)`   | Globally shareable across peers & hubs (Bazel CAS / Nix binary cache model) |
| `L3`–`L4` (Captured External)   | `H(world_wasm_digest, plaza_abi_ver, phase_capture_digest)` | Shareable only among peers authorized to view the captured phase inputs     |
| `L5`–`L6` (Live / Non-Hermetic) | Uncacheable without explicit `ID-PCAP-v1` freeze            | Local/ephemeral only until promoted to a signed capture                     |

## 5. Primary Sources (Verified Live 2026-12-11)

- [BLAKE3 Cryptographic Hash Function Specifications](https://github.com/BLAKE3-team/BLAKE3-specs)
- [SLSA v1.0 — Supply-chain Levels for Software Artifacts](https://slsa.dev/spec/v1.0/)
- [Bazel — Remote Caching & Content-Addressed Action Cache](https://bazel.build/remote/caching)
- [Nix Package Manager Manual](https://nixos.org/manual/nix/stable/)
