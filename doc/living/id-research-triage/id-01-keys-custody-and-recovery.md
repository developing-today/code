# Research-Inventory Triage — Identity Part 1: Keys, Custody, & Recovery

- **Snapshot commit**: `3596b36745afc661cf0b488ede2f73bf0546997c`
- **Generated (UTC)**: `2026-12-09T19:58:24Z`
- **Tracking**: Refs #20788, Refs #18437, Refs #20785
- **Scope**: 12 un-issued `identity` entries from `pkgs/id/book/research/idea-inventory.toml` (`IDEA-0120`, `IDEA-0126`, `IDEA-0130`, `IDEA-0132`, `IDEA-0133`, `IDEA-0135`, `IDEA-0137`, `IDEA-0147`, `IDEA-0150`, `IDEA-0153`, `IDEA-0632`, `IDEA-0638`).
- **Dedupe evidence**: Checked GitHub issues (`recovery OR shamir OR social-recovery OR guardian id`, `id-directory OR keyset OR seitan OR petname`, closed `#2380`, `#2381`, `#2382`, `#2060`, `#11759`, open `#13710`, `#7938`) and `pkgs/id/crates/id-directory/src/` (`recovery.rs`, `keyset_file.rs`).
- **Producer verification**: `compiled_by_producer: false` (`statically_audited_only`).

## 1. Entry Accounting Table (12 Entries)

| Entry ID    | Tier | Disposition                                       | Target Packet / Existing Issue / Reason                                                                                                                                                 |
| ----------- | ---- | ------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `IDEA-0120` | 3    | **Clustered -> Packet I1-A**                      | CONIKS-style independently observed keyset head consistency on reconnect without global graph leakage.                                                                                  |
| `IDEA-0126` | 3    | **Clustered -> Packet I1-C**                      | Fork recovery by freezing at fork point with stored proof, removing author, and re-enrolling under a new device key.                                                                    |
| `IDEA-0130` | 3    | **Clustered -> Packet I1-B**                      | ID recovery codes (custody variant c: commitment set + threshold use model).                                                                                                            |
| `IDEA-0132` | 3    | **Superseded / closed `#2380`, `#2381`, `#2382`** | Base keyset authorization log (`#2380`), encrypted backup (`#2381`), and guardian social recovery (`#2382`) are closed; remaining KERI/threshold-objection/drills are packetised below. |
| `IDEA-0133` | 3    | **Deduped -> open `#13710` (and closed `#2060`)** | Hosted key recovery surviving Google SSO loss is tracked in `#13710` (`keyless-custody login`).                                                                                         |
| `IDEA-0135` | 3    | **Superseded / closed `#2381`**                   | Local passphrase-wrapped identity key envelope landed via `#2381`.                                                                                                                      |
| `IDEA-0137` | 3    | **Superseded / closed `#2380`**                   | Multi-device `device.add` / `device.revoke` delegations landed via `#2380` (`keyset_file.rs`).                                                                                          |
| `IDEA-0147` | 3    | **Clustered -> Packet I1-C**                      | End-to-end recovery lifecycle fixtures (revoked device reconnect, stale restore confirm, recovery-code cutover/cancel/replay, guardian threshold).                                      |
| `IDEA-0150` | 3    | **Deduped -> open `#13710` (and closed `#2060`)** | Architectural invariant ("SSO loss must not lose the ID key") is the core requirement of `#13710`.                                                                                      |
| `IDEA-0153` | 3    | **Clustered -> Packet I1-B**                      | Threshold-objection cancellation rule for key recovery (reserved in v1 verifiers).                                                                                                      |
| `IDEA-0632` | 3    | **Clustered -> Packet I1-C**                      | Repeatable lost-laptop key-loss recovery drills (note: guided onboarding overlaps `#13710` and selective mobile blob sync overlaps `#7938`).                                            |
| `IDEA-0638` | 2    | **Clustered -> Packet I1-A**                      | KERI-style BLAKE3 `next_key_digest` pre-rotation commitments in `id-directory` + threshold-encrypted historical backup recovery.                                                        |

## 2. Issue-Ready Packets

### Packet I1-A: KERI pre-rotation commitments and CONIKS-style keyset head consistency

- **Proposed title**: `feat(id-directory): add KERI next_key_digest pre-rotation commitments and CONIKS-style observed keyset head consistency`
- **Covers**: `IDEA-0638`, `IDEA-0120`
- **Problem statement**: Active root-key compromise can race rotation unless the current keyset commits to the next key via a BLAKE3 `next_key_digest` pre-rotation hash, and reconnecting devices need CONIKS-style locally persisted observed-head verification to detect equivocation or incompatible continuations without publishing a global lookup graph.
- **Dedupe evidence**: Checked closed `#2380`/`#2382`/`#11759` and open `#13710`; no open issue covers KERI `next_key_digest` pre-rotation or local CONIKS head consistency.
- **Acceptance sketch**:
  1. Add optional BLAKE3 `next_key_digest` commitment field to keyset records and verify successor keys match on rotation.
  2. Persist last independently observed keyset head per peer/device and refuse incompatible continuations with a typed fork/equivocation error.

### Packet I1-B: Recovery-code commitment sets (custody variant c) and threshold-objection cancellation

- **Proposed title**: `feat(id-directory): implement recovery-code commitment sets (custody variant c) and guardian threshold-objection cancellation`
- **Covers**: `IDEA-0130`, `IDEA-0153`
- **Problem statement**: Custody variant c (threshold recovery codes stored only as commitments) and guardian threshold-objection cancellation (currently rejected by v1 verifiers) are designed but un-issued extensions to `#2382`.
- **Dedupe evidence**: Checked `#2382` (closed), `#20411` (firmware RecoverySet), and `#13710` (OIDC/OPAQUE); neither owns commitment-only recovery codes or threshold-objection cancellation rules.
- **Acceptance sketch**:
  1. Specify code format, entropy, KDF, commitment storage, and threshold-burn semantics.
  2. Enable guardian threshold-objection cancellation in `id-directory/src/recovery.rs` with unit tests for quorum vs sub-quorum objections.

### Packet I1-C: Identity recovery lifecycle conformance fixtures, fork recovery, and lost-laptop drills

- **Proposed title**: `test(id-directory): add recovery lifecycle conformance fixtures (revoked reconnect, fork freeze/re-enrol, stale restore, lost-laptop drill)`
- **Covers**: `IDEA-0126`, `IDEA-0147`, `IDEA-0632` (recovery drill portion)
- **Problem statement**: While `recovery.rs` and `keyset_file.rs` carry unit tests, the full multi-step identity recovery matrix — forked chain freeze + author removal + re-enrolment under a new device key, revoked device reconnect, stale backup-restore confirmation, recovery-code cutover/cancel/replay, and repeatable lost-laptop drills — lacks a unified conformance fixture suite.
- **Dedupe evidence**: Checked open issues for `recovery OR guardian`; `#13710` and `#7938` own onboarding UX and Android blob budgets, not the cross-lifecycle recovery fixture harness.
- **Acceptance sketch**:
  1. Add integration test fixtures covering all five failure/recovery transitions in `crates/id-directory/tests/`.
  2. Document and automate a repeatable lost-laptop recovery drill command/test.
     | Entry ID | Tier | Disposition | Target Packet / Existing Issue / Reason |
     | --- | --- | --- | --- |
     | `IDEA-0120` | 3 | **Clustered -> Packet I1-A** | CONIKS-style independently observed keyset head consistency on reconnect without global graph leakage. |
     | `IDEA-0126` | 3 | **Clustered -> Packet I1-C** | Fork recovery by freezing at fork point with stored proof, removing author, and re-enrolling under a new device key. |
     | `IDEA-0130` | 3 | **Clustered -> Packet I1-B** | ID recovery codes (custody variant c: commitment set + threshold use model). |
     | `IDEA-0132` | 3 | **Superseded / closed `#2380`, `#2381`, `#2382`** | Base keyset authorization log (`#2380`), encrypted backup (`#2381`), and guardian social recovery (`#2382`) are closed; remaining KERI/threshold-objection/drills are packetised below. |
     | `IDEA-0133` | 3 | **Deduped -> open `#13710` (and closed `#2060`)** | Hosted key recovery surviving Google SSO loss is tracked in `#13710` (`keyless-custody login`). |
     | `IDEA-0135` | 3 | **Superseded / closed `#2381`** | Local passphrase-wrapped identity key envelope landed via `#2381`. |
     | `IDEA-0137` | 3 | **Superseded / closed `#2380`** | Multi-device `device.add` / `device.revoke` delegations landed via `#2380` (`keyset_file.rs`). |
     | `IDEA-0147` | 3 | **Clustered -> Packet I1-C** | End-to-end recovery lifecycle fixtures (revoked device reconnect, stale restore confirm, recovery-code cutover/cancel/replay, guardian threshold). |
     | `IDEA-0150` | 3 | **Deduped -> open `#13710` (and closed `#2060`)** | Architectural invariant ("SSO loss must not lose the ID key") is the core requirement of `#13710`. |
     | `IDEA-0153` | 3 | **Clustered -> Packet I1-B** | Threshold-objection cancellation rule for key recovery (reserved in v1 verifiers). |
     | `IDEA-0632` | 3 | **Clustered -> Packet I1-C** | Repeatable lost-laptop key-loss recovery drills (note: guided onboarding overlaps `#13710` and selective mobile blob sync overlaps `#7938`). |
     | `IDEA-0638` | 2 | **Clustered -> Packet I1-A** | KERI-style BLAKE3 `next_key_digest` pre-rotation commitments in `id-directory` + threshold-encrypted historical backup recovery. |
