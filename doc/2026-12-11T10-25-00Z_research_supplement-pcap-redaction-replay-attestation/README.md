# Supplement — Privacy-Preserving Phase Capture, Secret Redaction, and Reproducible Replay Attestations

- **Programme:** ID Research Fan-Out (`developing-today/code#18437`) — research-supplement workstream, tracked by `developing-today/code#21513` (under `developing-today/code#20785`)
- **Annotates:** Track G record, §3.2–3.5 — [`doc/2026-12-02T19-30-00Z_research_track-g-purity-reproducibility-taxonomy/README.md`](../2026-12-02T19-30-00Z_research_track-g-purity-reproducibility-taxonomy/README.md)
- **Cells covered:** `G13`–`G15` (batch `21513-b12`)
- **Date (UTC):** `2026-12-11`
- **Method & citation discipline:** Every external claim cites a live-verified primary specification or canonical reference URL (all URLs in §6 verified HTTP 200 on `2026-12-11`). Inference is marked as inference. Strictly additive: edits no frozen track record, changes no inventory status, closes nothing.

## 1. Why this supplement exists

Track G §3 specifies `ID-PCAP-v1` — a canonical phase-capture and deterministic replay format bound to BLAKE3 commitments and shared receipts. Shipping `ID-PCAP-v1` safely in production requires solving three sharp engineering problems: (1) signing capture envelopes without canonical-JSON malleability, (2) redacting secrets and PII from captured inputs without invalidating replay hashes, and (3) guarding against subtle WebAssembly execution non-determinism across CPU architectures.

## 2. Signed replay attestations — SLSA, in-toto & DSSE

- **Dead Simple Signing Envelope (DSSE, source S5):** Rather than signing raw JSON (where key ordering or whitespace normalization causes signature verification bugs), DSSE signs a Pre-Authentication Encoding (`PAE`) prefixing the `payloadType` and exact payload byte length before the payload bytes. Adopting DSSE (or an equivalent domain-separated PAE over canonical CBOR) eliminates cross-language signature ambiguity for `ID-PCAP-v1` receipts.
- **in-toto Attestation & SLSA Provenance v1.0 (sources S1–S2):** Both standards cleanly separate **subject** (digest of the artifact/output state), **predicateType** (schema URI), and **predicate** (builder/runtime identity, resolved input digests, and invocation parameters). **Inference for ID:** Modeling each `ID-PCAP-v1` phase receipt with explicit `subject` (post-phase state root) and `resolvedDependencies` (pre-phase state root + captured input digests) allows external auditors to verify replay chains with standard attestation tooling.

## 3. Secret & PII redaction without breaking commitment chains

When an impure host boundary (such as an authenticated HTTP fetch or user-entered credential) feeds into a captured phase, storing raw input bytes in a shareable `ID-PCAP-v1` bundle leaks secrets. Conversely, deleting the input breaks hash verification.

### Two-layer commitment pattern

1. **Salted commitment for redacted fields:** Before persisting a capture record, replace secret-marked fields with a structured sentinel:
   `{ "redacted": true, "commitment": BLAKE3("id-pcap-redact-v1" || field_salt || raw_bytes), "byte_len": N }`.
   The random per-field `field_salt` prevents dictionary/rainbow-table attacks against short secrets (such as API keys or PINs), while the owner holding `(field_salt, raw_bytes)` can still prove exact input equivalence locally.
2. **Boundary-level redaction (before capture, not post-hoc):** Regex scrubbing after serialization misses encoded tokens and leaks secrets into temporary buffers. Capabilities that handle credentials (HTTP auth headers, secret stores) should tag sensitive spans structurally at the host-import boundary so the capture writer never touches raw secret bytes.

## 4. Cross-platform deterministic replay caveats

Even inside sandboxed runtimes, "deterministic" replay can diverge across machines unless three specific sources of drift are pinned:

- **WebAssembly non-determinism (source S3):** The WebAssembly Core Specification explicitly permits implementation-defined behavior for **NaN bit patterns** (arithmetic operations producing NaN may yield different payload bits across x86-64 and ARM64) and resource-exhaustion traps (stack overflow / memory allocation limits) (source S3). Replay verifiers targeting bit-exactness across architectures MUST enable **NaN canonicalization** in the Wasm engine (e.g., Wasmtime's `cranelift_nan_canonicalization`) and enforce identical fuel/memory limits.
- **Build & timestamp hygiene (`SOURCE_DATE_EPOCH`, source S4):** Reproducible Builds standardizes `SOURCE_DATE_EPOCH` to clamp embedded build timestamps across toolchains (source S4). For ID, pinning `SOURCE_DATE_EPOCH` during app compilation ensures two peers compiling the same Roc/Rust world source produce identical module digests.

## 5. Verification Checklist for `ID-PCAP-v1` Implementations

| Risk                               | Concrete Mitigation                                   | Grounded Precedent                  |
| ---------------------------------- | ----------------------------------------------------- | ----------------------------------- |
| Signature malleability on metadata | Sign PAE-framed `payloadType` + exact bytes           | DSSE (S5)                           |
| Secret leakage in shared captures  | Boundary-tagged salted BLAKE3 redaction sentinels     | Track G §3.4 + salted commitments   |
| x86-64 vs. ARM64 float divergence  | Enable Wasm NaN canonicalization + fixed fuel ceiling | WebAssembly Core Spec Appendix (S3) |
| Divergent app module hashes        | Clamp build timestamps via `SOURCE_DATE_EPOCH`        | Reproducible Builds (S4)            |

## 6. Verified Primary Sources

- **S1:** SLSA, _Provenance Specification v1.0_ — <https://slsa.dev/spec/v1.0/provenance>
- **S2:** in-toto, _Attestation Framework Specification_ — <https://github.com/in-toto/attestation>
- **S3:** W3C WebAssembly Core Specification, _Implementation Limitations & Non-Determinism_ — <https://webassembly.github.io/spec/core/appendix/implementation.html>
- **S4:** Reproducible Builds, _SOURCE_DATE_EPOCH Specification_ — <https://reproducible-builds.org/docs/source-date-epoch/>
- **S5:** Secure Systems Lab / OpenSSF, _Dead Simple Signing Envelope (DSSE)_ — <https://github.com/dsse-lf/dsse>
  | Risk | Concrete Mitigation | Grounded Precedent |
  |---|---|---|
  | Signature malleability on metadata | Sign PAE-framed `payloadType` + exact bytes | DSSE (S5) |
  | Secret leakage in shared captures | Boundary-tagged salted BLAKE3 redaction sentinels | Track G §3.4 + salted commitments |
  | x86-64 vs. ARM64 float divergence | Enable Wasm NaN canonicalization + fixed fuel ceiling | WebAssembly Core Spec Appendix (S3) |
  | Divergent app module hashes | Clamp build timestamps via `SOURCE_DATE_EPOCH` | Reproducible Builds (S4) |
- **S1:** SLSA, _Provenance Specification v1.0_ — <https://slsa.dev/spec/v1.0/provenance>
- **S2:** in-toto, _Attestation Framework Specification_ — <https://github.com/in-toto/attestation>
- **S3:** W3C WebAssembly Core Specification, _Implementation Limitations & Non-Determinism_ — <https://webassembly.github.io/spec/core/appendix/implementation.html>
- **S4:** Reproducible Builds, _SOURCE_DATE_EPOCH Specification_ — <https://reproducible-builds.org/docs/source-date-epoch/>
- **S5:** Secure Systems Lab / OpenSSF, _Dead Simple Signing Envelope (DSSE)_ — <https://github.com/dsse-lf/dsse>
