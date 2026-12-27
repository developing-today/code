# Automerge `maskAuthor` & `automerge-repo v3.0` Subduction for `id` and `Super` (Starter)

- **Slug**: `automerge-mask-author-and-repo-30-subduction-for-id-and-super-starter`
- **Lane**: `decentralization-and-protocols` (`lane2-b063`)
- **Status**: `r1` (starter draft)
- **Last Researched**: `2026-12-24`
- **Next Refresh**: `2027-02-24`
- **Parent Research**: [Automerge `maskAuthor`, `automerge-repo v3.0` on Subduction/Sedimentree, and Go/Python Interop (Late 2026)](./automerge-mask-author-repo-30-subduction-sedimentree-and-go-py-interop-2026.md)

## Goal

Evaluate adopting `Automerge.maskAuthor` (partial write-frontier hiding for Keyhive revocation and AI-agent edit staging) alongside `subduction_hyper` embedded in `Super`'s Rust `axum` server as a ciphertext-only Sedimentree sync relay for `id`.

## Open Questions & Next Steps

- [ ] Benchmark `maskAuthor` + `get_marks` (`#1571`) on 100k-char documents in Wasm and native Rust.
- [ ] Prototype mounting `subduction_hyper` (Axum extractor) with upstream-only subscription propagation (`#298`) and Iroh/QUIC peer transport.
- [ ] Track `automerge-repo v3.0` graduation from alpha and `subduction_keyhive` catching up to `keyhive_core v0.10.0`.
