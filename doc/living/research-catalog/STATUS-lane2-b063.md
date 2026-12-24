# Research Library Status Tracker — Lane 2 (`decentralization-and-protocols`), Batch `lane2-b063`

- **Batch ID**: `lane2-b063`
- **Series**: `research-library-lane2-b063-v1`
- **Base Commit**: `7db6c5da4ad555432eed10d1aaa0f33d95a15f2c` (`origin/main`)
- **Completed At**: `2026-12-24T18:30:00Z`
- **Issue Refs**: `Refs #20785` (additive only; never `Fixes`/`Closes`)

## Completed & Refreshed Items (`lane2-b063`)

| slug | category | lane | status | last_researched_at | next_refresh_at | related_items | issue/PR link | key takeaways | gaps |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| [sigsum-v2-c2sp-tlog-witness-v11-mldsa44-and-tlog-tiles-vs-reed-2026](./decentralization-and-protocols/sigsum-v2-c2sp-tlog-witness-v11-mldsa44-and-tlog-tiles-vs-reed-2026.md) | crypto-logs | `decentralization-and-protocols` | `r2` | `2026-12-24` | `2027-03-24` | `c2sp-tlog-witness-and-sigsum-v2-for-cloudflare-nix-binary-cache-starter` | `#20785` | Sigsum v2 composes C2SP specs; `tlog-witness` v1.1 (Oct 2026) recommends `ML-DSA-44`, adds `/sign-subtree` (MTC) & CDN monitor endpoint; `tlog-tiles` serves immutable 8 KiB tiles. | Joint Sigsum+Sigstore v2 leaf (`C2SP/C2SP#244`) still WIP; no GA date yet. |
| [automerge-mask-author-repo-30-subduction-sedimentree-and-go-py-interop-2026](./decentralization-and-protocols/automerge-mask-author-repo-30-subduction-sedimentree-and-go-py-interop-2026.md) | crdt-sync | `decentralization-and-protocols` | `r2` | `2026-12-24` | `2027-03-24` | `automerge-mask-author-and-repo-30-subduction-for-id-and-super-starter` | `#20785` | `Automerge.maskAuthor` (`#1581`/`#1595`) hides post-frontier edits non-destructively; `automerge-repo v3.0-alpha.1` moves to Subduction/Sedimentree with loose commits; `get_marks` `9.05ms -> 1.6µs`; Go/Python interop. | `repo v3.0` is alpha; Keyhive unaudited; `subduction_keyhive` still on `keyhive_core v0.7.0`. |
| [http3-masque-cloudflare-privacy-proxy-mesh-and-envoy-hardening-late-2026-refresh](./decentralization-and-protocols/http3-masque-cloudflare-privacy-proxy-mesh-and-envoy-hardening-late-2026-refresh.md) | http3-proxying | `decentralization-and-protocols` | `r2` (refresh) | `2026-12-24` | `2027-03-24` | `masque-connect-udp-envoy-hardening-and-cloudflare-mesh-for-fleet-starter` | `#20785` | Cloudflare Privacy Proxy (Dec 2026) offers Enterprise single/double-hop MASQUE + Privacy Pass; Cloudflare Mesh (Oct 2026) replaces WARP Connector; Envoy `CONNECT-UDP` needs 5-control hardening. | Privacy Proxy is Enterprise-only; no self-serve Workers MASQUE egress yet. |

## Starter Drafts Added (`r1`)

| slug | category | lane | status | last_researched_at | next_refresh_at | parent |
| --- | --- | --- | --- | --- | --- | --- |
| [c2sp-tlog-witness-and-sigsum-v2-for-cloudflare-nix-binary-cache-starter](./decentralization-and-protocols/c2sp-tlog-witness-and-sigsum-v2-for-cloudflare-nix-binary-cache-starter.md) | crypto-logs | `decentralization-and-protocols` | `r1` | `2026-12-24` | `2027-02-24` | `sigsum-v2-c2sp-tlog-witness-v11-mldsa44-and-tlog-tiles-vs-reed-2026` |
| [automerge-mask-author-and-repo-30-subduction-for-id-and-super-starter](./decentralization-and-protocols/automerge-mask-author-and-repo-30-subduction-for-id-and-super-starter.md) | crdt-sync | `decentralization-and-protocols` | `r1` | `2026-12-24` | `2027-02-24` | `automerge-mask-author-repo-30-subduction-sedimentree-and-go-py-interop-2026` |
| [masque-connect-udp-envoy-hardening-and-cloudflare-mesh-for-fleet-starter](./decentralization-and-protocols/masque-connect-udp-envoy-hardening-and-cloudflare-mesh-for-fleet-starter.md) | http3-proxying | `decentralization-and-protocols` | `r1` | `2026-12-24` | `2027-02-24` | `http3-masque-cloudflare-privacy-proxy-mesh-and-envoy-hardening-late-2026-refresh` |

## Newly Queued Items (`lane2-b064+`)

| slug | category | lane | status | target_batch | issue_ref | rationale |
| --- | --- | --- | --- | --- | --- | --- |
| `ietf-merkle-tree-certificates-plants-07-and-cloudflare-chrome-deployment-2026` | crypto-logs | `decentralization-and-protocols` | `queued` | `lane2-b064` | `#20785` | Follow up on `draft-ietf-plants-merkle-tree-certs-07`, Let's Encrypt & Cloudflare CDN MTC deployment from Transparency.dev Summit 2026. |
| `c2sp-tlog-addenda-git-ratchet-and-logcabin-witness-2026` | crypto-logs | `decentralization-and-protocols` | `queued` | `lane2-b064` | `#20785` | Investigate `tlog-addenda` (mirroring/redaction), `git-ratchet` (Git commit transparency), and LogCabin split-view-resistant witness. |
| `saorsa-gossip-swim-hyparview-ant-quic-vs-iroh-gossip-2026` | p2p-gossip | `decentralization-and-protocols` | `queued` | `lane2-b064` | `#20785` | Carried from `lane2-b062`: compare Saorsa SWIM/HyParView over QUIC against `iroh-gossip v0.103`. |
| `cloudflare-ohttp-relay-rfc9458-and-privacy-pass-rfc9576-for-id-2026` | http3-privacy | `decentralization-and-protocols` | `queued` | `lane2-b064` | `#20785` | Evaluate Cloudflare OHTTP Relay + Privacy Pass tokens for unlinkable metadata-private requests in `id` and `Launchpad`. |
