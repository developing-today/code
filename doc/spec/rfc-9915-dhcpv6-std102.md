# RFC 9915 (STD 102): Dynamic Host Configuration Protocol for IPv6 (DHCPv6)

- **Status:** Internet Standard (STD 102, January 2026)
- **Category:** Standards Track (IETF DHC Working Group)
- **Authors:** T. Mrugalski, B. Volz, M. Richardson, S. Jiang, T. Winters
- **DOI:** `10.17487/RFC9915`
- **Canonical URL:** https://www.rfc-editor.org/info/rfc9915/
- **Obsoletes:** RFC 8415 (which unified and obsoleted RFC 3315, RFC 3633, RFC 3736, and related extensions)
- **Tracking:** Refs #21513, Refs #18437, Refs #20785

## 1. Purpose and Scope

RFC 9915 elevates the unified Dynamic Host Configuration Protocol for IPv6 (DHCPv6) specification to full **Internet Standard (STD 102)**, obsoleting RFC 8415. DHCPv6 provides managed stateful and stateless configuration for IPv6 hosts and customer-edge routers -- including non-temporary IPv6 address assignment (`IA_NA`), IPv6 Prefix Delegation (`IA_PD`), and network configuration options (DNS, NTP, vendor/user classes, and extensible option codes) -- complementary to SLAAC (RFC 4862 / RFC 8981).

## 2. Key Changes from RFC 8415 to RFC 9915 (STD 102)

1. **Obsoletes Temporary Address Assignment (`IA_TA`):** Removes assignment of temporary IPv6 addresses via the `OPTION_IA_TA` mechanism, which saw minimal deployment. Clients requiring short-lived managed addresses allocate via `IA_NA` and release them normally (or use SLAAC privacy extensions per RFC 8981).
2. **Obsoletes Server Unicast Capability:** Removes `OPTION_UNICAST` (Server Unicast option) and the `UseMulticast` status code; clients communicate with servers via the standard multicast/relay paths rather than direct unicast negotiated through `OPTION_UNICAST`.
3. **Clarifies UDP Port Usage (Section 7.2):** Clients listen on **UDP port 546**; servers and relay agents listen on **UDP port 547**. Messages MUST be sent to those designated destination ports, while senders (clients, servers, and relay agents) MAY transmit from any permitted UDP source port.
4. **Incorporates Verified Errata & Preserves Section Numbering:** Applies verified RFC 8415 errata (including Erratum 6183; Errata 6159 and 6269 became moot upon obsoleting `IA_TA` and `OPTION_UNICAST`), removes legacy IPv6 background prose from Section 3 while retaining Section 3 as a numbering placeholder to preserve cross-document section references, and aligns DHCPv6-PD release behavior with RFC 9096 (`WPD-9`: clients MUST NOT release a delegated prefix while delegated address space remains outstanding).

## 3. Core Protocol Architecture and Wire Mechanics

- **Transport & Addressing (Section 7):**
  - UDP destination ports: `546` (clients), `547` (servers and relay agents).
  - Well-known IPv6 multicast addresses: `All_DHCP_Relay_Agents_and_Servers` (`ff02::1:2`, link-scoped) and `All_DHCP_Servers` (`ff05::1:3`, site-scoped).
- **Message Exchanges (Sections 5 & 18):**
  - _4-Message Stateful Exchange:_ `Solicit` -> `Advertise` -> `Request` -> `Reply` (for `IA_NA` / `IA_PD` leases).
  - _2-Message Exchanges:_ `Solicit` (with `OPTION_RAPID_COMMIT`) -> `Reply`; `Information-request` -> `Reply` (stateless DHCPv6); `Renew`, `Rebind`, `Confirm`, `Release`, `Decline` -> `Reply`.
  - _Server-Initiated:_ `Reconfigure` (authenticated via Reconfiguration Key Authentication Protocol, RKAP, Section 20.4).
  - _Relay Encapsulation:_ `Relay-forward` / `Relay-reply` carrying `OPTION_RELAY_MSG` and `OPTION_INTERFACE_ID` (supporting multi-hop relays and Lightweight DHCPv6 Relay Agents per RFC 6221).
- **Identity & Extensibility (Sections 11, 18.1, 21):**
  - **DUID Types:** `DUID-LLT` (link-layer + time), `DUID-EN` (enterprise number), `DUID-LL` (link-layer), and `DUID-UUID`. Each client and server has exactly one DUID.
  - **Single-Transaction Multi-IA Model (Section 18.1):** Clients SHOULD request all required IA options (`IA_NA`, `IA_PD`) in a single transaction (per RFC 7550).
  - **Unknown Option Tolerance:** Clients, relay agents, and servers MUST NOT discard messages containing unknown options (or vendor options with unknown enterprise numbers); they MUST ignore unrecognized options to preserve forward extensibility.
  - **Timers & Retransmission:** `T1`/`T2` renewal/rebind timers (Section 14.2), `OPTION_INFORMATION_REFRESH_TIME` (32), `OPTION_SOL_MAX_RT` (82), and `OPTION_INF_MAX_RT` (83).

## 4. Security Considerations (Sections 20 & 22)

- DHCPv6 lacks built-in end-to-end encryption between clients and servers, leaving exchanges exposed to hijacking, tampering, and eavesdropping unless protected by link-layer security, IPsec (between relays and servers, Section 20.1), or deployment trust boundaries.
- Delayed authentication (RFC 3315) remains obsoleted; `OPTION_AUTH` supports RKAP (Section 20.4) to authenticate `Reconfigure` messages with replay detection (Section 20.3).
- Management of DHCPv6 servers and relays is out of scope of STD 102 and covered by YANG models in RFC 9243; IPv4 provisioning over IPv6-only networks uses DHCP 4o6 (RFC 7341).

## 5. Implementation Checklist for `developing-today/code`

1. Remove or reject `IA_TA` and `OPTION_UNICAST` / `UseMulticast` code paths in STD 102-conformant DHCPv6 client/server implementations while tolerating unknown options without dropping packets.
2. Enforce UDP destination ports `546` (client) and `547` (server/relay) while allowing arbitrary valid UDP source ports per Section 7.2.
3. Combine `IA_NA` and `IA_PD` requests in a single transaction, enforce `T1`/`T2` client fallback rules (Section 14.2), and block `Release` on `IA_PD` prefixes while sub-delegations remain active.
4. Authenticate `Reconfigure` messages with RKAP replay protection and use IPsec or trusted transport between relay agents and servers.
