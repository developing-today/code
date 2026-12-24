# Backstitch (Automerge for Godot), Subduction & Bijou64 (2026)

- **Slug**: `backstitch-automerge-godot-collab-and-subduction-bijou64-2026`
- **Category**: Local-First & CRDTs
- **Lane**: `decentralization-and-protocols` (Lane 2)
- **Status**: `r2` (researched)
- **Last Researched**: `2026-12-24`
- **Next Refresh**: `2027-06-24`
- **Related Items**:
  - [Backstitch Spatial CRDT Diffs & Bijou64 Varints Starter](./backstitch-spatial-crdt-diffs-and-bijou64-varints-for-id-and-roc-arcade-starter.md)
  - [Loro CRDT & Eg-Walker Late-2026 Refresh](./loro-crdt-and-diamond-types-late-2026-refresh.md)
  - [Iroh 1.0–1.7 Modular Protocols Refresh](./iroh-10-modular-protocols-gossip-blobs-docs-2026-refresh.md)
- **Tracking**: `Refs #20785`

## 1. Executive Summary

In mid-2026, Ink & Switch shipped two complementary local-first building blocks that directly inform collaborative tooling and binary sync wire formats: **Backstitch** (formerly Beckett, launched June 2026 in partnership with the Endless Foundation) brings Automerge-backed real-time version control, branching, and spatial node-property diffs to the Godot game engine while remaining compatible with Git ([Ink & Switch Dispatch 018](https://www.inkandswitch.com/newsletter/dispatch-018/), [backstitch.dev](https://backstitch.dev/)). In parallel, Ink & Switch introduced **Bijou64** (May 26, 2026), a canonical variable-length integer encoding created for the **Subduction** sync layer and **Keyhive** capability-based local-first auth stack to eliminate non-canonical/malleable varint parsing bugs at the structural level ([Ink & Switch Bijou64](https://www.inkandswitch.com/tangents/bijou64/), [InfoQ Bijou64](https://www.infoq.com/news/2026/07/bijou64-canonical-varint/)).

## 2. Architecture & Design

### 2.1 Backstitch: Spatial Scene CRDTs Alongside Git

- **Problem**: Godot `.tscn` / `.tres` scene files flatten hierarchical node trees and spatial transforms (`position`, `rotation`, `scale`) into line-oriented text. Concurrent edits to adjacent lines trigger Git text merge conflicts and conflict markers that prevent Godot from loading the scene at all ([Backstitch Notebook](https://www.inkandswitch.com/project/backstitch/notebook/)).
- **Model**: Backstitch embeds an **Automerge** CRDT document layer inside a Godot plugin (`res://backstitch.cfg/` stores project ID, `checked_out_branch_doc_id`, and optional `server_url`) ([inkandswitch/backstitch](https://github.com/inkandswitch/backstitch)). Saving a scene pushes structured changes immediately; branching, merging, reverting, and visual node-property diffing run natively in the editor.
- **Sync & Webviewer**: Projects remain local-first (usable fully offline), optionally syncing over WebSockets with a self-hostable Rust Automerge sync server ([automerge-rust-sync-server](https://github.com/paulsonnentag/automerge-rust-sync-server/)). Pairing the server with `backstitch-webviewer` (behind Caddy HTTPS) lets collaborators open a branch URL and play WebGL-compatible Godot builds directly in a browser without manual exports.
- **Git Coexistence**: Teams use Backstitch for high-frequency daily scene/resource collaboration and commit milestones to Git for long-term release history.

### 2.2 Subduction, Keyhive, BeeKEM & Bijou64

- **Subduction + Keyhive + BeeKEM**: Ink & Switch's local-first sync (`Subduction`) and capability/E2EE access control (`Keyhive`, with its group encryption layer `BeeKEM` undergoing formal verification in 2026) require deterministic, canonical wire encodings so cryptographic hashes and signatures cannot be malleated by alternate integer representations ([Dispatch 018](https://www.inkandswitch.com/newsletter/dispatch-018/)).
- **Bijou64 Wire Format**:
  - **Direct values (`0`–`247`)**: First byte encodes the integer directly with zero extra metadata.
  - **Tag bytes (`248`–`255`)**: Signal 1 to 8 trailing payload bytes, where each length tier adds a fixed constant offset so lower values cannot be overlong-encoded into wider tiers ([InfoQ Bijou64](https://www.infoq.com/news/2026/07/bijou64-canonical-varint/)).
  - **Implementations**: Reference Rust crate on `crates.io` (dual MIT/Apache-2.0), npm JS wrappers, community ports in Elixir/Go/Perl/Java, plus width variants `bijou32` and `bijou128`.

## 3. Trade-Offs, Failure Modes & Limitations

- **Alpha Stability & Backup Hygiene**: Backstitch is explicitly alpha-grade software; Ink & Switch warns against relying on it or the public `https://alpha.backstitch.dev/` server as a sole backup and recommends self-hosting plus Git milestones ([inkandswitch/backstitch](https://github.com/inkandswitch/backstitch), [Endless Studios](https://access.endlessstudios.com/blog/nobody-is-here-to-do-version-control-how-real-time-collaboration-in-godot-is-changing-the-game-design-classroom)).
- **Domain-Specific Spatial Conflicts**: Automerge automatically picks a deterministic winner on concurrent same-property edits while preserving conflicting values, but preserving engine-level invariants (e.g., concurrent reparenting or colliding child additions in a scene tree) still requires Godot-aware conflict UI rather than raw CRDT resolution ([Backstitch Notebook](https://www.inkandswitch.com/project/backstitch/notebook/)).
- **Bijou64 Ecosystem Adoption**: Unlike LEB128/ULEB128 or QUIC varints (`RFC 9000`), Bijou64 is new (May 2026); it shines in greenfield canonical-hashing protocols (CRDT ops, capability tokens, Merkle payloads) rather than interoperating with legacy protobuf/QUIC parsers.

## 4. Cross-Platform, Wasm & Android Implications

- **Rust + Wasm**: Both Automerge (Rust core + Wasm) and `bijou64` (no-std-friendly Rust + npm) compile cleanly for browser Wasm and Android native/JNI targets.
- **Browser Playtesting**: Backstitch's Webviewer model demonstrates a strong pattern for zero-install playtesting from synced CRDT branches—directly applicable to browser-hosted game previews.

## 5. Concrete Relevance to `developing-today/code`

- **ROC Arcade (`#28437`)**: Backstitch's spatial-diff + branch-URL playtest workflow is an ideal blueprint for collaborative level/asset editing and instant browser previews of ROC Arcade cartridges.
- **`id` & Local-First Sync**: Adopting `bijou64` for canonical integer encoding in signed local-first envelopes (e.g., alongside BLAKE3/Willow/Keyhive-style capability tokens) eliminates non-canonical varint malleability bugs without adding runtime canonicality checks.
- **Related Ink & Switch 2026 Tracks to Watch**: **Coln** (dependently-typed local-first schema DB for incremental Lean proof checking) and **Livelymerge** (synchronized Smalltalk-like heap over Automerge) ([Ink & Switch Dispatches](https://www.inkandswitch.com/newsletter/)).

## 6. Verification & Epistemic Notes

- **Verified Facts**: Backstitch's June 2026 launch, Automerge core, `res://backstitch.cfg/` layout, self-hostable WebSocket sync server + Webviewer, and Bijou64's `0–247` / `248–255` offset-tagged canonical encoding are verified from Ink & Switch primary posts, GitHub READMEs, and InfoQ coverage.
- **Gaps / Next Verification**: Benchmark `bijou64` vs. LEB128/QUIC varint throughput in Rust for `id` wire frames, and track Subduction's public crate stabilization.
