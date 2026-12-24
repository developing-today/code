# Starter Draft: MIMI Hub-Follower & PQ-MLS Cipher Suites (`draft-ietf-mls-pq-ciphersuites-09`) for `id`

- **Slug**: `mimi-hub-follower-and-pq-mls-ciphersuites-for-id-groups-starter`
- **Category**: Secure Group Messaging & Standards
- **Lane**: `decentralization-and-protocols` (Lane 2)
- **Status**: `r1` (starter draft)
- **Last Researched**: `2026-12-24`
- **Next Refresh**: `2027-03-24`
- **Parent Article**: [IETF MIMI & Post-Quantum MLS (Late 2026)](./mls-rfc9420-post-quantum-and-mimi-interoperable-messaging-2026.md)
- **Tracking**: `Refs #20785`

## Architecture Sketch

- **Room vs. Group Separation**: Map `id` rooms to MIMI's single-role-per-participant policy model (`draft-ietf-mimi-room-policy-04`) while delegating E2EE group state to an MLS (`RFC 9420`) ratchet tree.
- **Cipher Suite Target**: Standardize on `0x0011` (`MLS_128_MLKEM768X25519_AES256GCM_SHA384_Ed25519`) as the initial hybrid HNDL-resistant suite once `openmls` / `mls-rs` expose `draft-ietf-mls-pq-ciphersuites-09` IDs, with a clean upgrade path to `0x0021` (`ML-KEM-768` + `ML-DSA-65`).
- **Open Questions**: Measure KeyPackage and Commit sizes on 50–500 member `id` rooms over mobile/relayed links, and evaluate `draft-ietf-mls-ratchet-tree-options` for bandwidth reduction.
