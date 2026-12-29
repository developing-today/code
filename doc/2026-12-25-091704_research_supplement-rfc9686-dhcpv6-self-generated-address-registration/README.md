# Research Supplement: IETF RFC 9686 - Registering Self-Generated IPv6 Addresses Using DHCPv6

- **Batch / Track / Cells**: `21513-b672` | Track E | `E889-E891`
- **Primary Source**: [IETF RFC 9686](https://www.rfc-editor.org/info/rfc9686/) (Proposed Standard, December 2024, DOI `10.17487/RFC9686`)
- **Authors / WG**: W. Kumari, S. Krishnan, R. Asati, L. Colitti, J. Linkova, S. Jiang; Dynamic Host Configuration (DHC) Working Group, Internet Area
- **Related Specifications**: RFC 8415 (DHCPv6), RFC 4862 (SLAAC), RFC 6939 (Client Link-Layer Address Option), RFC 6620 (FCFS SAVI), RFC 7844 (DHCP Anonymity Profiles)
- **Tracking**: Refs #21513, Refs #18437, Refs #20785

## 1. Operational Problem and Discovery Signaling

Enterprise troubleshooting and security forensics routinely map IP addresses to client identifiers and MAC addresses via DHCP lease logs. In IPv6 networks using Stateless Address Autoconfiguration (SLAAC, RFC 4862) or static global/ULA addressing, DHCPv6 servers have no visibility into self-generated addresses. IETF RFC 9686 closes this parity gap by allowing a DHCPv6 client to inform the DHCPv6 infrastructure of its valid global-scope self-generated or statically configured IPv6 addresses (including ULAs per RFC 4193).

To prevent unsolicited multicast noise on networks without server support, discovery is strictly opt-in via IANA-allocated DHCPv6 Option 148 (`OPTION_ADDR_REG_ENABLE`, `option-len: 0`, Client ORO: Yes, Singleton: Yes):

- Clients include `OPTION_ADDR_REG_ENABLE` in Option Request Options (OROs) inside `Information-Request`, `Solicit`, `Request`, `Renew`, or `Rebind` messages.
- Supporting servers echo `OPTION_ADDR_REG_ENABLE` in `Advertise` and `Reply` messages.
- Clients MUST discover support independently per interface on every link attachment and MUST NOT transmit registration messages unless support is confirmed (and SHOULD NOT send them unless an RA with `M=1` or `O=1` was received).

## 2. Wire Messages and Fate-Sharing Rules

RFC 9686 allocates two DHCPv6 message types:

| Message Type      | Value | Direction                                      | Required Options and Constraints                                                                                                                                    |
| ----------------- | ----- | ---------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `ADDR-REG-INFORM` | `36`  | Client -> `ff02::1:2`                          | MUST include `Client Identifier` and exactly one `IA Address` option; MUST NOT include `Server Identifier` or `Option Request`; MAY include Client FQDN (RFC 4704). |
| `ADDR-REG-REPLY`  | `37`  | Server -> Registered Addr (or via Relay-reply) | Echoes `transaction-id` and identical `IA Address` option; confirms receipt only (does NOT grant address validity or alter forwarding/security state).              |

Key protocol invariants:

- **Source-Address Fate Sharing**: Unlike standard DHCPv6 messages sourced from link-local addresses, `ADDR-REG-INFORM` MUST be sent with the IPv6 source address equal to the address being registered, on the interface holding that address. This binds registration to Layer 2 anti-spoofing and FCFS SAVI (RFC 6620).
- **Separate Messages**: One `ADDR-REG-INFORM` per address; MUST NOT be sent for addresses assigned by DHCPv6 itself.
- **Server Validation**: Servers MUST discard messages missing `Client Identifier`, containing `Server Identifier` or `Option Request`, or where the `IA Address` does not match the packet source (or innermost Relay-forward `peer-address`). Servers SHOULD verify link appropriateness or DHCPv6-PD delegation, log DUID + RFC 6939 link-layer address, record/update the binding lifetime, mark the address unavailable for future `Advertise` leases, and reply with `ADDR-REG-REPLY`.

## 3. Retransmission, Refresh Algorithm, and De-Registration

- **Retransmission**: Follows RFC 8415 Section 15 with defaults `IRT = 1 sec`, `MRC = 3`, keeping `transaction-id` constant while updating current lifetimes on retransmit, stopping on valid `ADDR-REG-REPLY`.
- **SLAAC Refresh (`AddrRegRefreshInterval`)**: Set to `80%` of Valid Lifetime multiplied by `AddrRegDesyncMultiplier` (uniform random in `[0.9, 1.1]`, chosen once at registration start so addresses from the same prefix coalesce). Because `0.8 * 1.1 = 0.88`, refreshes occur no later than `88%` of expiry. If an RA PIO changes Valid Lifetime by more than `1%`, the client schedules `min(now + AddrRegRefreshInterval, NextAddrRegRefreshTime)`.
- **Static Addresses**: Refreshed every `StaticAddrRegRefreshInterval` (default `4 hours`, configurable).
- **Coalescing and Explicit Expiry**: Refreshes within `AddrRegRefreshCoalesce` (suggested default `60 seconds`) may be batched; each refresh uses a fresh `transaction-id`. Clients MAY de-register early by sending `ADDR-REG-INFORM` with `preferred-lifetime = 0` and `valid-lifetime = 0`.

## 4. Security and Privacy Boundaries

RFC 9686 is explicitly an informational, best-effort observability mechanism for troubleshooting and forensics:

- **Not an AuthN/AuthZ Control**: Compromised hosts can omit `ADDR-REG-INFORM`, and packets may be dropped; servers MUST NOT use `ADDR-REG-INFORM` for access control.
- **DoS and Spoofing**: Rate limiting and FCFS SAVI (RFC 6620) mitigate spoofed DUID/address flooding.
- **Privacy**: On links without MLD snooping or Layer 2 isolation, on-link observers can correlate DUIDs across temporary addresses (see RFC 7844 mitigations). Clients SHOULD enable registration by default while allowing administrators to disable it.

### Relevance to `developing-today/code`

- Provides a clean, standards-based observability pattern for IPv6 fleet/network telemetry collectors: opt-in capability signaling (Option 148), source-address fate sharing, jittered 80% lifetime refresh with 1% skew tolerance, and strict separation between telemetry logging and authorization state.
