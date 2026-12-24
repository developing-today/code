# C2SP `tlog-witness` & Sigsum v2 for Cloudflare/Nix Binary Cache (Starter)

- **Slug**: `c2sp-tlog-witness-and-sigsum-v2-for-cloudflare-nix-binary-cache-starter`
- **Lane**: `decentralization-and-protocols` (`lane2-b063`)
- **Status**: `r1` (starter draft)
- **Last Researched**: `2026-12-24`
- **Next Refresh**: `2027-02-24`
- **Parent Research**: [Sigsum v2, C2SP `tlog-witness` v1.1 (`ML-DSA-44`), and `tlog-tiles` vs. Reed (Late 2026)](./sigsum-v2-c2sp-tlog-witness-v11-mldsa44-and-tlog-tiles-vs-reed-2026.md)

## Goal

Design a lightweight, static-tile transparency log on Cloudflare R2 (`c2sp.org/tlog-tiles`) cosigned by `c2sp.org/tlog-witness` v1.1 (`ML-DSA-44` / Ed25519) witnesses to make our Cloudflare Nix binary cache and `Launchpad` release artifacts tamper-evident and offline-verifiable.

## Open Questions & Next Steps

- [ ] Prototype publishing `8,192`-byte `tlog-tiles` + `/checkpoint` into an R2 bucket with immutable cache headers for `/tile/` and short TTL for `/checkpoint`.
- [ ] Evaluate running a homelab witness (atomic SQLite checkpoint CAS) plus enrolling in a public C2SP witness pool.
- [ ] Track `C2SP/C2SP#244` for the unified Sigsum v2 / Sigstore post-quantum leaf format.
