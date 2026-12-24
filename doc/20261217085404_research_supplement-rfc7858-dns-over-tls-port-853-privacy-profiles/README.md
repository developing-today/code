# RFC 7858: Specification for DNS over Transport Layer Security (DoT)

- **Batch**: `21513-b291` (`Track E`, cells `E385`-`E387`)
- **References**: `developing-today/code#21513`, `#18437`, `#20785`
- **Primary Sources**:
  - https://www.rfc-editor.org/rfc/rfc7858 (RFC 7858, Z. Hu, L. Zhu, J. Heidemann, A. Mankin, D. Wessels, P. Hoffman, May 2016; updated by RFC 8310)
  - https://www.rfc-editor.org/info/rfc7858/

## 1. Transport Binding and Framing (Section 3)

RFC 7858 specifies encrypting stub-to-recursive DNS exchanges over TLS to protect DNS queries and responses from passive eavesdropping and on-path tampering (RFC 7626):

- **Dedicated Well-Known Port (`domain-s`, TCP/853)**: DNS-over-TLS servers MUST listen on TCP port 853 by default unless client and server have an explicit out-of-band agreement on an alternate port.
- **No Cleartext Mixing**: DNS clients MUST NOT send and DNS servers MUST NOT respond to cleartext DNS messages on any port used for DNS over TLS (including after a failed TLS handshake). Earlier STARTTLS-style upgrade designs over port 53 were rejected to avoid downgrade complexity and middlebox interference.
- **Message Framing (Section 3.3)**: Every DNS request and response carried over the established TLS session MUST be prefixed with the standard RFC 1035 Section 4.2.2 two-octet TCP length field.
- **Connection Lifecycle**: Servers SHOULD initiate shutdown with a TLS `close_notify` alert to shift TCP `TIME-WAIT` state onto clients, and implementations should apply RFC 7766 DNS-over-TCP optimizations (connection reuse, pipelining, and out-of-order response processing).

## 2. Usage and Privacy Profiles (Section 4)

RFC 7858 defines two core privacy profiles (later refined with PKIX authentication guidance in RFC 8310 as Strict vs. Opportunistic profiles):

1. **Opportunistic Privacy Profile (Section 4.1)**:
   - Analogous to SMTP opportunistic security (RFC 7435): the client desires encryption when available (for instance, when discovering a resolver via untrusted DHCP/RA), connects on port 853, and may proceed without authenticating the server or fall back to cleartext DNS if TLS fails.
   - Protects against passive pervasive monitoring, but remains vulnerable to active on-path interception or downgrade.
2. **Out-of-Band Key-Pinned Privacy Profile (Section 4.2)**:
   - Targets environments with a pre-existing trust relationship (enterprise stub-to-recursive or configured public resolvers).
   - Clients authenticate the server's X.509 certificate chain against an out-of-band **SPKI (SubjectPublicKeyInfo) pinset**; implementations MUST support SHA-256 digests of the DER-encoded SPKI represented as RFC 4648 base64 strings.
   - If no SPKI in a cryptographically valid certificate chain matches any configured pin, the client MUST close the connection with an error and mark that server IP as failed rather than silently falling back to plaintext.

## 3. Performance and Security Considerations (Sections 5 & 8)

- **Latency and Connection Amortization**: Compared to UDP/53, establishing a fresh DoT session adds TCP + TLS handshake round trips, plus server memory and CPU overhead. Amortizing handshake cost requires persistent connections, TLS session resumption (RFC 5077 / TLS 1.3 tickets), TCP Fast Open where supported, and query pipelining (RFC 7766).
- **Cleartext Capability Cache Poisoning**: Because cleartext DNS capability probes on port 53 can be forged by an active attacker, clients MAY discard cached capability assertions learned in the clear.
- **Complementary to DNSSEC and Padding**: DoT encrypts the hop between stub and recursive resolver; it does not replace end-to-end DNSSEC data-origin authentication, nor does RFC 7858 by itself eliminate message-length traffic analysis (addressed separately by EDNS(0) Padding, RFC 7830 / RFC 8467).
