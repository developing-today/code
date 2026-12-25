# Research Supplement: RFC 9103 DNS Zone Transfer over TLS (XoT)

- **Batch**: `21513-b390` (Track E, cells `E517-E519`)
- **Primary Source**: S. Tondeur, W. Toorop, S. Dickinson, A. Mankin, "DNS Zone Transfer over TLS," RFC 9103, August 2021 (<https://www.rfc-editor.org/info/rfc9103/>)

## 1. Motivation and Scope

Traditional DNS zone transfers (AXFR in RFC 5936, IXFR in RFC 1995) run over cleartext TCP, exposing complete zone contents (hostnames, internal topology, and update cadence) to passive network observers. RFC 9103 updates RFC 1995 and RFC 5936 to specify **XoT** (AXoT and IXoT) -- transporting zone transfers over TLS to provide channel confidentiality, connection-level authentication, and cleaner interoperability without legacy cleartext TCP quirks.

## 2. Transport, Authorization, and Padding

- **Port Selection (Section 7.3)**: XoT connections SHOULD use TCP port **853** (shared with DNS-over-TLS, RFC 7858) unless primary and secondary mutually agree on an alternate port (or separate ports for AXoT/IXoT).
- **Client Authorization (Section 7.5)**: Servers MUST authorize XoT clients via at least one of:
  1. **Mutual TLS (mTLS)**, or
  2. **IP-based ACL** (per-connection or per-message) combined with a valid **TSIG** or **SIG(0)** signature on the XFR request.
     Unauthorized transfer requests returning `REFUSED` may also include Extended DNS Error (EDE) code `18 - Prohibited`.
- **Padding (Section 7.9.1)**: Padding AXoT responses obfuscates both total zone size and incremental size deltas between SOA updates, limiting traffic-analysis leakage.
- **Authentication Profiles (Section 9.3)**: Distinguishes Opportunistic TLS (fallback allowed), Strict TLS (server-authenticated, no downgrade), and Mutual TLS (bidirectional channel authentication plus confidentiality), complemented by TSIG/SIG(0) for end-to-end data origin authentication across proxies.

## 3. Verification Notes

This supplement is documentation-only (`compiled_by_producer: false`). Landing verification should confirm clean `git am --3way` application, ASCII hygiene, and that the RFC 9103 URL resolves.
