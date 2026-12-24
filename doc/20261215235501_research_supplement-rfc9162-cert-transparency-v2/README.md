# RFC 9162: Certificate Transparency Version 2.0

- **Refs**: `#21513`, `#18437`, `#20785`
- **Track**: Track B (`B301`-`B303`)
- **Batch**: `21513-b228` (`offset-producer-seat`)
- **Status**: Additive research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

RFC 9162 (Laurie, Messeri, Stradling; December 2021; Experimental; obsoletes RFC 6962) specifies Certificate Transparency (CT) Version 2.0. CT logs are publicly auditable, append-only Merkle Hash Trees of issued TLS certificates and precertificates. Logs do not block misissuance directly; instead, they guarantee that any certificate accepted by clients is publicly discoverable by domain owners and monitors.

## 2. Merkle Hash Tree and Domain Separation

- **Binary Tree Structure**: Each non-leaf node hashes its two children; leaf hashes and interior node hashes use distinct 1-byte domain-separation prefixes (`0x00` for leaves, `0x01` for interior nodes) to prevent second-preimage attacks that confuse internal nodes with leaves:
  - Leaf hash: `HASH(0x00 || leaf_entry)`
  - Interior node: `HASH(0x01 || left || right)`
- **Tree Head Verification**: Given `tree_size` entries, merging pairs on a stack produces the unique Merkle Tree Hash (`MTH`), which must equal the signed `root_hash` in a Signed Tree Head (STH).

## 3. Inclusion Proofs and Consistency Proofs

### 3.1 Merkle Inclusion Proof (Section 2.1.3)

Proves that a specific leaf exists in a tree of size `n` at index `fn` (`sn = n - 1`):

- Starting with `r = leaf_hash`, iterate through each sibling hash `p` in `inclusion_path`:
  - Fail immediately if `sn == 0`.
  - If `LSB(fn)` is set or `fn == sn`: compute `r = HASH(0x01 || p || r)`. If `LSB(fn)` is not set, right-shift `fn` and `sn` equally until `LSB(fn)` is set or `fn == 0`.
  - Otherwise: compute `r = HASH(0x01 || r || p)`.
  - Right-shift `fn` and `sn` by 1.
- Proof succeeds when `sn == 0` and `r == root_hash`.

### 3.2 Merkle Consistency Proof (Section 2.1.4)

Proves the append-only property between an older tree size `m` (`MTH(D[0:m])`) and a newer tree size `n` (`0 < m < n`):

- Defined recursively via `PROOF(m, D_n) = SUBPROOF(m, D_n, true)` where `k` is the largest power of two smaller than `n`:
  - If `m <= k`: `SUBPROOF(m, D[0:k], b) : MTH(D[k:n])`
  - If `m > k`: `SUBPROOF(m - k, D[k:n], false) : MTH(D[0:k])`
- Proof length is bounded by `ceil(log2(n)) + 1` hashes.
- Verifiers reconstruct both `fr` (old root) and `sr` (new root) simultaneously from `consistency_path`, rejecting any log that rewrites history or presents split views.

## 4. Certificates, Precertificates, and Log Endpoints

- **Precertificates (Section 3.2)**: Allow CAs to obtain a Signed Certificate Timestamp (SCT) binding intent to issue before embedding the SCT directly inside the final X.509 certificate extension.
- **Core Audit Endpoints (Section 5)**:
  - Retrieve Merkle consistency proof between two STHs (Section 5.3).
  - Retrieve Merkle inclusion proof by leaf hash (Section 5.4), or combined inclusion proof + STH + consistency proof (Section 5.5).
  - Retrieve log entries and STH (Section 5.6) and accepted trust anchors (Section 5.7).

## 5. Engineering Checklist

1. Enforce domain-separation prefixes (`0x00` vs `0x01`) in every custom Merkle verifier to prevent leaf/interior node confusion.
2. Reject inclusion or consistency proofs if `sn != 0` at loop completion or if `sn == 0` before consuming all proof elements.
3. Audit STH consistency across independent vantage points (gossip) to detect split-view logs.

## 6. Primary Sources

- RFC 9162, Certificate Transparency Version 2.0: https://www.rfc-editor.org/info/rfc9162/
- RFC 9162 HTML specification: https://www.rfc-editor.org/rfc/rfc9162.html
