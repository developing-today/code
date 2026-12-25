# Research Supplement: RFC 5966 -- DNS Transport over TCP Implementation Requirements

- **Batch / Cell**: `21513-b507` / Track E (`E673-E675`)
- **Primary Reference**: RFC 5966 -- DNS Transport over TCP - Implementation Requirements, R. Bellis, August 2010 (`https://datatracker.ietf.org/doc/html/rfc5966`, updated/obsoleted by RFC 7766)
- **Related Issues**: `Refs #21513`, `Refs #18437`, `Refs #20785`

## 1. Historical Shift: From Optional to Mandatory TCP

RFC 1035 and RFC 1123 left ambiguity over whether DNS servers and stub/recursive resolvers were strictly required to support TCP for ordinary queries (beyond AXFR zone transfers). As DNSSEC signatures, IPv6 glue records, and large TXT/SPF/DKIM responses routinely exceeded the 512-byte classic UDP limit and path MTUs, firewalls and minimal DNS implementations that dropped TCP port 53 broke resolution.

RFC 5966 formally updated RFC 1035 and RFC 1123 to mandate that **all general-purpose DNS implementations (authoritative servers, recursive resolvers, and stub resolvers) MUST support both UDP and TCP transport**.

## 2. Wire Framing and Truncation Fallback

- **2-octet length prefix (RFC 1035 Section 4.2.2)**: Every DNS message sent over TCP is prefixed by a 2-octet unsigned big-endian integer giving the message length in bytes (excluding the 2-byte prefix itself).
- **TC-bit fallback**: When a UDP response cannot fit within the client's advertised UDP payload size (512 bytes, or EDNS0 `OPT` buffer size), the server sets `TC=1` (Truncated) and the client MUST retry the query over TCP.
- **Fragmentation avoidance**: Even when EDNS0 allows >512-byte UDP packets, IP fragmentation over the public Internet is fragile; TCP fallback provides reliable, path-MTU-aware delivery without IPv4/IPv6 fragment drops.

## 3. Connection Reuse and Operational Guidance (Section 4)

- **Connection amortization**: To reduce 3-way handshake latency and server socket/memory pressure, RFC 5966 recommends that clients and servers reuse open TCP connections for multiple sequential queries where practical, while enforcing reasonable idle timeouts to mitigate slowloris/file-descriptor exhaustion attacks.
- **No mandatory pipelining in RFC 5966**: RFC 5966 noted that pipelining and out-of-order TCP responses were not yet universally supported; these were later formally specified and encouraged in **RFC 7766** (which obsoleted RFC 5966 in 2016) alongside `edns-tcp-keepalive` (RFC 7828).

## 4. Practical Takeaways for DNS Implementations

- Always permit TCP/53 alongside UDP/53 on authoritative and recursive endpoints, and implement bounded concurrent TCP connection limits with idle timeouts.
- Never treat a `TC=1` UDP response as a terminal failure; preserve the original query parameters and seamlessly retry over TCP with full 2-octet framing validation.
