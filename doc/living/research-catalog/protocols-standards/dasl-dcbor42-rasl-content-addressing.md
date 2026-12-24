---
slug: dasl-dcbor42-rasl-content-addressing
title: "DASL (dCBOR42 / MASL / RASL) & IPIP-499: Strict Content-Addressing Profiles for Interop"
category: protocols-standards
lane: decentralization-and-protocols
status: r1
last_researched_at: "2026-12-21"
next_refresh_at: "2027-02-01"
related_items:
  - ipfs-kubo-035-to-039-trustless-http-car-sweep-provider-2026.md
---

# `DASL` (`dCBOR42` / `MASL` / `RASL`) & `IPIP-499`: Strict Content-Addressing Profiles for Interop

## Starter Summary

Introduced alongside [IPFS Trustless HTTP retrieval](ipfs-kubo-035-to-039-trustless-http-car-sweep-provider-2026.md), **DASL** defines minimal, deterministic subsets of CIDs and IPLD (**`dCBOR42`**), metadata (**`MASL`**), and simple HTTP retrieval (**`RASL`**), complemented by **`IPIP-499` CID Profiles** to eliminate cross-tool CID mismatch.

## Key Questions for `r2` Promotion

1. **Rust Crate Support**: Audit Rust `dCBOR42` / `DASL` / `CAR` libraries suitable for `id` and Cloudflare R2 artifact verification.
2. **Comparison vs. ATProto DAG-CBOR**: Document exact canonicalization differences between `dCBOR42` and ATProto's DAG-CBOR subset.

## Primary Citations

- [IPFS Newsletter 205 — DASL & IPIP-499 Overview](https://blog.ipfs.tech/newsletter-205/)
