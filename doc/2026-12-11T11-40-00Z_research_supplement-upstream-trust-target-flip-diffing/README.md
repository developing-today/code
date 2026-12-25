# Supplement — Upstream Trust, Verifiable Logs, and Target-Flip Diffing for Naming & Links

- **Programme:** ID Research Fan-Out (`developing-today/code#18437`) — research-supplement workstream, tracked by `developing-today/code#21513` (under `developing-today/code#20785`)
- **Annotates:** Track I record, §3.3 (Upstream Trust & Target-Flip Diffing) — [`doc/2026-12-02T19-30-00Z_research_track-i-cross-cutting-gaps/README.md`](../2026-12-02T19-30-00Z_research_track-i-cross-cutting-gaps/README.md)
- **Cells covered:** `I16`–`I18` (batch `21513-b15`)
- **Date (UTC):** `2026-12-11`
- **Method & citation discipline:** Every external claim cites a live-verified primary specification or canonical reference URL (all URLs in §6 verified HTTP 200 on `2026-12-11`). Inference is marked as inference. Strictly additive: edits no frozen track record, changes no inventory status, closes nothing.

## 1. Why this supplement exists

Track I §3.3 addresses a recurring hazard in human-readable naming and mutable upstream references: a user follows a link or name that originally resolved to Target A, and later the upstream operator silently reassigns that name to Target B (**target-flip**). While `21513-b10` covered namespace squatting and GNS dispute mechanisms (§3.2), this supplement deepens §3.3 with five primary cryptographic transparency and metadata-verification standards that make target flips observable, auditable, and diffable.

## 2. Verifiable transparency logs & log-backed maps (`I16`)

- **Certificate Transparency v2.0 (RFC 9162, source S1):** Requires every issued binding to be recorded in a publicly auditable, append-only Merkle tree log, with monitors watching the log for unexpected bindings and auditors verifying tree consistency proofs so a log operator cannot present split views to different clients.
- **Sigstore Rekor (source S3):** Extends the transparency-log model to software artifacts and signed metadata records, giving clients an immutable, timestamped inclusion proof that a specific `(subject, public_key, digest)` assertion was publicly witnessed at time $t$.
- **Google Trillian (source S4):** Generalizes verifiable data structures into both **verifiable logs** (append-only history) and **verifiable log-backed maps** (key-value mappings whose current state is deterministically derived from a verifiable log so lookups get inclusion proofs for the latest binding of a name).
- **Inference for ID:** Recording public namespace pointer updates in an append-only verifiable log (or per-world journal tip) ensures an upstream namespace operator cannot silently serve Target A to auditors and Target B to a single user without producing cryptographic equivocation evidence.

## 3. Threshold roles, freshness & rollback protection — TUF (`I17`)

- **The Update Framework / TUF (source S2):** Separates signing authority across four distinct roles — **Root** (offline threshold keys), **Targets** (binds names to content digests), **Snapshot** (binds consistent versions of all target metadata files together), and **Timestamp** (short-lived online metadata proving freshness).
- **Defenses relevant to ID naming:**
  - **Rollback & freeze protection:** Monotonic version numbers and short-lived `Timestamp` expirations prevent an intermediary from replaying an old, revoked name-to-target mapping indefinitely.
  - **Threshold rotation:** Splitting `Root` or community-namespace `Targets` authority across $k$-of-$n$ signers prevents a single compromised device from silently flipping a shared community world's entry pointer.

## 4. Controller transitions & client-side target-flip diffing (`I18`)

- **W3C Decentralized Identifiers (DID) Core v1.0 (source S5):** Separates the persistent identifier from its mutable DID Document (`verificationMethod`, `authentication`, `assertionMethod`, `controller`, `alsoKnownAs`), making key rotation and controller delegation explicit structured fields rather than opaque string replacements.
- **Target-flip diffing UX contract (inference for ID):**
  1. **Local pin on first resolution (TOFU baseline):** Whenever a client resolves a mutable upstream name to a content-addressed world/app target, cache `(name, last_target_cid, last_controller_key, last_seq)`.
  2. **Explicit diff gate on unexpected flip:** If a subsequent resolution returns a new `target_cid` whose `controller_key` changed (or whose update lacks a valid signed predecessor link from `last_target_cid`), pause auto-navigation and show a concise structural diff: old vs. new controller key, signed continuity status, and declared capability delta (e.g., whether the new target requests broader permissions than the previously pinned version).
  3. **Silent fast-path only on verified continuity:** Allow seamless updates when the new target is signed by the same pinned controller (or valid TUF threshold successor) and requests no new capability grants beyond the pinned set.

## 5. Primary sources (all live-verified HTTP 200 on `2026-12-11`)

- **S1:** IETF RFC 9162 — _Certificate Transparency Version 2.0_: <https://datatracker.ietf.org/doc/html/rfc9162>
- **S2:** The Update Framework (TUF) — _Overview & Specification_: <https://theupdateframework.io/overview/>
- **S3:** Sigstore Documentation — _Rekor Transparency Log Overview_: <https://docs.sigstore.dev/logging/overview/>
- **S4:** Google Trillian — _General Transparency & Verifiable Data Structures_: <https://github.com/google/trillian>
- **S5:** W3C Recommendation — _Decentralized Identifiers (DIDs) v1.0_: <https://www.w3.org/TR/did-core/>
- **S1:** IETF RFC 9162 — *Certificate Transparency Version 2.0*: <https://datatracker.ietf.org/doc/html/rfc9162>
- **S2:** The Update Framework (TUF) — *Overview & Specification*: <https://theupdateframework.io/overview/>
- **S3:** Sigstore Documentation — *Rekor Transparency Log Overview*: <https://docs.sigstore.dev/logging/overview/>
- **S4:** Google Trillian — *General Transparency & Verifiable Data Structures*: <https://github.com/google/trillian>
- **S5:** W3C Recommendation — *Decentralized Identifiers (DIDs) v1.0*: <https://www.w3.org/TR/did-core/>
