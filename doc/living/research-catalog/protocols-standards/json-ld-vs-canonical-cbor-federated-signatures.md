---
slug: json-ld-vs-canonical-cbor-federated-signatures
title: "JSON-LD (FEP-8b32) vs. Canonical DAG-CBOR/dCBOR42 (ATProto/DASL) for Federated Signatures"
category: protocols-standards
lane: decentralization-and-protocols
status: r1
last_researched_at: "2026-12-21"
next_refresh_at: "2027-02-01"
related_items:
  - activitypub-fep-8b32-fep-ef61-integrity-proofs-jsonld-2026.md
---

# JSON-LD (`FEP-8b32`) vs. Canonical `DAG-CBOR`/`dCBOR42` (`ATProto`/`DASL`) for Federated Signatures

## Starter Summary

Contrasts RDF/JSON-LD signing ([`FEP-8b32`](activitypub-fep-8b32-fep-ef61-integrity-proofs-jsonld-2026.md)) against deterministic binary CBOR signing (`DAG-CBOR`/`dCBOR42`) on parser security, Wasm code size, and schema evolution.

## Key Questions for `r2` Promotion

1. **Canonicalization Attack Surface**: Catalog known JSON-LD remote-context/parser-differential bugs vs. strict `dCBOR42` byte-equality checks.
2. **Standard Choice for `id`**: Document a clear signing-format decision record for `id` portable records.

## Primary Citations

- [SocialHub — `FEP-8b32` JSON-LD vs. JSON Discussions (2025–2026)](https://socialhub.activitypub.rocks/t/fep-8b32-object-integrity-proofs/2725?page=6)
