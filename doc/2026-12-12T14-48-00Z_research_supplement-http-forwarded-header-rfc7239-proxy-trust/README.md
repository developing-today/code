# Track C Supplement (C85-C87): HTTP Forwarded Header (RFC 7239) & Trusted Proxy Parsing

- **Status**: Additive research supplement (producer-complete, statically audited; awaiting review and merge)
- **Workstream**: `developing-today/code#21513` (parent `#18437`, epic `#20785`)
- **Track / Matrix Cells**: Track C (HTTP, Networking & Web Protocols) -- `C85`, `C86`, `C87`
- **Created**: 2026-12-12T14:48:00Z

## 1. Scope & Motivation

Reverse proxies, CDNs, and load balancers terminate client TCP/TLS connections,
hiding the client's source IP, original `Host` header, and transport scheme from
backend applications. Historically, proxies emitted non-standardized parallel
headers (`X-Forwarded-For`, `X-Forwarded-Proto`, `X-Forwarded-Host`), which
desynchronize across multi-hop chains and invite IP-spoofing bugs when parsed
naively. RFC 7239 standardizes the single `Forwarded` HTTP header field to carry
per-hop proxy metadata in one correlated, structured list.

## 2. RFC 7239 `Forwarded` Parameters & Grammar (`C85`)

Each proxy hop appends a semicolon-delimited `forwarded-element` to the
comma-separated `Forwarded` header list:

```http
Forwarded: for=192.0.2.43;proto=https;host=example.com, for="[2001:db8:cafe::17]:4711";by=_edge1
```

| Parameter   | Meaning (RFC 7239 Section 5)                                                             | Quoting & Syntax Notes                                                                          |
| ----------- | ---------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------- |
| **`for`**   | Node making the request to the proxy (client IP/port, `unknown`, or `_obfuscated` token) | IPv6 addresses and IP:port pairs MUST be quoted (`for="[2001:db8::1]"`, `for="192.0.2.1:8080"`) |
| **`by`**    | User-agent-facing interface of the proxy                                                 | Supports IP, `unknown`, or obfuscated identifiers (`_proxyA`) for topology privacy              |
| **`host`**  | `Host` request header field as received by the proxy                                     | Preserves external authority before internal reverse-proxy `Host` rewriting                     |
| **`proto`** | Transport protocol used by the client (`http`, `https`)                                  | Prevents infinite redirect loops and insecure absolute-URL generation behind TLS terminators    |

Advantage over `X-Forwarded-*`:

- Because all four parameters live inside each comma-separated hop element, a
  backend can unambiguously correlate which proxy saw which `for`, `host`, and
  `proto` value, rather than guessing across three separate headers of different
  lengths.

## 3. Trust Boundary & Right-to-Left Hop Parsing (`C86`)

Any untrusted client can send a forged `Forwarded: for=127.0.0.1` or
`X-Forwarded-For: 10.0.0.1` header on ingress. Safe extraction depends strictly
on **trust-boundary enforcement**:

1. **Ingress Sanitization**: Perimeter gateways accepting connections from the
   public Internet MUST strip or ignore client-supplied `Forwarded` /
   `X-Forwarded-*` headers before appending the true TCP peer address, OR
   downstream services MUST parse strictly from right to left.
2. **Right-to-Left Trusted-Hop Walk**: Never read the leftmost entry of
   `Forwarded` / `X-Forwarded-For` for rate limiting, geolocation, or access
   control. Walk backward from the rightmost hop appended by your own trusted
   proxy CIDR list (or fixed trusted-hop count) and stop at the first untrusted
   address.
3. **Header Precedence**: When migrating from `X-Forwarded-*` to RFC 7239
   `Forwarded`, ensure perimeter proxies strip _both_ header families so an
   attacker cannot smuggle a spoofed legacy header past a proxy that only
   rewrites `Forwarded` (or vice versa).

## 4. Operational Checklist (`C87`)

- **Never Use Client-IP Headers Alone for Auth**: Treat `Forwarded` as advisory
  routing/rate-limit metadata unless every hop back to the TLS-terminating edge
  is cryptographically authenticated or isolated on a private network.
- **Validate IPv6 Bracket & Quoted-String Parsing**: Use a spec-compliant
  RFC 7239 parser rather than `split(",")` / `split(";")`, because quoted values
  and IPv6 literals contain colons and brackets.
- **Privacy & Obfuscation**: Use RFC 7239 obfuscated identifiers (`_...`) or
  `unknown` on internal `by` hops to avoid leaking private RFC 1918 topology
  into upstream logs or headers.

## 5. Primary References

- IETF RFC 7239 -- Forwarded HTTP Extension:
  https://datatracker.ietf.org/doc/html/rfc7239
  | Parameter | Meaning (RFC 7239 Section 5) | Quoting & Syntax Notes |
  | --- | --- | --- |
  | **`for`** | Node making the request to the proxy (client IP/port, `unknown`, or `_obfuscated` token) | IPv6 addresses and IP:port pairs MUST be quoted (`for="[2001:db8::1]"`, `for="192.0.2.1:8080"`) |
  | **`by`** | User-agent-facing interface of the proxy | Supports IP, `unknown`, or obfuscated identifiers (`_proxyA`) for topology privacy |
  | **`host`** | `Host` request header field as received by the proxy | Preserves external authority before internal reverse-proxy `Host` rewriting |
  | **`proto`** | Transport protocol used by the client (`http`, `https`) | Prevents infinite redirect loops and insecure absolute-URL generation behind TLS terminators |
  `Forwarded`, ensure perimeter proxies strip _both_ header families so an
