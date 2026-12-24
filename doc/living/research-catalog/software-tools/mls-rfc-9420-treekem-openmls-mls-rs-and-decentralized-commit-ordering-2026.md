---
slug: mls-rfc-9420-treekem-openmls-mls-rs-and-decentralized-commit-ordering-2026
title: "Messaging Layer Security (RFC 9420) & TreeKEM in 2026: O(log N) Group E2EE, OpenMLS/mls-rs, Post-Quantum ML-KEM Suites & P2P Commit-Ordering Limits"
category: software-tools
lane: decentralization-and-protocols
status: r2
last_researched_at: "2026-12-22"
next_refresh_at: "2027-03-22"
related_items:
  - mls-rfc-9420-vs-beekem-and-p2panda-encryption-for-p2p-groups.md
---

# Messaging Layer Security (`RFC 9420`) & `TreeKEM` in 2026: `O(log N)` Group E2EE, `OpenMLS`/`mls-rs`, Post-Quantum `ML-KEM` Suites & P2P Commit-Ordering Limits

## Summary

**Messaging Layer Security (`RFC 9420`)** standardizes Continuous Group Key Agreement (CGKA) using a binary ratchet tree (**`TreeKEM`**) over **HPKE (`RFC 9180`)**, reducing group rekeying for $N$ members from $O(N)$ pairwise / $O(N^2)$ Sender Keys recovery down to **`O(log2 N)` ciphertexts** while providing both **Forward Secrecy (FS)** and **Post-Compromise Security (PCS)** across epochs. However, two structural constraints in `RFC 9420` explain why pure P2P/local-first apps often reach for `Keyhive` (`BeeKEM`) or `p2panda-encryption` instead: **MLS does not order concurrent commits (Section 14)**, and **the ratchet tree exposes full group membership (Section 16.4.3)**.

## Architecture & Evolution

- **`TreeKEM` Mechanics (`RFC 9420` Sections 1, 4, 7, 8)**:
  - Members occupy leaves; interior parent nodes hold HPKE key pairs; one `UpdatePath` refreshes keys from the committer's leaf to the root using ~$\log_2(N)$ HPKE encryptions along the filtered direct path.
  - **Integrity**: Tree hashes (Section 7.8) and parent hashes bind into `GroupContext` (Section 8.1) and the epoch key schedule so a malicious server cannot hand a member a doctored tree.
- **Rust Implementations & Post-Quantum Status (2026)**:
  - Production Rust crates: **`OpenMLS`** (`openmls/openmls`, with draft hybrid Kyber/ML-KEM branches) and AWS's **`mls-rs`**.
  - Default suite is `MLS_128_DHKEMX25519_AES128GCM_SHA256_Ed25519`; IANA reserved **`0x0006`** (hybrid X25519+Kyber) and **`0x0007`** (ML-KEM), though final PQ cipher suite RFCs remained in draft as of 2026—meaning X25519-only groups remain exposed to harvest-now-decrypt-later quantum risk.

## Design Trade-Offs & Failure Modes

- **No Built-In Commit Ordering (`RFC 9420` Section 14)**: If two offline peers issue commits from the same epoch, only one can win; standard MLS relies on a centralized **Delivery Service (DS)** to serialize commits. Decentralized P2P apps must either layer consensus/epoch-forking or use a decentralized CGKA (`BeeKEM` in `Keyhive`, `p2panda-encryption`).
- **Membership Visibility (`RFC 9420` Section 16.4.3)**: Every leaf carries a member credential, and `PublicMessage` Add/Remove proposals expose membership changes to any validating Delivery Service.

## Cross-Platform, Wasm & Android Implications

- Both `OpenMLS` and `mls-rs` are pure Rust and compile cleanly for Linux, macOS, Android, iOS, and Wasm—making `RFC 9420` ideal for server-assisted `Fleet`/`Super` channels while decentralized `id` groups must address commit ordering.

## Concrete Relevance to `developing-today/code`

- **Group E2EE Architecture Decision**: Compare **[`MLS` (`RFC 9420`) vs. `BeeKEM` (`Keyhive`) vs. `p2panda-encryption` for `id` & `Fleet` groups](mls-rfc-9420-vs-beekem-and-p2panda-encryption-for-p2p-groups.md)**.

## Fact vs. Vendor Claim vs. Speculation

- **Verified Facts**: `RFC 9420` `TreeKEM` `O(log2 N)` rekeying vs. `O(N)`/`O(N^2)` Sender Keys, `RFC 9180` HPKE, tree/parent hashes (`Section 7.8`), `GroupContext` (`Section 8.1`), non-ordering of concurrent commits (`Section 14`), membership exposure (`Section 16.4.3`), `OpenMLS`/`mls-rs` Rust crates, and reserved IANA PQ suites `0x0006`/`0x0007` are verified from `blogs.lupyd.com` (Nov 4, 2026), `quantumsequrity.com`, and `arxiv.org/html/2502.18303v2` (Feb 27, 2026).

## Primary Citations

- [Lupyd Engineering — `TreeKEM` Explained: `MLS` (`RFC 9420`) Group Keys in `log(n)` & What It Does Not Do (Nov 4, 2026)](https://blogs.lupyd.com/blog/treekem-explained/)
- [arXiv `2502.18303v2` — Analysis of Efficiency of the Messaging Layer Security (`RFC 9420`) Protocol (Feb 27, 2026)](https://arxiv.org/html/2502.18303v2)
- [QNSQY — `MLS` Protocol Deep Dive (`OpenMLS`, `HPKE` & Post-Quantum `ML-KEM` Suites)](https://quantumsequrity.com/blog/mls-protocol-deep-dive)
