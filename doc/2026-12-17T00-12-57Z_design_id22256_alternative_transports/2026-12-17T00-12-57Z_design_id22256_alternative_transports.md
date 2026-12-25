# Alternative transports beyond iroh: an evaluation (IDEA-0189, #22256)

## Intent

`pkgs/id/TODO.md` lists nym, Veilid, Tor, Mycelium, Yggdrasil, tinc and headscale/tailscale as possible extra or replacement transports, with ZeroTier doubted on licensing. Issue #22256 asks for that evaluation. This record answers it and names the follow-up work, so the list can leave the idle-planning backlog.

The judging frame is the transport adapter contract from the multi-transport reach programme ([head design #13929](../2026-11-24T01-04-53Z_design_multi-transport-reach/2026-11-24T01-04-53Z_design_multi-transport-reach.md)): an adapter declares its addressing, its delivery and ordering semantics, how it binds to an ID identity, which capability level it may carry, and how it is metered. The id workspace is licensed `MIT OR Apache-2.0`, so an embedded dependency must be compatible with shipping under that.

## The answer first

The seven candidates split into two kinds, and only one kind needs an adapter.

1. **IP overlays (Yggdrasil, Mycelium, tinc, Tailscale/Headscale).** Each gives the host an ordinary IP address on a private or overlay network. iroh already runs over any IP path, so a node on one of these networks is reachable over it with no new adapter. The work is deployment documentation plus one check that id never filters out the address ranges these networks use. None needs to be embedded in id.
2. **Anonymity and routing networks (Tor, Veilid, Nym).** These are not IP networks. They hide the peer's IP, address peers by key or onion name, and change latency by an order of magnitude or more. Each needs a real adapter under #13929 that declares weaker delivery and latency guarantees. Tor through Arti is the first one worth building; Veilid is a research spike; Nym fits only asynchronous messages.
3. **ZeroTier** stays out, as the TODO already suspected, because its licence is not one the workspace can ship or recommend as a dependency.

## Evaluation

| Candidate           | What it is                                                            | Language and licence                                                              | Kind              | Verdict                                                                    |
| ------------------- | --------------------------------------------------------------------- | --------------------------------------------------------------------------------- | ----------------- | -------------------------------------------------------------------------- |
| Tor (Arti)          | Onion routing; Arti is the Tor Project's Rust implementation          | Rust; MIT or Apache-2.0 (not re-checked)                                          | Anonymity network | First adapter: onion-service reach for a node that must not reveal its IP  |
| Veilid              | Private P2P framework from the Cult of the Dead Cow, released 2023-08 | Rust; MPL-2.0                                                                     | Routing network   | Research spike: embeddable and WASM-capable, but a second DHT and identity |
| Nym                 | Mixnet with cover traffic                                             | Rust; binaries GPL-3.0-only, libraries Apache-2.0 or MIT per Nym's licensing page | Anonymity network | Async only (mail-like delivery); not for interactive sync                  |
| Yggdrasil           | Encrypted IPv6 overlay with its own routing                           | Go; LGPLv3 with an exception                                                      | IP overlay        | Run beside id; no adapter                                                  |
| Mycelium            | Encrypted IPv6 overlay (addresses in `400::/7`)                       | Rust; Apache-2.0                                                                  | IP overlay        | Run beside id; no adapter                                                  |
| tinc                | Mesh VPN daemon                                                       | C; GPL-2.0-or-later                                                               | IP overlay        | Run beside id; no adapter                                                  |
| Tailscale/Headscale | WireGuard mesh with a coordination server; Headscale self-hosts it    | Go; BSD-3-Clause                                                                  | IP overlay        | Run beside id; no adapter. Already how the fleet laptop is reached         |
| ZeroTier            | Virtual Ethernet overlay                                              | Not checked again here; the TODO's licensing doubt stands                         | IP overlay        | Excluded                                                                   |

### Why the IP overlays need no adapter

An iroh endpoint advertises the direct addresses of its interfaces and tries them before falling back to a relay. When two nodes share a Yggdrasil, Mycelium, tinc or Tailscale network, each has an address on that network, so iroh's direct path runs over the overlay and the overlay's own encryption sits underneath iroh's QUIC encryption. Identity still binds to the iroh node key, so nothing in the ID identity model changes.

What can go wrong is address filtering. These networks use ranges that a "public addresses only" filter would drop: Yggdrasil uses `200::/7`, Mycelium uses `400::/7`, Tailscale uses `100.64.0.0/10` and `fd7a:115c:a1e0::/48`, and tinc uses whatever private range its operator picks. A search of the id crates on 2026-12-17 found range checks only on id's own listeners (loopback checks in `id serve`), none on the peer addresses iroh dials. A regression test should keep it that way (slice 2 below).

### Why Tor comes first among the adapters

- Arti is the Tor Project's own Rust implementation and is under active release (Arti 2.6.0 shipped 2026-09-01), so it embeds without a second runtime or a C dependency.
- Tor's onion services give exactly the property the overlays cannot: a node reachable by a name derived from its key, without revealing its IP. That is the "reach a node that must stay hidden" case in the head design's overlay level.
- The adapter must declare stream-only delivery, latency in the hundreds of milliseconds to seconds, and that the onion name binds to a key separate from the iroh node key. The binding needs a signed statement from the ID identity naming the onion address, never trust in the onion name alone.
- Onion-service client and server support in Arti must be confirmed against the release in use before slice 3 starts. The 2.6.0 release notes do not discuss it.

### Why Veilid is a spike, not a build

Veilid is Rust, MPL-2.0 (file-level copyleft, compatible with linking into an `MIT OR Apache-2.0` workspace), runs on desktop, mobile and in the browser through WASM, and hides peer IPs by design. It also brings its own DHT, its own key-based node identity and its own storage model. Adopting it as a carrier means deciding which of those id uses and which it ignores, so the first step is a time-boxed spike that carries one signed journal frame between two id nodes over Veilid's app-message path and records latency, size limits and what identity binding would need.

### Why Nym is async only

A mixnet trades latency for unlinkability: messages are delayed and mixed with cover traffic. That suits the head design's mail-like level (a signed envelope delivered eventually) and does not suit interactive sync or presence. Nym's binaries are GPL-3.0-only, so id would use its Apache-2.0 or MIT library crates or talk to a separately run Nym client, never ship the binaries inside the id workspace.

## Plan

1. **This record** answers #22256 and moves IDEA-0189 to landed in the inventory.
2. **Overlay reachability test.** A unit test wherever id stores or relays a peer's addresses, asserting that addresses in `200::/7`, `400::/7`, `100.64.0.0/10` and `fd7a:115c:a1e0::/48` are kept. A short operator note in the book says that running id on one of these networks needs no id configuration.
3. **Tor adapter (Arti onion service)** under the #13929 contract, behind a feature flag, with the identity-binding statement described above.
4. **Veilid spike**, time-boxed, reported as an update to this record.
5. **Nym** waits until the mail-like delivery level exists, then reuses its envelope.

## Verified when

- Slice 2's test passes and fails if any of the four ranges is filtered out.
- Slice 3 connects two id nodes over an onion service with neither node's IP in the other's peer record, and refuses a connection whose onion address lacks a valid identity statement.
- The Veilid spike's update records measured round-trip latency and payload limits for one journal frame.

## Sources

Checked 2026-12-16 and 2026-12-17 unless marked otherwise.

- Multi-transport reach head design: `doc/2026-11-24T01-04-53Z_design_multi-transport-reach/`
- Transport audit: `pkgs/id/book/research/research-transports.md` (lists Tor and Veilid as not in code)
- Arti 2.6.0 release announcement on the Tor Project blog
- Veilid: project announcement and licence (MPL-2.0)
- Nym: the project's licensing page (binaries GPL-3.0-only, libraries Apache-2.0 or MIT) and the `nym-sdk` crate on docs.rs
- Mycelium and Yggdrasil: their repositories' licence files and READMEs
- tinc, Tailscale and Headscale licences: from prior knowledge, not checked again here
