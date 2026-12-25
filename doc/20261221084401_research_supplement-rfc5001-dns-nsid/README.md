# Research Supplement: IETF RFC 5001 -- DNS Name Server Identifier (NSID) Option

- **Track / Slice**: Track E (E640-E642)
- **Batch**: `21513-b483` (`offset-producer-seat`)
- **Base Commit**: `402ea62c4c2bc38c68dc1f11df9ec82a1bdf89ec`
- **Issue References**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**: R. Austein, _DNS Name Server Identifier (NSID) Option_, IETF RFC 5001, Standards Track, August 2007, DOI `10.17487/RFC5001` ([RFC Editor](https://www.rfc-editor.org/info/rfc5001/)); empirical deployment analysis ([TUM Chair of Network Architectures and Services](https://www.net.in.tum.de/fileadmin/TUM/NET/NET-2021-05-1/NET-2021-05-1_08.pdf))

## 1. Operational Motivation

When authoritative or recursive DNS clusters serve traffic behind shared anycast IP addresses or load balancers, observing the source IP address of a DNS response does not identify which physical or logical server instance answered a query. RFC 5001 defines the **NSID** EDNS(0) option to let a client explicitly request an instance identifier on the same DNS channel used for debugging.

## 2. Wire Format and Protocol Behavior

| Element                           | RFC 5001 Specification                                                                                                                                                                                                                                                                             |
| --------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **EDNS `OPTION-CODE`**            | `3` (allocated by IANA inside the EDNS(0) `OPT` pseudo-RR, RFC 6891 / RFC 2671).                                                                                                                                                                                                                   |
| **Query format (Resolver)**       | Resolver sends an **empty** NSID option (`OPTION-LENGTH = 0`) in the query's `OPT` pseudo-RR. The resolver **MUST NOT** include any NSID payload data in the query message.                                                                                                                        |
| **Response format (Name Server)** | A name server that supports and chooses to answer NSID includes option code `3` in its response `OPT` pseudo-RR with `OPTION-DATA` carrying an opaque byte string identifying that server instance.                                                                                                |
| **Non-transitivity**              | NSID is strictly **hop-by-hop** (Section 2.1 / 3.2): an NSID request is **not** transitive. A recursive resolver receiving an NSID request from a stub client responds with its own identifier (if configured) rather than forwarding the client's NSID request to upstream authoritative servers. |

## 3. Payload Semantics, Presentation Format, and Truncation

1. **Opaque binary data**: The syntax and semantics of `OPTION-DATA` are deliberately left outside the protocol (Section 2.3 / 3.1). Administrators commonly populate hostnames, PoP tags, or opaque tokens, and any resemblance to printable UTF-8/ASCII text is strictly an operator convention.
2. **Binary comparison and hex UI**: User interfaces **MUST** be able to read and write NSID payloads as hexadecimal digit pairs (two hex digits per octet). Implementations **MUST** compare NSID values as raw binary byte strings and **MUST NOT** assume null-termination (Section 2.4).
3. **Truncation risk**: Appending an NSID payload to an `OPT` record increases response size and can trigger UDP message truncation (`TC=1`); RFC 5001 leaves standard DNS truncation rules unchanged, so operators should keep NSID identifiers concise and honor EDNS UDP payload size limits (Section 3.4).

## 4. Takeaways for Anycast Diagnostics and DNS Tooling

For DNS diagnostics and edge-routing observability in `developing-today/code`:

- **Treat NSID as opaque bytes first**: Log both hex and safe printable representations when inspecting `OPT` code `3`, never trusting NSID strings as validated hostnames or null-terminated C strings.
- **Avoid leaking internal topology unnecessarily**: Because NSID is a channel-level debugging signal without confidentiality guarantees (unless paired with TSIG or encrypted transport), operators should gate or scope NSID disclosure per policy.
- **Remember hop-by-hop scope**: Querying a local stub/recursive resolver with `+nsid` identifies that resolver hop, not the upstream authoritative instance.
