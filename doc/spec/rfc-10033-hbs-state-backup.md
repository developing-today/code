# RFC 10033: Hash-Based Signatures: State and Backup Management

## Metadata

- **RFC:** [RFC 10033](https://www.rfc-editor.org/info/rfc10033/)
- **Title:** Hash-Based Signatures: State and Backup Management
- **Status:** Informational (IETF Stream, PQUIP WG / SEC Area)
- **Published:** September 2026
- **DOI:** `10.17487/RFC10033`
- **Authors:** T. Wiggers (PQShield), K. Bashiri (BSI), S. Kolbl (Google), J. Goodman (Crypto4A), S. Kousidis (BSI)
- **Normative References:** RFC 8391 (XMSS/XMSSMT), RFC 8554 (LMS/HSS), NIST SP 800-208
- **IANA Actions:** None

## 1. Applicability and Terminology (Sections 1 - 2)

Stateful Hash-Based Signatures (Stateful HBS: LMS/HSS and XMSS/XMSSMT) are **not** general-purpose signature schemes. Deployments SHOULD prefer stateless post-quantum algorithms such as SLH-DSA (FIPS 205) or ML-DSA (FIPS 204) unless strict signature-size or runtime constraints and tightly controlled signing environments (for example, HSM-backed firmware or software signing under RFC 9802 or CNSA 2.0) require Stateful HBS.

- **Private Key vs. State:** Separates the static **private key** (root seed) from the mutable **state** (consumed one-time signature, OTS, leaf index).
- **Transfer Primitives:** Distinguishes **key export**, **key import**, and cryptographically protected **key transfer** between hardware modules.

## 2. Core ACID and Operational Requirements (Sections 3 - 4)

- **ACID State Transitions:** Every OTS index increment MUST satisfy Atomicity, Consistency, Isolation, and Durability (ACID) and MUST commit the updated state to durable non-volatile storage **irrevocably before** releasing the resulting signature.
- **Anti-Rollback Hardware:** Mitigate RAM/NVM desynchronization, process forking, and VM snapshot or live-cloning hazards by running signing operations inside dedicated cryptographic hardware (HSMs) equipped with rollback-resistant monotonic counters.
- **Lifecycle Governance:** Enforce M-of-N administrative controls and separation of duties across 10-20+ year key lifetimes, perform periodic media degradation checks, and configure non-trivially-skippable warning thresholds (`M` remaining signatures).
- **External Detection:** Publishing signatures to public transparency logs (e.g., Certificate Transparency, RFC 9162) enables relying parties and monitors to detect catastrophic OTS index reuse.

## 3. Comparison of State Management Approaches (Section 5)

| #   | Approach                             | Mechanics                                                                                                                                                           | Trade-offs / Viability                                                                                                            |
| :-- | :----------------------------------- | :------------------------------------------------------------------------------------------------------------------------------------------------------------------ | :-------------------------------------------------------------------------------------------------------------------------------- |
| 1   | Multiple Public Keys (SP 800-208)    | Provision independent key pairs per signer/slot.                                                                                                                    | Increases ROM / trust-anchor storage footprint.                                                                                   |
| 2   | Distributed Multi-Trees (SP 800-208) | Root HSM (`HSMroot`) signs subordinate HSM trees.                                                                                                                   | Doubles signature size; `HSMroot` is SPOF; 5-10 yr HSM life vs. 10-20+ yr key life.                                               |
| 3   | **Sectorization**                    | Partition one height-`h` tree into `N = 2^(h-s)` independent height-`s` sectors with unique seeds + stored off-path auth nodes under the same root ID (`I`/`root`). | Zero signature-size increase, parallelizable, fault-isolated, zero cross-device runtime sync.                                     |
| 4   | Key/State Transfer                   | Full or partial state migration + fragment merging.                                                                                                                 | Supports migration before HSM EOL; requires atomic deletion at source.                                                            |
| 5   | Key Rotation (RFC 8649)              | Hash-of-root-key rotation chain.                                                                                                                                    | Shifts complexity to PKI; unusable for ROM/fuse-locked anchors.                                                                   |
| 6   | Variable-Length Signature Chains     | Research-class variable-depth chains.                                                                                                                               | Non-standard, variable verification latency, mixed authorization risk (**not viable**).                                           |
| 7   | Pre-Assigning States                 | Map monotonic object counters (e.g., release version numbers) 1:1 to OTS indices.                                                                                   | Failed releases must permanently skip their assigned index.                                                                       |
| 8   | Time-Based State Management          | Assign OTS blocks to monotonic wall-clock windows.                                                                                                                  | Wastes unused leaves; vulnerable to clock skew, monotonicity loss, and DoS.                                                       |
| 9   | Interval-Based Reservation (McGrew)  | Commit a reserved OTS interval to NVM upfront; dispense from RAM.                                                                                                   | Reduces NVM wear; power-loss forfeits unconsumed RAM indices, trading 2-12% larger signatures (over-provisioning) for durability. |

## 4. Backup Management Beyond SP 800-208 (Section 6)

To survive simultaneous catastrophic loss of both active bottom-level and top-level HSMs without violating OTS uniqueness:

1. **Pre-Generation:** During initial ceremony, generate `S` extra bottom-level trees at indices `Inew = {R .. R + S - 1}` (where `R + S < 2^h0`) using fresh random seeds.
2. **Root Signing:** Sign each backup tree's root with the top-level OTS key.
3. **Secure Export & Binding:** Export `(seed, root_signature, OTS_index, H_domain(seed || pubkey || leaf_index))` to offline protected backup media, then **irreversibly delete** the backup seeds and trees from the active HSM.
4. **Recovery Protocol:** On catastrophic loss, import the first unused backup seed into a replacement HSM, rebuild the bottom-level tree, **irreversibly delete** that seed from the backup medium, verify the domain-separated seed hash, and resume signing transparently (zero verifier changes required).

## 5. Implementation Checklist

- [ ] Enforce durable pre-release ACID state commits on dedicated rollback-resistant HSM hardware; forbid software-only VM cloning.
- [ ] Evaluate **Sectorization** (`N = 2^(h-s)`) when parallel signing or fault isolation is needed without multi-tree signature bloat.
- [ ] Implement configurable remaining-signature warning thresholds (`M`) and M-of-N key-ceremony controls.
- [ ] If implementing offline disaster recovery, bind exported backup seeds with a domain-separated hash of `(seed, pubkey, leaf_index)` and enforce irreversible deletion from both HSM (at export) and backup media (at import).
