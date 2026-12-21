# ID-PCAP-v1 — Phase Capture & Offline Replay Verification: Normative Specification

- **Issue:** developing-today/code#21453 (IDEA-0475), slice 1 of the issue — specification only.
- **Programme epic:** #2056. Refs #18437.
- **Status:** v1 specification, ready for implementation slices (see §11).
- **Date (UTC):** 2026-12-15.
- **Sources (normative inputs, in precedence order):**
  1. Track G research record §3 — `doc/2026-12-02T19-30-00Z_research_track-g-purity-reproducibility-taxonomy/README.md` (the design sketch this document promotes to a specification; where this document and the sketch differ, this document governs and the difference is called out in §12).
  2. Research supplement on redaction / replay attestation — `doc/2026-12-11T10-25-00Z_research_supplement-pcap-redaction-replay-attestation/README.md` (DSSE framing, salted redaction sentinels, cross-architecture determinism caveats).
  3. Landed code contracts: `pkgs/id/crates/id-sync/src/federation/slices/b19_signed_receipt.rs` (B19 receipt wire layout), `pkgs/id/crates/id-worlds/src/program_bundle.rs` (portable bundle framing), `pkgs/id/crates/id-worlds/src/world_cache.rs` (domain-separated BLAKE3 conventions), `id_core::hash_profile` (self-describing hash tokens), `id_core::json_unique` (duplicate-key refusal).

The key words **MUST**, **MUST NOT**, **SHOULD**, and **MAY** are to be read as in RFC 2119.

---

## 1. Purpose and scope

ID-PCAP-v1 is the capture format for one run of an L6 Gatherer Pipeline (and, by
reuse, L5 recorded-fetch audits and L2 multi-step builds). A capture MUST be:

1. **Replayable offline** — a verifier with no network access and no live
   providers can re-execute every compute phase from the capture alone and
   check the results bit-for-bit.
2. **Verifiable without trusting the executing node** — all inputs,
   dependencies, and outputs are committed by domain-separated BLAKE3 Merkle
   commitments; provenance and execution claims are carried by two separated
   Ed25519 receipt roles (§6).
3. **Safe against secret leakage** — credentials are stripped before capture
   (§7.1), and private inputs are either field-redacted (§7.2) or stored as
   B18 scoped-replayable encrypted envelopes (§7.3).

Out of scope for v1: streaming/incremental capture of a run in progress,
multi-writer concurrent phases, and any network fetch during verification.

## 2. Representations

ID-PCAP-v1 has two lossless, bijective encodings of the same logical object
(a _run_: an ordered list of phases, each with one PhaseRecord, its receipts,
and its blobs).

### 2.1 Graph-native representation

Each phase is one immutable graph object:

- `kind = "id.pcap.phase.v1"`.
- Fields: the PhaseRecord (§4) as the object's canonical JSON body, plus link
  fields `prev_phase_receipt_cid` (previous phase object) and one blob link
  per distinct blob CID referenced by the record (Track B content-addressed
  blobs; large inputs/outputs MUST NOT be inlined into the graph object).
- Receipts (§6) are attached as B19 receipt objects referencing the phase
  object, not embedded in it, so a receipt can be added by an independent
  verifier peer after the fact without mutating the phase object.

### 2.2 Portable archive (`*.idpcap`)

Byte layout (all integers little-endian; mirrors `program_bundle.rs` framing):

```text
PCAP_MAGIC     = b"developing-today/id-phase-capture/v1\n"
u32 LE manifest_len | canonical_manifest_json
u32 LE phase_count  | repeated phase_count times:
  u32 LE record_len   | canonical_phase_record_json
  u32 LE receipts_len | canonical_receipts_bin   (concatenated B19 receipt frames, §6.4)
u32 LE blob_count   | repeated blob_count times (sorted ascending by blake3 digest bytes):
  32-byte blake3_digest | u64 LE byte_len | raw_blob_bytes
```

Rules:

- `canonical_*_json` is UTF-8 JSON with sorted keys and no insignificant
  whitespace; parsers MUST refuse duplicate keys (`id_core::json_unique`).
- The blob section MUST contain exactly the set of blob CIDs referenced by
  the manifest and phase records — no missing blobs, no unreferenced blobs.
- A reader MUST refuse trailing bytes after the blob section.
- Limits: `phase_count` MUST NOT exceed the manifest's `max_phases`
  (pipeline-declared, hard ceiling 1024); a single blob MUST NOT exceed
  2^31 bytes in v1. Readers MUST enforce both before allocating.

### 2.3 Manifest

```json
{
  "schema": "id-pcap-v1",
  "run_id": "blake3:<64hex>",
  "pipeline_manifest_cid": "blake3:<64hex>",
  "genesis_anchor_cid": "blake3:<64hex>",
  "created_at_logical": 1764704400,
  "redaction_mode": "public_replayable",
  "max_phases": 16,
  "hash_profile": "blake3-v1"
}
```

- `run_id` = `BLAKE3("id-pcap-run-v1\0" || pipeline_manifest_cid_bytes || created_at_logical_le_u64 || gatherer_pubkey_bytes)`.
- `genesis_anchor_cid` is the expected `prev_phase_receipt_cid` of phase 0:
  `BLAKE3("id-pcap-genesis-v1\0" || run_id_bytes)`.
- `redaction_mode` is the run-level default (`public_replayable` |
  `scoped_replayable`); a phase MAY tighten it per slot (§7), never loosen it.

## 3. Hashing conventions

- All content digests are BLAKE3, domain-separated and length-prefixed,
  following `world_cache.rs` conventions, and written in text form as
  `blake3:<64 lowercase hex>` with the `id_core::hash_profile` token carried
  in the manifest so future hash agility does not change the wire format.
- Every domain string below is exact, including the trailing `\0`.

## 4. PhaseRecord

Canonical JSON, exactly the field set below (unknown fields MUST be refused):

| Field                    | Meaning                                                                                                                                                                |
| ------------------------ | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `schema`                 | `"id-pcap-v1"`                                                                                                                                                         |
| `run_id`                 | as in the manifest                                                                                                                                                     |
| `pipeline_manifest_cid`  | CID of the L6 pipeline manifest that declared the phases                                                                                                               |
| `phase_index`            | u64, 0-based, strictly sequential                                                                                                                                      |
| `phase_name`             | manifest-declared phase name                                                                                                                                           |
| `prev_phase_receipt_cid` | `phase_record_cid` of the previous phase, or `genesis_anchor_cid` for phase 0                                                                                          |
| `kernel`                 | `{ purity_level, module_cid, abi {family, version}, compiler_blake3, platform_tree_hash, used_caps_certified }`                                                        |
| `runtime_profile`        | `{ profile_id, wasmtime_version, nan_canonicalization, relaxed_simd, memory_init_cow, wasm_threads, memory_max_bytes, fuel_schedule_version, fuel_limit, fuel_spent }` |
| `inputs`                 | `{ input_bundle_cid, redaction_mode, slots[] }` (§5, §7)                                                                                                               |
| `dep_closure_cid`        | §5                                                                                                                                                                     |
| `outputs`                | `{ output_bundle_cid, records_cid, next_phase_plan_cid, outcome }`, `outcome ∈ {ok, trapped, rejected}`                                                                |

`kernel.purity_level` MUST be `pure` (L1) or `reproducible_with_deps` (L2);
any other value makes the capture unverifiable-by-construction and verifiers
MUST reject it (§9 step 4). `kernel.used_caps_certified` MUST be `true`.

## 5. Commitments

For a phase, with all list entries sorted as stated and every element encoded
as its fixed-size digest bytes preceded by a u32 LE element count:

- **Input bundle:** `input_bundle_cid = BLAKE3("id-pcap-input-bundle-v1\0" || count || for each slot sorted by slot_name: (slot_name, content_type, visibility, blob_cid, byte_len, provenance_digest))`, where `provenance_digest = BLAKE3("id-pcap-provenance-v1\0" || canonical_provenance_json)`. For a `scoped_replayable` slot, `blob_cid` is the _ciphertext_ CID and the slot additionally carries `plaintext_commitment` (§7.3); the commitment formula is unchanged.
- **Dependency closure:** `dep_closure_cid = BLAKE3("id-pcap-dep-closure-v1\0" || count || for each (dep_slot, dep_cid) sorted by dep_slot)`. An empty closure hashes the domain string with count 0 (a fixed constant), matching `world_cache.rs`.
- **Output bundle:** `output_bundle_cid = BLAKE3("id-pcap-output-bundle-v1\0" || count || for each (out_slot, content_type, blob_cid, byte_len) sorted by out_slot || records_digest || next_phase_plan_digest)`.
- **Phase record:** `phase_record_cid = BLAKE3("id-pcap-phase-record-v1\0" || canonical_phase_record_bytes)`. This is the chaining value and the subject of both receipt roles.

## 6. Receipts — two separated roles (B19 / IDEA-0016)

A phase MUST carry at least one Gatherer Witness receipt and at least one
Compute Verifier receipt before it is admissible as verified. The roles are
non-interchangeable: a signature valid for one role MUST NOT verify for the
other (distinct domains, §6.2).

### 6.1 Gatherer Witness receipt (`role = gatherer_witness`)

- Signed by the gathering host's B05-bound Ed25519 key.
- Semantics: a non-repudiable provenance claim — "gatherer key K_G asserts
  these input slots had these digests, from these sources, at this logical
  time." It asserts nothing about compute correctness.
- Binding (v1 decision, resolving the Track G §3.3 open choice): the receipt
  uses the **existing B19 wire layout unchanged**, with
  `payload_digest = SHA-256(phase_record_cid_bytes)` — the SHA-256 of the
  32-byte BLAKE3 phase-record digest. No B19 layout change is required for
  v1. (A future B19 v2 MAY add a `TAG_PHASE_EXECUTED` tag carrying the CID
  directly; v1 implementations MUST NOT emit it.)

### 6.2 Compute Verifier receipt (`role = compute_verifier`)

- Signed by a host that has _re-executed_ the phase per §9 (or by the
  executing host, in which case it is a claim, not proof — §6.3).
- Signature input is PAE-framed (per the supplement's DSSE recommendation):
  `PAE("id-pcap/compute-verifier/v1", phase_record_cid_bytes)` =
  `"DSSEv1" || u32be(len(type)) || type || u32be(len(body)) || body`, signed
  with Ed25519 by the verifier's B05-bound key.
- The receipt body binds: `phase_record_cid`, the recomputed
  `output_bundle_cid`, `fuel_spent` observed, and the verifier's
  `runtime_profile` digest. Any mismatch against the PhaseRecord is a
  signature-valid but _content-false_ receipt (§6.3).

### 6.3 Reconstruction is admission (IDEA-0006)

A Compute Verifier receipt is NEVER a substitute for verification when policy
requires proof: the offline algorithm (§9) always re-executes. If a signed
Compute Verifier receipt asserts a wrong `output_bundle_cid`, the receipt
itself is cryptographic fraud evidence and MUST be surfaced in the verdict
(§9, `OutputDivergence.fraud_evidence`) for B02/B28 builder quarantine.

### 6.4 Sign-time refusal and wire framing

- An issuer MUST run the full structural validation of §9 steps 1–5 (canonical
  parse, chain continuity, purity admission, blob digest verification)
  _before_ signing. Unsigned local observations (`stored_unverified`) MUST
  NOT be encoded as, or accepted as, a receipt of either role.
- In the portable archive, receipts are concatenated B19 binary frames as
  defined by `b19_signed_receipt.rs`, each frame self-delimiting; a frame
  that fails B19 structural validation invalidates the whole archive
  (`MalformedArchive`).

## 7. Privacy: stripping, redaction, scoped replay

### 7.1 Pre-capture credential stripping (zero-persistence secrets)

The gather/fetch boundary MUST strip, in host memory **before hashing or
persisting any blob**: `Authorization`, `Proxy-Authorization`, `Cookie`,
`Set-Cookie`, `X-API-Key`, OAuth bearer tokens, session cookies, URL userinfo
(already refused by `http_fetch_url.rs`), and raw ID capability bearer
tokens. Stripping is structural at the host-import boundary (supplement §3),
not post-hoc regex scrubbing. Stripped header _names_ (never values) are
recorded in `provenance.stripped_headers`.

### 7.2 Field-level redaction sentinel

Within an otherwise public slot, a secret-marked field is replaced before
capture by:

```json
{ "redacted": true, "commitment": "blake3:<64hex>", "byte_len": 123 }
```

with `commitment = BLAKE3("id-pcap-redact-v1\0" || field_salt || raw_bytes)`,
`field_salt` a per-field random 32-byte value retained only by the slot's
owner (never in the archive). A phase whose kernel reads a redacted field is
not publicly replayable for that field; the capture's slot `visibility` MUST
say so (`public` | `redacted_fields` | `scoped`).

### 7.3 B18 scoped-replayable slots

A `scoped` slot is stored as an AEAD envelope blob:

- v1 algorithm: XChaCha20-Poly1305; the envelope blob is
  `u8 version=1 || 24-byte nonce || ciphertext`, and its CID is the blob CID
  in the PhaseRecord.
- The key is the B18 capability/MLS epoch scope key for the slot's declared
  scope; key distribution is B18's concern, not this format's.
- The PhaseRecord carries `plaintext_commitment = BLAKE3("id-pcap-scoped-plaintext-v1\0" || slot_nonce_32 || plaintext)`, where `slot_nonce_32` is stored
  _inside_ the envelope plaintext header, so unauthorized observers can
  neither recover nor dictionary-probe low-entropy plaintexts.
- Authorized verifiers decrypt, check the plaintext commitment, then replay
  normally. Unauthorized verifiers can still verify chain continuity,
  signatures, and all public phases.

### 7.4 No silent tombstone replay

If a verifier lacks the scope key for a required `scoped` slot, replay MUST
stop with `ReplayVerdict::RedactedInputUnavailable { phase, slot }`. A
verifier MUST NOT substitute empty bytes, skip the phase, or report success.

## 8. Determinism profile

Replay is bit-exact only under the recorded `runtime_profile`. Verifiers
MUST instantiate the sandbox from the PhaseRecord's profile, with: zero host
imports, zero live providers, zero network; `nan_canonicalization = true`
(Wasm NaN payloads differ across x86-64/ARM64 otherwise — supplement §4);
`relaxed_simd = false`; `memory_init_cow = false`; `wasm_threads = false`;
memory and fuel limits exactly as recorded. Kernel modules SHOULD be built
with `SOURCE_DATE_EPOCH` clamped so module CIDs are reproducible across
builders.

## 9. Offline replay verification algorithm (normative)

Input: archive (§2.2) or graph-native run (§2.1), B05 binding registry,
blob reader, scope key ring, replay policy. Output: exactly one
`ReplayVerdict`. Steps, in order, first failure wins:

1. **Canonical parse.** Refuse duplicate keys, unknown fields, trailing
   bytes, limit violations → `MalformedArchive`.
2. **Chain continuity.** For each phase in order: `phase_index` equals its
   position and `prev_phase_receipt_cid` equals the previous phase's
   `phase_record_cid` (or `genesis_anchor_cid` for phase 0) →
   `ChainBroken { phase }`.
3. **Receipt verification.** For each phase: at least one valid Gatherer
   Witness receipt (§6.1) and one valid Compute Verifier receipt (§6.2),
   each from a B05-bound key acceptable to policy → `SignatureInvalid { phase, detail }`.
4. **Purity admission.** `kernel.purity_level ∈ {pure, reproducible_with_deps}` and `used_caps_certified = true` → `KernelPurityViolation { phase }`.
5. **Blob reconstruction.** Recompute every slot/dep/kernel blob CID from the
   blob section; recompute `input_bundle_cid`, `dep_closure_cid` →
   `InputDigestMismatch { phase, slot }` on any mismatch. For `scoped`
   slots: missing key → `RedactedInputUnavailable { phase, slot }` (§7.4);
   plaintext-commitment mismatch after decryption → `InputDigestMismatch`.
6. **Re-execution.** Run the kernel in the §8 sandbox over the reconstructed
   inputs and dep closure with the recorded fuel limit.
7. **Output comparison.** Recompute `output_bundle_cid`; mismatch →
   `OutputDivergence { phase, expected, actual, fraud_evidence }` (§6.3).
   If policy `require_exact_fuel` and `fuel_spent` differs →
   `FuelProfileMismatch { phase, expected, actual }`.
8. **Success.** → `Verified { phases_verified }`.

The verifier MUST NOT open a network connection at any step; conformance
tests (§10) run with networking disabled.

## 10. Conformance requirements for implementations

An implementation claiming ID-PCAP-v1 conformance MUST ship:

- Golden test vectors: at least one single-phase and one three-phase archive
  with known CIDs, receipts, and verdicts, generated independently of the
  implementation under test.
- Negative vectors, one per verdict variant in §9: duplicate-key JSON,
  reordered phases, spliced chain, wrong-role signature, impure kernel,
  tampered blob, scoped slot without key (expecting
  `RedactedInputUnavailable`, not success), divergent kernel (expecting
  `OutputDivergence` with fraud evidence attached).
- A zero-network proof: the full vector suite passing with the test process's
  network namespace disabled.

## 11. Follow-on implementation slices (not in this slice)

1. `id-pcap` writer/reader library (archive + graph-native encodings, §2, §5).
2. Receipt issuance/verification binding to `b19_signed_receipt.rs` (§6).
3. Offline replay verifier binary implementing §9 against the StrictV1
   Wasmtime profile (§8).
4. Conformance vector suite (§10), including the zero-network run.
5. Capture integration in the L6 gatherer host: stripping (§7.1), redaction
   sentinels (§7.2), scoped envelopes (§7.3).

## 12. Decisions taken where the Track G sketch left choices open

| Choice                            | Sketch                             | This specification                                                                              |
| --------------------------------- | ---------------------------------- | ----------------------------------------------------------------------------------------------- |
| Gatherer Witness binding into B19 | SHA-256 bridge _or_ new B19 v2 tag | Existing B19 layout, `payload_digest = SHA-256(phase_record_cid_bytes)`; v2 tag deferred (§6.1) |
| Compute Verifier signing input    | domain string only                 | PAE/DSSE framing over the CID (supplement §2), domain as payload type (§6.2)                    |
| Scoped-slot AEAD                  | "AEAD", unspecified                | XChaCha20-Poly1305, versioned envelope (§7.3)                                                   |
| Field redaction                   | slot-level modes only              | Adds the supplement's salted per-field sentinel (§7.2)                                          |
| Archive limits                    | unspecified                        | `max_phases` manifest-declared, ceiling 1024; blob ≤ 2^31 bytes (§2.2)                          |
