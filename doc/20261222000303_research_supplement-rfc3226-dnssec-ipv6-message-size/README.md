# Research Supplement: IETF RFC 3226 -- DNSSEC and IPv6 A6 Aware Server/Resolver Message Size Requirements

- **Primary source**: O. Gudmundsson, "DNSSEC and IPv6 A6 aware server/resolver message size requirements", IETF RFC 3226 (Proposed Standard, updated by RFC 6891), December 2001.
- **Canonical URL**: `https://www.rfc-editor.org/rfc/rfc3226`
- **Track / Batch**: Track E (`E682-E684`) / `21513-b514`
- **Refs**: `Refs #21513`, `Refs #18437`, `Refs #20785`

## 1. Motivation: Outgrowing the 512-Byte Classic UDP Limit

Original DNS (RFC 1035) capped standard UDP message payloads at **512 octets**. When DNSSEC signatures (`RRSIG`/`SIG`, `DNSKEY`/`KEY`, `NSEC`) and IPv6 address records were added to responses, typical signed referrals and answers routinely exceeded 512 bytes, triggering excessive `TC` (truncation) bit responses and TCP retries unless endpoints advertised larger UDP receive buffers via EDNS0 (RFC 2671, later RFC 6891).

RFC 3226 codified the mandatory minimum message-size capabilities required for any DNSSEC-aware or IPv6-A6-aware authoritative server and recursive resolver.

## 2. Core Normative Requirements

1. **Mandatory EDNS0 support**: DNSSEC-aware servers and resolvers MUST implement EDNS0 (`OPT` pseudo-RR) to negotiate UDP payload sizes larger than 512 bytes.
2. **Minimum UDP payload size floor (`1220` bytes)**:
   - DNSSEC-aware servers and resolvers MUST be able to handle UDP DNS messages of at least **1220 octets** (chosen to fit safely inside IPv6's minimum link MTU of **1280 octets** after subtracting the 40-byte IPv6 header, 8-byte UDP header, and headroom for IPv6 extension headers).
   - Implementations SHOULD support UDP payloads up to **4000 octets** when configured and supported by the path.
3. **Mandatory TCP fallback**: Both servers and resolvers MUST support DNS over TCP (RFC 1035 / RFC 5966 / RFC 7766) for any response that exceeds the negotiated EDNS0 UDP buffer size and arrives with the `TC` bit set.
4. **TCP message size**: Implementations MUST support TCP DNS messages up to the full 16-bit TCP DNS length prefix (or at least the full size of signed zone responses).

## 3. Historical Evolution (DNS Flag Day 2020 & Modern Defaults)

- **A6 deprecation**: While RFC 3226 originally co-targeted IPv6 `A6` record chains alongside DNSSEC, `A6` was subsequently moved to Historic (RFC 6563) in favor of `AAAA` (RFC 3596), leaving DNSSEC as the enduring driver of RFC 3226's sizing rules.
- **1232-byte modern consensus**: Operational experience showed that advertising 4096-byte EDNS0 buffers caused IP fragmentation drops on middleboxes and enabled DNS amplification abuse. **DNS Flag Day 2020** converged on **1232 bytes** (1280 IPv6 minimum MTU minus 40-byte IPv6 header minus 8-byte UDP header) -- directly echoing RFC 3226's 1220-byte IPv6-safe fragmentation avoidance rationale.
