# Research-Inventory Triage — Discovery Part 1: URIs, pkarr, Ecosystem Ladder, & Private Holders

- **Snapshot commit**: `84deec1545dadd99c6b1932c19aba97748c154fe`
- **Generated (UTC)**: `2026-12-09T20:25:03Z`
- **Tracking**: Refs #20788, Refs #18437, Refs #20785
- **Scope**: 8 un-issued `discovery` entries from `pkgs/id/book/research/idea-inventory.toml` (`IDEA-0019`, `IDEA-0040`, `IDEA-0041`, `IDEA-0042`, `IDEA-0043`, `IDEA-0379`, `IDEA-0380`, `IDEA-0385`).
- **Dedupe evidence**: Checked live GitHub issues (closed `#10706`, `#10708`, `#10712`, `#18519`; `#10709`, `#6277`, `#2091`, `#6312`, `#6276`, `#9106`, `#9109`, `#9117`, `#6291`) and `pkgs/id/crates/id-core/src/holders.rs:16`.
- **Producer verification**: `compiled_by_producer: false` (`statically_audited_only`).

> **Status update (`2026-12-30`, re-verified at `7a5c5038e12d`)**: Packets **D1-A** and **D1-C** have landed and **D1-B** is partially landed on `main` since the `84deec1545` triage snapshot:
>
> - **Packet D1-A (`IDEA-0019`, `#22072` / PR `#22419` / `#9117` / `#10980`, `landed`)**: Core `id://` URI parsing, IDNA canonical-length checks, formatting, v2 range/hint support, and runtime namespace handler dispatch are implemented in `pkgs/id/crates/id-core/src/id_uri.rs` (1,047 lines; `MAX_ID_URI_LEN`, `Component`, `IdUriError`, `IdUri::parse`), `pkgs/id/crates/id-core/src/id_uri_parse.rs` (427 lines; `SCHEME`, `VERSION`, `CONTENT_PROFILE`, `UriTarget`, `IdUriV1::parse`), `pkgs/id/crates/id-core/src/id_uri_format.rs` (125 lines; `format`, `format_array`, `format_content`, `resolve_context`), `pkgs/id/crates/id-core/src/id_uri_v2.rs` (465 lines; `IdUriV2Error`, `ByteRange`, `IdUriV2::parse`, `via_hints`), and `pkgs/id/crates/id-core/src/id_namespace.rs` (994 lines; `CoreType`, `Encoding`, `HandlerId`, `NamespaceDeclaration`, `NamespaceRegistry`).
> - **Packet D1-B (`IDEA-0043`, `#22096` / `#6291`, `partially-landed`)**: Signed program bundle export/fork (`#11498`), offline sideload with provenance (`#11499`), and world template export/create/resume (`#8282`) have landed as separate components across `pkgs/id/crates/id-worlds/src/program_bundle.rs` (2,492 lines; `BUNDLE_MAGIC`, `MAX_MANIFEST_BYTES`, `MAX_LINEAGE_DEPTH`, `PLAZA_ABI_FAMILY`, `PLAZA_ABI_VERSION`); a single verified end-to-end v1 user flow remains open.
> - **Packet D1-C (`IDEA-0379` & `IDEA-0385`, `#23399`, `landed`)**: Both halves of Packet D1-C are now landed. Authenticated bounded peer announcements (`IDEA-0379`) live in `pkgs/id/crates/id-core/src/discovery.rs` (1,499 lines; `PeerAnnouncement`, `PeerInfo`, `PeerDiscovery`, `MAX_PEERS`), `pkgs/id/crates/id-cli/src/peer_announcement.rs` (255 lines), and `pkgs/id/crates/id-cli/src/commands/serve/discovery_wiring.rs` (1,553 lines). Private-world holder discovery framing and Bloom-filter prioritization (`IDEA-0385`, `#23399`) live in `pkgs/id/crates/id-core/src/private_holders.rs` (852 lines; `PRIVATE_HOLDER_FRAME_MAGIC`, `PRIVATE_HOLDER_VERSION`, `WorldHolderKey::derive`, `topic`, `world_tag`) and `pkgs/id/crates/id-core/src/holder_bloom.rs` (265 lines; `HolderBloom`, `build`, `may_hold`, `encode`, `decode`, `prioritize`).

## 1. Entry Accounting Table (8 Entries)

| Entry ID    | Tier | Disposition                                                                    | Target Packet / Existing Issue / Reason                                                                                                                                                    |
| ----------- | ---- | ------------------------------------------------------------------------------ | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| `IDEA-0019` | 1    | **Clustered -> Packet D1-A**                                                   | Portable `id://` URI scheme naming objects and namespaces in text form with per-namespace handlers and encodings (`#9117`).                                                                |
| `IDEA-0040` | 2    | **Partially landed / deduped (`#10706`, `#10708`, `#10712`, `#18519` closed)** | Publish-to-pkarr (`#10706`), resolver (`#10708`), registry endpoint (`#10712`), and Mainline DHT (`#18519`) landed; remaining visibility/federation tracked by `#10709`, `#6277`, `#2091`. |
| `IDEA-0041` | 2    | **Flagged: broad roadmap umbrella (`#6312`, `#6276`)**                         | Multi-phase milestone ("hosted worlds v1 and discovery, then agents in worlds") — too broad for a single issue; already decomposed under `#6312` / `#6276`.                                |
| `IDEA-0042` | 2    | **Flagged: already tracked by Epic `#9106` / `#9109`**                         | Statement verbatim references Epic `#9106` and Atlas Part C `#9109`.                                                                                                                       |
| `IDEA-0043` | 2    | **Clustered -> Packet D1-B**                                                   | Program ecosystem ladder v1 (`#6291`): signed bundle export, offline import, fork with structural attribution, world template export/import.                                               |
| `IDEA-0379` | 3    | **Clustered -> Packet D1-C**                                                   | Authenticated peer announcements and bounded discovery preventing spoofing and flooding.                                                                                                   |
| `IDEA-0380` | 3    | **Partially landed / deduped (`#10706`, `#10708` closed; `#10709` open)**      | Operator-signed pkarr publish (`#10706`) and resolver (`#10708`) are closed; `#10709` owns remaining subscription/visibility settings.                                                     |
| `IDEA-0385` | 3    | **Clustered -> Packet D1-C**                                                   | Private-world holder discovery protocol plugging into `ProviderTable`/`HolderAnnouncement` without leaking holdings (`holders.rs:16`).                                                     |

## 2. Issue-Ready Packets

### Packet D1-A: Portable `id://` URI scheme parser, formatter, and per-namespace encodings

- **Proposed title**: `feat(id-core): implement portable id:// URI scheme parser, formatter, and per-namespace handler encodings`
- **Covers**: `IDEA-0019`
- **Problem statement**: Objects and namespaces need a canonical portable `id://` URI representation with strict parsing, round-trip formatting, and per-namespace handler/encoding dispatch (`#9117`).
- **Dedupe evidence**: Checked `#9117` and open discovery issues; no open implementation issue covers the canonical `id://` URI parser/formatter crate surface.
- **Acceptance sketch**:
  1. Implement `id://` URI parser, canonical serializer, and namespace handler registry hook in `id-core`.
  2. Add property/conformance tests covering valid URIs, malformed inputs, and round-trip canonicalization.

### Packet D1-B: Program ecosystem ladder v1 (offline bundle export/import, attribution fork, world templates)

- **Proposed title**: `feat(id-worlds,id-cli): complete program ecosystem ladder v1 (signed bundle export/import, attribution fork, world templates)`
- **Covers**: `IDEA-0043`
- **Problem statement**: Offline program sharing (`#6291`) requires four zero-network operations: export a program as one signed bundle file, import it offline into a world, fork it with structural attribution, and export/import worlds as template packages.
- **Dedupe evidence**: Checked `#6291`; no single open issue tracks completing all four offline ladder-v1 CLI/runtime operations together.
- **Acceptance sketch**:
  1. Implement signed bundle export/import, structural-attribution fork, and world template export/import commands.
  2. Add offline round-trip integration tests proving zero network dependency and intact attribution lineage.

### Packet D1-C: Authenticated bounded peer announcements and private-world holder discovery

- **Proposed title**: `feat(id-core,id-sync): add authenticated bounded peer announcements and private-world holder discovery protocol`
- **Covers**: `IDEA-0379`, `IDEA-0385`
- **Problem statement**: Peer discovery needs authenticated announcements with strict result bounds to prevent spoofing and flooding, and `holders.rs:16` currently implements only public-world holder discovery while deferring private-world holder discovery that must avoid leaking holdings to unauthorized observers.
- **Dedupe evidence**: Checked closed `#18519` (Mainline DHT announce/resolve) and open discovery issues; neither owns bounded announcement anti-flood authentication or private-world holder discovery.
- **Acceptance sketch**:
  1. Authenticate peer announcements and enforce bounded discovery response caps with spoof/flood negative tests.
  2. Design and implement private-world holder discovery plugged into `ProviderTable`/`HolderAnnouncement` with non-leakage tests.

## 3. Fleet Schedule Registry Cross-Reference

Scheduled CI and repository drift checks for `developing-today/code` are tracked in [`doc/fleet-schedule-registry.md`](../../fleet-schedule-registry.md) (Surface 4 — GitHub Actions schedules, L801–L922, heading `107 entries`). At snapshot `7a5c5038e12da057e6dbd77013fc2a4c737ca9b5` (`2027-01-02T19:13:00Z`), Surface 4 matches `107/107` top-level `on.schedule` workflows across `202` `.github/workflows/*.yml` files (including `.github/workflows/tofu-cloudflare.yml`). No discovery, `id-core`, or workflow files were modified by this doc-only cross-reference.
