# Research Supplement: RFC 7639 The ALPN HTTP Header Field

- **Batch**: `21513-b354` (`code-producer-seat`)
- **Track / Cells**: Track C (`C469`-`C471`)
- **Issues**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**: A. Hutton, J. Uberti, and M. Thomson, _The ALPN HTTP Header Field_, RFC 7639, August 2015 -- https://www.rfc-editor.org/rfc/rfc7639

## 1. Purpose: Signaling Tunnel Protocols to HTTP `CONNECT` Proxies (C469)

When an HTTP client opens a tunnel through an HTTP forward proxy using the `CONNECT` method (for TLS, WebRTC TURN-over-TLS, or non-HTTP protocols), the proxy normally sees only `CONNECT host:port HTTP/1.1` and has no explicit visibility into which application-layer protocol(s) the client intends to negotiate inside the tunnel.

RFC 7639 defines the **`ALPN`** HTTP request header field so clients can declare their intended Application-Layer Protocol Negotiation (RFC 7301) protocol identifiers on a `CONNECT` request:

- **ABNF Grammar (Section 2)**:
  - `ALPN = 1#protocol-id`
  - `protocol-id = token` (each ALPN byte sequence is percent-encoded using RFC 3986 `%XX` whenever bytes fall outside HTTP `tchar` or are `%` itself, so arbitrary binary ALPN IDs such as `http/1.1` become `http%2F1.1` because `/` is not a `tchar`).
  - Example: `ALPN: h2, http%2F1.1` or `ALPN: stun.turn`.

## 2. Proxy Semantics, Percent-Encoding, and Failure Handling (C470)

1. **Percent-Encoding Requirement**:
   - Because HTTP `token` (`tchar`) excludes `/` (a common separator in IANA ALPN IDs like `http/1.1` or `spdy/3.1`), RFC 7639 mandates percent-encoding any octet that is not a `tchar` or is `%` (`0x25`).
   - Receivers MUST percent-decode each `protocol-id` back to its raw IANA ALPN octet sequence before comparing against policy allowlists.
2. **Header Scope**:
   - Defined specifically for `CONNECT` requests; proxies MAY use the declared `ALPN` values for policy enforcement (e.g., permitting `h2` / `http/1.1` / `stun.turn` tunnels while blocking unauthorized protocols) or routing/logging.
   - Because `ALPN` is a client assertion rather than a cryptographic proof of what runs inside the encrypted tunnel, security-critical proxies must not treat it as an enforceable guarantee without deeper inspection or endpoint policy.
3. **Hop-by-Hop Nature**:
   - Applies to the `CONNECT` request between client and proxy; not forwarded inside the tunneled byte stream.

## 3. Privacy Considerations and Spec-Gen Invariants (C471)

- **Metadata Leakage**: Sending `ALPN` in plaintext HTTP/1.1 `CONNECT` exposes the tunneled application protocol to on-path observers (and the proxy itself). Clients SHOULD omit `ALPN` when privacy is prioritized unless the proxy requires it, or speak to the proxy over HTTPS (TLS-to-proxy).
- **HTTP Parser & Proxy Test Targets**:
  1. Verify `ALPN: h2, http%2F1.1` parses into the two raw ALPN byte sequences `b"h2"` and `b"http/1.1"`.
  2. Verify unescaped `/` inside `ALPN: http/1.1` is rejected as invalid `protocol-id` token syntax.
  3. Verify `ALPN` with a literal `%` in an ALPN ID encodes as `%25` and round-trips losslessly.
  4. Verify multiple `ALPN` header lines on a `CONNECT` request combine identically to a single comma-separated list.
- **Primary Source**: A. Hutton, J. Uberti, and M. Thomson, _The ALPN HTTP Header Field_, RFC 7639, August 2015 -- https://www.rfc-editor.org/rfc/rfc7639
