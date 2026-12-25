# Automerge `3.6`, Automerge Repo `3.0` GA, Keyhive Dec 2026 (Padmé Padding, Zeroization, Keyline), `subduction_hyper`, Iroh `1.0`, and Cloudflare Durable Objects (Dec 2026)

- **Lane**: Research Library Lane 2 — Decentralization & Protocols (`lane2-b079`)
- **Last verified**: 2026-12-25
- **Tracking**: `Refs #20785`
- **Primary targets**: `id`, `Super`, `Fleet`, `Launchpad`, Cloudflare Durable Objects / Nix
- **Related catalog notes**:
  - [Automerge `3.5` vs. Loro `1.20` vs. Yjs `13.6` CRDT Comparison (2026): 100× Memory Reduction, Fugue Non-Interleaving, and Wasm Bundle Trade-Offs](./automerge-3-5-vs-loro-1-20-vs-yjs-13-6-crdt-comparison-2026-100x-memory-reduction-fugue-non-interleaving-and-wasm-bundle-tradeoffs-2026.md)
  - [Automerge Mask-Author, Repo `3.0`, Subduction, Sedimentree, and Go/Py Interop (2026)](./automerge-mask-author-repo-30-subduction-sedimentree-and-go-py-interop-2026.md)
  - [Automerge Hexane v1, `redb`, Subduction vs. Loro `1.20` Shallow Snapshots and Wasm (2026)](./automerge-hexane-v1-redb-subduction-vs-loro-120-shallow-snapshots-and-wasm-2026.md)
  - [Keyhive `0.6` Relay Access and Automerge Repo `3` for `id` Sync (Starter)](./keyhive-06-relay-access-and-automerge-repo-3-for-id-sync-starter.md)
  - [Backstitch Automerge Godot Collab and Subduction `bijou64` (2026)](./backstitch-automerge-godot-collab-and-subduction-bijou64-2026.md)
  - [`noq` QUIC and `iroh-blobs` `1.0` Modular P2P Transport Refresh (2026)](./noq-quic-and-iroh-blobs-10-modular-p2p-transport-refresh-2026.md)

## Executive Summary

On **December 9, 2026**, the Automerge team shipped **Automerge Repo `3.0` GA** (rebuilt on Subduction with optional Keyhive E2EE, deprecating standalone `automerge-repo-keyhive`) alongside **Automerge `3.6`** (rolling signed document histories and view points under author masks) and major **Keyhive** security and performance hardening ([*This Month in Automerge: December '26*](https://automerge.org/blog/2026-december/?ref=arabroot.io)). Combined with the July–November 2026 Rust stack releases (`automerge 0.11–0.12`, `autosurgeon 0.14`, `samod 0.15`, `subduction_hyper`, `iroh v1.0` transport, and Cloudflare Durable Objects integration), Automerge now offers a cohesive local-first stack with verifiable provenance and cryptographic access control — while explicitly flagging that **Keyhive remains alpha pending a 2027 red-team audit**.

## 1. December 2026 Release Breakdown (`Automerge 3.6`, `Repo 3.0`, `Keyhive`, `Subduction`)

| Component | Verified Late-2026 Capabilities | Maturity & Security Guardrails |
| --- | --- | --- |
| **Automerge `3.6` (JS) / `0.11`–`0.12` (Rust)** | Rolling cryptographic history signing (`Automerge.init({ attested: true, author })`, `signingRequests(doc)`, `insertSignatures(doc, signatures)`), view points for reading under an author mask, sealed Hexane API boundary (`0.11.0`), `get_marks` mark-index speedup (**9.05 ms -> 1.6 µs** at the end of a 100k-char run, `#1571`), and chunked Wasm list insertions eliminating JS stack-overflow crashes ([Dec '26](https://automerge.org/blog/2026-december/?ref=arabroot.io); [Sep '26](https://automerge.org/blog/2026-september/)). | Production core; `automerge 0.11.0+` seals Hexane types out of the public API so storage changes no longer break downstream Rust crates ([Aug '26](https://automerge.org/blog/2026-august/)). |
| **Automerge Repo `3.0` GA** | Rebuilt on **Subduction / Sedimentree** (old scheduler removed; per-document state; `Repo.query()` observable; `DocHandle.hasHeads`; 32-byte doc IDs with 16-byte URL compatibility; parallel single-read loading; loose commits compacted later; explicit write-failure reporting instead of silent retries; [Nov '26](https://automerge.org/blog/2026-november/)). | `KeyhiveBackend` wraps a Subduction backend (`handle.keyhive()`), deprecating standalone `automerge-repo-keyhive`. |
| **Keyhive (Dec 2026 Hardening)** | **Padmé padding** (`#339`, ~12% average overhead, mitigating compression-oracle attacks), **secret memory zeroization** (`#312`), **scoped public-document groups** (replacing the old single global public key), **Keyline** authority-graph speedups (first query after insert **24.6 ms -> 73 µs**; single-cert ingestion **25 s -> 5.8 ms**), written threat model/glossary, BeeKEM concurrent TreeKEM fixes, and a **post-quantum Keyhive** design note ([Dec '26](https://automerge.org/blog/2026-december/?ref=arabroot.io)). | **Alpha — use at your own risk** until the planned 2027 red-team audit completes and APIs stabilize. |
| **Subduction, `samod` & Transports** | **`subduction_hyper`** crate embeds Subduction WebSockets directly inside any `hyper`/`axum` Rust server (no second listener); upstream-only subscription propagation (`#298`) stops relay fan-out storms; **`iroh v1.0` transport** for desktop/mobile P2P (browser Iroh still limited); **Cloudflare Durable Objects** community ports; **`samod v0.15.0`** binds transports to authenticated peer IDs ([Jul '26](https://automerge.org/blog/2026-july/); [Sep '26](https://automerge.org/blog/2026-september/)). | `redb` sync-server storage backend fixes ext4 inode exhaustion and block padding from loose-file stores. |

## 2. Ecosystem Signal: Braid (Automerge-Native Multi-Agent Issue Tracker) & Byzantine Eventual Consistency

- **Braid (Issue Tracking for LLM Agents)**: Stores a project's issues inside a single Automerge document ("skein") across Rust and JS stacks with its own sync server so parallel agents across machines, branches, and git worktrees can create, edit, and close issues offline without merge conflicts ([Jul '26](https://automerge.org/blog/2026-july/)).
- **Byzantine Eventual Consistency (Martin Kleppmann, SRDS 2026 Keynote, Sep 24, 2026)**: Uses Automerge's hash-graph change history + signed authorship + author masking to converge safely even when malicious or revoked participants inject bad updates ([Sep '26](https://automerge.org/blog/2026-september/)).

## 3. Concrete Relevance to `id`, `Super`, `Fleet`, and Cloudflare/Nix

1. **Embed `subduction_hyper` directly into `pkgs/id` / `Fleet` Axum servers**: Instead of running a standalone sync daemon, mount Subduction WebSockets via `subduction_hyper`'s Axum extractor alongside `iroh v1.0` P2P sync for desktop/Android peers and evaluate the Cloudflare Durable Objects path for edge relays.
2. **Adopt Automerge `3.6` rolling signed histories + author masking before enabling Keyhive E2EE**: Signed provenance (`attested: true`) + author masking delivers tamper-evident multi-device/agent history immediately, while deferring production Keyhive E2EE until its 2027 red-team audit completes.
3. **Evaluate Braid's single-document "skein" CRDT pattern for `Super` / multi-agent coordination**: Using an Automerge/Subduction document (backed by `redb`) for concurrent agent task/claim state is a strong local-first complement to Google Sheets coordination ledgers when offline or multi-worktree execution matters.

## References

1. [Automerge Blog — *This Month in Automerge: December '26* (`Automerge Repo 3.0` GA, `Automerge 3.6` Signing & Masked Views, Keyhive Padmé/Zeroization/Keyline/PQ Plan, Dec 9, 2026)](https://automerge.org/blog/2026-december/?ref=arabroot.io)
2. [Automerge Blog — *This Month in Automerge: November '26* (`automerge-repo 3.0` Subduction/Sedimentree Architecture, BeeKEM/Keyline, Nov 2026)](https://automerge.org/blog/2026-november/)
3. [Automerge Blog — *This Month in Automerge: September '26* (`samod v0.15.0`, `subduction_hyper` Axum Extractor, Upstream-Only Subscriptions `#298`, `get_marks` Speedup `#1571`, SRDS 2026 Keynote)](https://automerge.org/blog/2026-september/)
4. [Automerge Blog — *This Month in Automerge: August '26* (`automerge 0.11.0` Sealed Hexane API, Memory Profiling Harness, ARK API Guide)](https://automerge.org/blog/2026-august/)
5. [Automerge Blog — *This Month in Automerge: July '26* (`iroh v1.0` Subduction Transport, Cloudflare Durable Objects, `redb` Sync Server Storage, Braid LLM-Agent Issue Tracker)](https://automerge.org/blog/2026-july/)
