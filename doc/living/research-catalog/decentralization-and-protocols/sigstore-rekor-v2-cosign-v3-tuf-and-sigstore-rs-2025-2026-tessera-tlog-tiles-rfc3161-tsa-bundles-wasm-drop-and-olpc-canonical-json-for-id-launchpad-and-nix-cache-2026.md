# Sigstore Rekor v2, Cosign v3.0, TUF, and `sigstore-rs` (2025–2026): Tessera `tlog-tiles`, RFC 3161 Time Decoupling, Protobuf Bundles, Wasm Target Drop, and OLPC Canonical JSON for `id`, `launchpad`, and Cloudflare Nix Cache

- **Catalog lane**: Decentralization & Protocols (Research Library Lane 2)
- **Last verified**: 2026-12-26
- **Status**: Active living reference (Rekor v2 GA Oct 2025; Cosign v3.0 GA late 2025 / 2026 migrations; `sigstore-rs` May 2026)
- **Related issues**: `Refs #20785`
- **Primary targets**: `pkgs/id` (offline artifact & bundle verification), `launchpad` (release provenance), `fleet`, and the Cloudflare Nix binary cache

## 1. Executive Summary

Between October 2025 and late 2026, the Sigstore software-signing stack underwent its largest architectural shift since inception across three coordinated layers:

1. **Rekor v2 (`rekor-tiles` on Tessera, GA October 10, 2025)** replaced Trillian log servers and signers with a static, CDN-cacheable **C2SP `tlog-tiles`** architecture, rotated per-shard URLs distributed through TUF `SigningConfig`, removed online `Get-By-Log-Index` / `Get-By-Leaf-Hash` lookup endpoints, and decoupled signing time from the transparency log by delegating timestamps to an external **RFC 3161 Timestamp Authority (TSA)** ([Sigstore Blog: Rekor v2 GA](https://blog.sigstore.dev/rekor-v2-ga/); [Witness: Sigstore Rekor](https://witnesses.now/prior-art/sigstore-rekor/)).
2. **Cosign v3.0** flipped four v2.6 opt-in behaviors into defaults: self-contained `.sigstore.json` Protobuf JSON bundles (`--new-bundle-format`), explicit `trusted_root.json` loading (`--trusted-root`), TUF-derived `signing_config.json` service discovery (`--use-signing-config`), and in-toto DSSE statement attestations ([Safeguard.sh Cosign v3.0 Migration Guide 2026](https://safeguard.sh/resources/blog/cosign-v3-migration-guide-2026); [GoReleaser: Upgrading to Cosign v3](https://goreleaser.com/blog/cosign-v3/)).
3. **Rust client split (`sigstore-rs` vs. `sigstore-tuf`)**: In May 2026 (`ac9e577`, PR `#571`), `sigstore-rs` **dropped RustCrypto and the Wasm target** to align with Sigstore's algorithm set while upgrading to Rust `1.95.0` and `reqwest 0.13` ([GitHub `sigstore/sigstore-rs` Releases](https://github.com/sigstore/sigstore-rs/releases)). Concurrently, `sigstore-tuf` emerged as a focused TUF client implementing **securesystemslib / OLPC canonical JSON** (distinct from RFC 8785 JCS) with pluggable transports and download size caps ([Docs.rs `sigstore-tuf`](https://docs.rs/sigstore-tuf/latest/sigstore_tuf/)).

For **`id`**, **`launchpad`**, and the **Cloudflare Nix binary cache**, the takeaway is sharp: Rekor v2's offline-bundle + CDN-tile + TUF-root design is an excellent blueprint for verifying Nix NARs and release artifacts over Cloudflare R2/Workers, **but** browser/Wasm verifiers cannot rely on `sigstore-rs` after its May 2026 Wasm removal and must either verify bundles via a lean custom/pure-Rust verifier or pair `sigstore-tuf` with a Wasm-safe crypto layer.

## 2. Rekor v2 Architecture: Tessera `tlog-tiles` & Time Decoupling

### 2.1 Structural Changes from Rekor v1 to Rekor v2

| Dimension                                | Rekor v1 (Trillian)                                                                  | Rekor v2 (`rekor-tiles` / Tessera, GA Oct 2025)                                                                                                               | Operational & Security Effect                                                                                                                                                                                                                          |
| :--------------------------------------- | :----------------------------------------------------------------------------------- | :------------------------------------------------------------------------------------------------------------------------------------------------------------ | :----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **Backend & serving**                    | Trillian log server + log signer; single `rekor.sigstore.dev` URL abstracting shards | Tessera tile-based log (`C2SP tlog-tiles`); unique rotating shard URLs (`logYEAR-rev.rekor.sigstore.dev`)                                                     | Lower storage/compute cost; static tiles are fully CDN-cacheable, cutting egress ([Sigstore Blog](https://blog.sigstore.dev/rekor-v2-ga/))                                                                                                             |
| **Write API**                            | Multiple legacy REST endpoints                                                       | Single upload endpoint: `/api/v2/log/entries`                                                                                                                 | Simpler surface; returns `TransparencyLogEntry` with inclusion proof at upload ([Sigstore Client Spec](https://github.com/sigstore/architecture-docs/blob/main/client-spec.md))                                                                        |
| **Read / verification API**              | Supported online `Get-By-Log-Index` and `Get-By-Leaf-Hash`                           | Standardized tile + entry read API only; **no** `Get-By-Log-Index` / `Get-By-Leaf-Hash`; clients **SHOULD NOT** perform online v2 inclusion lookups           | Eliminates runtime log-query privacy leaks and availability coupling; proofs travel inside the bundle ([Sigstore Blog](https://blog.sigstore.dev/rekor-v2-ga/); [Client Spec](https://github.com/sigstore/architecture-docs/blob/main/client-spec.md)) |
| **Timestamp source**                     | Signed Entry Timestamp (SET) issued by Rekor itself                                  | Delegated to a separate **RFC 3161 TSA** (no SETs in v2)                                                                                                      | Clean separation of concerns: log proves inclusion/append-only history, TSA proves signing time ([Witness: Sigstore Rekor](https://witnesses.now/prior-art/sigstore-rekor/))                                                                           |
| **Shard discovery**                      | Often hardcoded to `rekor.sigstore.dev`                                              | Distributed via TUF `SigningConfig` and `TrustedRoot`; hardcoding shard URLs is prohibited                                                                    | Enables CT-style periodic shard rotation and freezing without breaking verifiers ([Sigstore Blog](https://blog.sigstore.dev/rekor-v2-ga/))                                                                                                             |
| **Public-good default (as of Nov 2026)** | Remains public-good signing default "for the foreseeable future"                     | Running in production (99.5% availability SLO) as opt-in; witness cosignatures announced as "implemented soon" at GA and not yet verified live as of Nov 2026 | Verifiers must keep **both** Rekor v1 and v2 entries in `trusted_root.json` during transition and upcoming PQ migration ([Witness: Sigstore Rekor](https://witnesses.now/prior-art/sigstore-rekor/))                                                   |

### 2.2 Offline Verification Flow & Hybrid Certificate Time Model

Sigstore's keyless flow intentionally decouples artifact lifetime from short-lived Fulcio X.509 leaf certificates ([Sigstore Client Spec](https://github.com/sigstore/architecture-docs/blob/main/client-spec.md); [Sigstore Bundle Format](https://docs.sigstore.dev/about/bundle/)):

1. The signer obtains a short-lived Fulcio X.509 certificate, signs the artifact digest (or in-toto DSSE statement), obtains an RFC 3161 timestamp, and posts canonically encoded signing metadata to `/api/v2/log/entries`.
2. Rekor v2 validates the signature and returns a `TransparencyLogEntry` containing the inclusion proof, which the signer persists inside a single Protobuf-defined **Sigstore Bundle** (`.sigstore.json`), serialized using canonical proto3 JSON with **`lowerCamelCase`** keys and **string enum values** ([Sigstore Client Spec](https://github.com/sigstore/architecture-docs/blob/main/client-spec.md)).
3. An offline verifier checks: (a) the RFC 3161 TSA's X.509 chain and signed timestamp against the Fulcio leaf certificate's validity window ("hybrid model"), (b) the leaf certificate's OIDC identity extensions against policy (`--certificate-identity-regexp`), (c) the `HashedRekord` inclusion proof against the out-of-band log public key in `trusted_root.json`, and (d) the signature over the artifact or single-signature DSSE envelope (`payloadType: "application/vnd.in-toto+json"`) ([Sigstore Client Spec](https://github.com/sigstore/architecture-docs/blob/main/client-spec.md); [Sigstore Bundle Format](https://docs.sigstore.dev/about/bundle/)).

## 3. Cosign v3.0 Defaults & Migration Failure Modes

Cosign v3.0 promoted four v2.6 opt-in behaviors to defaults, creating predictable breakpoints for CI pipelines that jumped straight from v2.4 ([Safeguard.sh Cosign v3.0 Migration Guide 2026](https://safeguard.sh/resources/blog/cosign-v3-migration-guide-2026); [GoReleaser: Upgrading to Cosign v3](https://goreleaser.com/blog/cosign-v3/)):

1. **`--new-bundle-format` (default)**: Writes a single `.sigstore.json` bundle (`--bundle`) instead of separate `.sig` and `.pem` files or separate OCI `.sig`/`.cert` layers. Legacy admission controllers or release scripts that parse separate `.sig`/`.cert` layers fail immediately unless updated or explicitly passed `--new-bundle-format=false`.
2. **`--trusted-root` (default)**: Loads `$XDG_CONFIG_HOME/sigstore/trusted_root.json` if present (falling back to the embedded public-good root). Because `trusted_root.json` supports **multiple Rekor instances with validity windows**, teams can migrate from public-good or Rekor v1 to private/Rekor v2 without re-signing legacy releases.
3. **`--use-signing-config` (default)**: Reads Fulcio, Rekor, and TSA endpoints from `signing_config.json` instead of ad-hoc CLI URL flags.
4. **Statement-based attestations**: Standardizes SLSA provenance and attestations on full in-toto statements wrapped in single-signature DSSE envelopes.

Production teams adopting v3.0 successfully use a four-week staged rollout — Week 1 shadow signing, Week 2 upgrading verifier admission controllers to v3 (which still verify v2.6 bundles), Week 3 cutting over non-critical signers, and Week 4 cutting over critical pipelines while retaining a one-line rollback to `cosign-v2` (v2.6) ([Safeguard.sh](https://safeguard.sh/resources/blog/cosign-v3-migration-guide-2026)).

## 4. Rust Ecosystem Reality: `sigstore-rs` Wasm Drop & `sigstore-tuf` Canonical JSON

### 4.1 `sigstore-rs` (`v0.11` → `v0.13` → May 2026)

- `v0.12.0` (May 2025) dropped the hard `ring` dependency (`#458`) and bumped `tough` through `0.21`; `v0.13.0` (Oct 2025) migrated to Rust Edition 2024 ([GitHub `sigstore/sigstore-rs` Releases](https://github.com/sigstore/sigstore-rs/releases)).
- **Breaking May 2026 change (`ac9e577`, PR `#571`)**: `sigstore-rs` explicitly **dropped RustCrypto and the Wasm target** to align with Sigstore algorithms, alongside bumping the Rust toolchain to `1.95.0` and `reqwest` to `0.13` ([GitHub `sigstore/sigstore-rs` Releases](https://github.com/sigstore/sigstore-rs/releases)). Any project planning to reuse `sigstore-rs` inside browser Wasm (`id` web client) or lightweight Android builds cannot rely on upstream `sigstore-rs` for Wasm verification.

### 4.2 `sigstore-tuf` & the OLPC Canonical JSON Trap

- **`sigstore-tuf`** is a dedicated Rust TUF client aligned with `python-tuf` and `go-tuf` and interoperable with `tuf-on-ci` / `securesystemslib` repositories (such as GitHub's TUF metadata) ([Docs.rs `sigstore-tuf`](https://docs.rs/sigstore-tuf/latest/sigstore_tuf/)).
- **Critical serialization subtlety**: TUF signatures are computed over **securesystemslib / OLPC canonical JSON**, **not** RFC 8785 (JCS). The two diverge on string escaping — notably newlines inside embedded PEM keys — and number formatting, so `sigstore-tuf` ships its own `canonical_json` encoder rather than reusing a generic JCS crate ([Docs.rs `sigstore-tuf`](https://docs.rs/sigstore-tuf/latest/sigstore_tuf/)).
- It also exposes a pluggable `transport::Repository` trait and per-file download size caps (`transport::UpdaterConfig`), making it straightforward to mirror TUF root/timestamp/snapshot/targets metadata over Cloudflare R2 or `iroh-blobs`.

## 5. Failure Modes, Verified Facts vs. Open Gaps

- **Verified facts**: Rekor v2 GA (Oct 10, 2025) on Tessera `tlog-tiles`, RFC 3161 TSA time decoupling, Cosign v3.0 four flipped defaults, `sigstore-rs` May 2026 Wasm/RustCrypto removal, and `sigstore-tuf`'s OLPC canonical JSON requirement.
- **Unverified / evolving gaps**:
  - **Public-good witness cosignatures**: Promised as "implemented soon" at Rekor v2 GA; independent checking in November 2026 could not verify live witness cosignatures on the public v2 instance ([Witness: Sigstore Rekor](https://witnesses.now/prior-art/sigstore-rekor/)).
  - **Post-quantum transition**: Cited by Sigstore as one reason Rekor v1 remains the public-good default "for the foreseeable future"; neither Rekor v2 nor Fulcio has finalized a public-good ML-DSA migration timeline yet ([Witness: Sigstore Rekor](https://witnesses.now/prior-art/sigstore-rekor/)).
  - **Privacy exposure**: Public transparency logs record signer OIDC identities and artifact digests permanently; private/internal builds must use a private Rekor v2 / Tessera instance rather than the public-good log ([Witness: Sigstore Rekor](https://witnesses.now/prior-art/sigstore-rekor/)).

## 6. Actionable Takeaways for `id`, `launchpad`, `fleet`, and Cloudflare Nix Cache

1. **Use offline bundles + CDN-cached `tlog-tiles` for the Cloudflare Nix binary cache**: Pair NarInfo signatures with a private Tessera / Rekor v2 (or Sigsum v2) tile log hosted behind Cloudflare R2/Workers so Nix clients verify inclusion proofs offline from bundled receipts without making per-closure online log queries.
2. **Never hardcode log shard URLs — adopt TUF `trusted_root.json` + `signing_config.json`**: Distribute rotating shard keys and validity windows via TUF metadata (using `sigstore-tuf` with its OLPC canonical JSON encoder and `UpdaterConfig` size caps) so `launchpad` and `fleet` can rotate signing/log shards without invalidating historical artifacts.
3. **Do not depend on `sigstore-rs` for `id` Wasm verification**: Because `sigstore-rs` dropped RustCrypto and the Wasm target in May 2026 (`#571`), keep `id`'s browser/Wasm artifact verification decoupled behind a thin bundle-verification crate (verifying `tlog-tiles` Merkle inclusion proofs, X.509/OIDC policy, and RFC 3161 timestamps) rather than pulling `sigstore-rs` into `wasm32-unknown-unknown`.
4. **Enforce single-file `.sigstore.json` bundles in `launchpad` CI**: Adopt Cosign v3.0's `--bundle` output and multi-window `trusted_root.json` format from day one so release pipelines avoid legacy `.sig`/`.pem` split-file sprawl.
5. **Decouple append-only history from timestamp authority**: Follow Rekor v2's architecture in `id` audit logs — keep the Merkle transparency log focused strictly on append-only ordering and verify signing time via a separate pluggable TSA or Roughtime witness receipt.

## 7. Related Catalog Entries

- [Trillian Tessera & C2SP `tlog-tiles`: Transparent Keyservers & Static Object Storage](./trillian-tessera-c2sp-tlog-tiles-transparent-keyservers-and-static-object-storage-2026.md) — Deep dive into the Tessera tile engine powering Rekor v2.
- [Sigsum v2, C2SP `tlog-witness` v1.1, ML-DSA-44 & `tlog-tiles`](./sigsum-v2-c2sp-tlog-witness-v11-mldsa44-and-tlog-tiles-vs-reed-2026.md) — Lightweight witness-first transparency alternative already adopting ML-DSA-44.
- [C2SP `tlog-witness` & Sigsum v2 for Cloudflare Nix Binary Cache (Starter)](./c2sp-tlog-witness-and-sigsum-v2-for-cloudflare-nix-binary-cache-starter.md) — Direct Nix binary cache integration design space.
- [IETF Merkle Tree Certificates (`plants-09`), Cloudflare CA & Chrome](./ietf-merkle-tree-certificates-plants-09-cloudflare-ca-chrome-and-lets-encrypt-2026.md) — Related Merkle inclusion-proof certificate architecture.
- [`rustls 0.23`–`0.24` & ECH (`RFC 9849`): PQ `X25519MLKEM768` & ML-DSA](./rustls-023-to-024-and-ech-rfc9849-2025-2026-pq-x25519mlkem768-mldsa-split-mode-external-buffering-and-crl-cves-for-iroh-id-and-fleet-2026.md) — Rust TLS/PKI post-quantum trajectory relevant to Fulcio/TSA chains.
- [BLAKE3 `1.8.0`–`1.8.9` & `bao-tree`: Hazmat API & Wasm SIMD](./blake3-180-to-189-and-bao-tree-2025-2026-hazmat-api-wasm-simd-supply-chain-and-avx512-hardening-2026.md) — Content hashing and verified streaming primitives for `id` and Nix artifacts.
- [UCAN `1.0` Delegation & Invocation: DAG-CBOR & Offline Capabilities](./ucan-10-delegation-and-invocation-2025-2026-dag-cbor-varsig-policy-attenuation-and-offline-capabilities-2026.md) — Offline capability delegation contrast with OIDC-backed Fulcio certificates.
