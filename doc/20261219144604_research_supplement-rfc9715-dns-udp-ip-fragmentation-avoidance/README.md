# Research Supplement: RFC 9715 -- IP Fragmentation Avoidance in DNS over UDP

- **Batch**: `21513-b399` (Track E, cells `E529-E531`)
- **Primary Source**: K. Fujiwara and P. Vixie, "IP Fragmentation Avoidance in DNS over UDP," RFC 9715, Informational, January 2025: <https://www.rfc-editor.org/info/rfc9715/>

## 1. Responder Recommendations (R1-R4)

Targeting globally routable Internet nodes, RFC 9715 details operational techniques to avoid IPv4/IPv6 fragmentation in DNS over UDP:

- **No IPv6 Fragmentation & DF Hygiene (R1, R2)**: UDP responders should avoid IPv6 fragmentation (RFC 8200) and prevent IPv4 UDP fragmentation where safe (BSD-like systems can set the IP `DF` flag; Linux uses `IP_MTU_DISCOVER`, though RFC 9715 cautions that enabling IPv4 Path MTU Discovery for UDP in current Linux kernels is considered harmful).
- **1400-Octet Payload Ceiling (R3, R4)**: Responders should size UDP replies to the minimum of the requestor's EDNS(0) UDP payload size (RFC 6891), interface MTU, operator-known network MTU, and the RECOMMENDED maximum DNS/UDP payload size of **1400 octets**. If an immediate MTU error occurs, responders may rebuild a smaller packet or set the `TC` (Truncated) bit to trigger TCP retry.

## 2. Requestor and Operator Recommendations (R5-R10)

- **Requestors (R5-R7)**: Cap advertised EDNS(0) UDP payload size at `<= 1400` octets (bounded by interface/network MTU), drop fragmented DNS/UDP responses without IP reassembly (at the firewall layer) to mitigate off-path cache poisoning, and fall back to alternative transports (such as TCP) when UDP responses are dropped.
- **Zone Operators (R8-R10)**: Keep DNS responses small by minimizing NS and A/AAAA RRset counts and enabling `minimal-responses` on authoritative servers.

## 3. Verification Notes

This supplement is documentation-only (`compiled_by_producer: false`). Landing verification should confirm clean `git am --3way` application, ASCII hygiene, and that the RFC 9715 URL resolves.
