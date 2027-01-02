# ID LAN discovery: endpoint lookup first

Decision for the local-network slice of
[#27645](https://github.com/developing-today/code/issues/27645). This assesses
the current path and records criteria for revisiting it. It does not define
a new record format or advertise a service.

## What ships

On the mDNS-enabled path, `pkgs/id/crates/id-cli/src/commands/serve/discovery_wiring.rs`
(`attach_mdns_lookup_with_pump` and `attach_mdns_lookup`) attaches Iroh's
`MdnsAddressLookup` to the constructed `Endpoint` via
`endpoint.address_lookup().add(mdns)` and, when gossip is enabled, spawns a
bounded pre-subscribed event pump feeding discovered LAN peers into gossip
(`spawn_mdns_gossip_bridge`). `pkgs/id/crates/id-cli/src/commands/serve.rs`
calls `discovery_wiring::attach_mdns_lookup_with_pump`, while
`pkgs/id/crates/id-cli/src/commands/peers.rs` installs
`MdnsAddressLookup::builder()` on the endpoint builder for remote peer
queries and uses `discovery_wiring::attach_mdns_lookup` plus
`spawn_mdns_gossip_bridge` for direct gossip discovery. The CLI exposes
`--no-mdns`, with parser coverage for serve and peers. This is local address
lookup for peers. It is not a general listing of ID worlds or HTTP services;
the ID directory and world preflight have separate meanings. An advertised
address is a connection hint, not proof of a world identity or permission
to join. Keep endpoint authentication and world admission at their existing
checks.

## Decision

- **Keep Iroh mDNS for the current peer lookup.** The repository's
  [DNS-SD supplement](../../20261217165013_research_supplement-rfc6763-dns-based-service-discovery/README.md)
  is a reference for a possible service browser, not a reason to implement
  a duplicate peer resolver. For a service browser, use the full instance
  name as a discovery handle; never use a display name, cached address
  or TXT record as an ID credential.
- **Defer a separate SRV client.** The
  [SRV supplement](../../20261217175314_research_supplement-rfc2782-dns-srv-rr/README.md)
  describes location and selection of interchangeable service targets.
  Endpoint identity is not interchangeable just because several targets
  share an SRV owner. Revisit SRV only when a named service actually needs
  alternate addresses or target selection outside the current Iroh path.
  At that point test priority ordering, weighting only at equal priority,
  and a sole root target meaning no service, without fallback that
  contradicts that record.

Reopen the local implementation decision only for a concrete caller that must
browse before it knows a peer ID. A useful acceptance test would put two
same-display-name instances on an isolated link, change one address/port,
then show that only the matching authenticated endpoint is selected. Verify
that disabling mDNS stops that discovery path without altering explicitly
configured transports. Do not put private world names, join material or
account metadata into LAN advertisements by default. This is a proposed test,
not a claim of a live LAN run.

## Automation & Schedule Registry

Scheduled workflows covering this area are indexed in the [Fleet Schedule Registry](../../fleet-schedule-registry.md):

- [`id-check.yml`](../../../.github/workflows/id-check.yml) (`41 8 * * *` daily at 08:41 UTC and `workflow_dispatch`): Runs scheduled `id` package verification and repository checks.
- [`nix-ci.yml`](../../../.github/workflows/nix-ci.yml) (`17 8 * * *` daily at 08:17 UTC and `workflow_dispatch`): Runs scheduled Nix flake builds and cross-package checks.

## Living Roc Host ABI Cross-Reference

LAN-discovered `id` worlds and participant sessions under `pkgs/id/` run over host platforms implementing the living Roc host ABI contracts audited at `7a602c45761f`:

- **World sandbox (`roc-world`):** [`pkgs/id/examples/roc-world/ABI.md`](../../../pkgs/id/examples/roc-world/ABI.md) (16 `plaza_*` Wasm exports + linear `memory`; `plaza_abi_version() -> 1`, `plaza_compiler_dialect_version() -> 1` for `roc-v1`, `plaza_state_codec_version() -> 1` for `utf8-text-v1`; 8 `roc_*` callbacks in `platform.roc`), matching [`pkgs/id/crates/id-worlds/src/sandbox.rs`](../../../pkgs/id/crates/id-worlds/src/sandbox.rs).
- **Browser Wasm (`roc-web-wasm`):** [`pkgs/id/examples/roc-web-wasm/ABI.md`](../../../pkgs/id/examples/roc-web-wasm/ABI.md) (14 `web_*` Wasm exports + linear `memory`; `web_abi_version() -> 1`; 8 `roc_*` callbacks in `platform.roc`).
- **Stdio host (`roc-stdio`):** [`pkgs/id/examples/roc-stdio/platform.roc`](../../../pkgs/id/examples/roc-stdio/platform.roc) (3 `roc_*` callbacks: `roc_init`, `roc_update`, `roc_view`).
