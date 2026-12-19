# ID LAN discovery: endpoint lookup first

Decision for the local-network slice of
[#27645](https://github.com/developing-today/code/issues/27645). This assesses
the current path and records criteria for revisiting it. It does not define
a new record format or advertise a service.

## What ships

The serve and peer endpoint builders in `id-cli/src/commands/{serve,peers}.rs`
install Iroh's `MdnsAddressLookup` on the mDNS-enabled path. The CLI exposes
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
