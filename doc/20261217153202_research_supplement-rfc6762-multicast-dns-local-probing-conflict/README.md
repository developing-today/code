# RFC 6762: Multicast DNS (mDNS) -- Link-Local Resolution, Probing, and Conflict Resolution

- **Story / Refs**: `developing-today/code#21513`, `Refs #18437`, `Refs #20785`
- **Track / Cells**: Track E (`E403`-`E405`)
- **Primary Source**:
  - S. Cheshire & M. Krochmal, _Multicast DNS_, IETF Standards Track, RFC 6762 (February 2013): https://www.rfc-editor.org/info/rfc6762/

## 1. Transport, Addressing, and `.local.` Domain Reservation

RFC 6762 defines **Multicast DNS (mDNS)** for zero-configuration name resolution on a single local link without a conventional unicast DNS server:

- **Port & Multicast Groups**: All mDNS traffic uses **UDP port 5353** addressed to link-local multicast **`224.0.0.251`** (IPv4) or **`FF02::FB`** (IPv6). Routers MUST NOT forward these link-local multicast groups across subnets.
- **Reserved `.local.` TLD (Section 3 & 22.1)**: Any DNS query for a name ending in `.local.` is sent to the mDNS multicast address rather than a unicast recursive resolver. RFC 6762 also maps IPv4 link-local reverse lookups (`254.169.in-addr.arpa.`) and IPv6 link-local reverse lookups (`8.e.f.ip6.arpa.`, `9.e.f.ip6.arpa.`, `a.e.f.ip6.arpa.`, `b.e.f.ip6.arpa.`) to mDNS.
- **QU (Unicast-Response) bit**: Clients can set the top bit of the `QCLASS` field in a multicast query to request a unicast reply (useful during wake-up or initial discovery without flooding the link).

## 2. Probing, Announcing, and Conflict Resolution (Sections 8 & 9)

Before claiming a unique host or service instance name (e.g., `MyPrinter.local.`), an mDNS responder MUST verify uniqueness on the link:

1. **Probing**: Send three probe queries spaced **250 ms** apart carrying the proposed records in the Authority section.
2. **Simultaneous-probe tiebreaking**: If two hosts probe the same name concurrently, a deterministic lexicographical comparison of the proposed rdata decides the winner; the loser renames itself (e.g., appending ` (2)`) and restarts probing.
3. **Rate brake**: If **15 conflicts** occur within any 10-second window, the responder MUST back off to at least 5 seconds between further probes to prevent multicast storms.
4. **Announcing**: Once probing succeeds without conflict, the responder sends unsolicited multicast announcements (setting the cache-flush bit on unique records) so peers update stale cache entries.

## 3. Source-Address Checks & Security Model (Sections 11 & 21)

- **Link-local source validation (Section 11)**: An mDNS responder MUST silently discard IPv4 packets whose source address is not on the local subnet (and IPv6 packets not from the local link) unless explicitly operating as a configured proxy, preventing off-link amplification and spoofing (historically tracked in CERT/CC VU#550620).
- **Cooperating-host assumption (Section 21)**: RFC 6762 explicitly notes that mDNS assumes cooperating link participants. On untrusted or hostile shared links, a malicious host can answer probes or forge responses to hijack `.local.` names; deployments requiring authentication must layer DNSSEC, IPsec, or unicast DNS / Discovery Proxy (RFC 8766) instead.

## 4. Verification Checklist for Local Discovery Implementations

- Enforce strict link-local source-address filtering and IP TTL / Hop Limit `255` checks on UDP 5353 responders.
- Never route `224.0.0.251` or `FF02::FB` across security-zone boundaries without an explicit allowlisted gateway.
- Implement the 3x250 ms probe sequence, lexicographical tiebreak, and 15-conflict/10 s backoff brake on all mDNS responders.
  - S. Cheshire & M. Krochmal, _Multicast DNS_, IETF Standards Track, RFC 6762 (February 2013): https://www.rfc-editor.org/info/rfc6762/
