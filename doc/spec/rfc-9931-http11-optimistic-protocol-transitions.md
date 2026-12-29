# RFC 9931: Security Considerations for Optimistic Protocol Transitions in HTTP/1.1

- **RFC:** [RFC 9931](https://www.rfc-editor.org/info/rfc9931/)
- **DOI:** `10.17487/RFC9931`
- **Status:** Proposed Standard (IETF Standards Track, HTTPBIS WG / Web and Internet Transport Area)
- **Published:** March 2026
- **Author:** B. Schwartz (Meta Platforms, Inc.)
- **Updates:** RFC 9112 (HTTP/1.1), RFC 9298 (Proxying UDP in HTTP)
- **Tracking:** `Refs #21513`, `Refs #18437`, `Refs #20785`

## 1. Problem Statement and Threat Model (Sections 1, 3, 4)

HTTP/1.1 is the only HTTP version with sequential, non-multiplexed framing that supports in-place protocol transitions on an existing connection via either:

- The `Upgrade` header field (accepted with `101 Switching Protocols`), or
- The `CONNECT` method (accepted with a `2xx` response).

Servers frequently reject transition requests (e.g., unsupported upgrade token, `401`/`407` auth challenge, `3xx` redirect, policy block, or unreachable `CONNECT` target) and continue parsing subsequent bytes on the connection as HTTP/1.1. If a client optimistically sends post-transition bytes before receiving the server's confirmation, and those bytes contain untrusted third-party data, two severe vulnerabilities arise:

1. **Request Smuggling (Section 4.1):** Attacker-controlled post-transition payload (e.g., a crafted `POST /upload HTTP/1.1` sent through a failing `CONNECT` tunnel) is interpreted by the server/proxy as an authenticated subsequent HTTP/1.1 request from the client (especially dangerous under connection-level authentication such as TLS client certificates).
2. **Parser Exploits (Section 4.2):** Protocol disagreement feeds untrusted third-party bytes directly into an HTTP/1.1 request parser assumed to handle only trusted client traffic.

## 2. Evaluation of Existing Upgrade Tokens and RFC 9298 Update (Section 6)

| Upgrade Token             | RFC      | Optimistic HTTP/1.1 Risk & Rule                                                                                                                                                                                                             |
| ------------------------- | -------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `TLS`                     | RFC 2817 | Safe against smuggling: first octet is `22` (`ContentType.handshake`), invalid in an HTTP/1.1 method, forcing a parse error and connection close.                                                                                           |
| `WebSocket` / `websocket` | RFC 6455 | Already safe: Section 4.1 forbids sending data before server response; Section 5.1 also mandates high-entropy client-to-server masking.                                                                                                     |
| `connect-udp`             | RFC 9298 | **Updated by RFC 9931 (Section 6.3):** Replaces RFC 9298 Section 5 to restrict optimistic UDP datagram sending strictly to HTTP/2 or later. **Clients MUST NOT send UDP packets optimistically in HTTP/1.x** due to Request Smuggling risk. |
| `connect-ip`              | RFC 9484 | Already safe: Section 11 forbids optimistic packet transmission in HTTP/1.1.                                                                                                                                                                |

## 3. Normative HTTP/1.1 CONNECT Requirements -- Updating RFC 9112 (Section 8)

RFC 9931 updates RFC 9112 with mandatory HTTP/1.1-only rules:

- **Proxy clients** sending `CONNECT` on behalf of untrusted TCP clients **MUST** do at least one of:
  1. Wait for a `2xx (Successful)` response before forwarding any TCP payload data; or
  2. Send a `Connection: close` request header.
- **Proxy servers** rejecting a `CONNECT` request **MUST** close the underlying connection without processing any further requests on that connection, regardless of whether `Connection: close` was sent.
- **Conditional optimization:** Proxy servers **MAY** disable this forced-close mitigation only if the client is positively known (e.g., via `User-Agent` and vendor compliance documentation) to wait for `2xx` before forwarding untrusted TCP data. Using HTTP/2 or HTTP/3 avoids both the vulnerability and the forced-close penalty (e.g., on `407 Proxy Authentication Required`).

## 4. Guidance for Future Upgrade Tokens and IANA (Sections 7, 10)

- Future upgrade token specs should eliminate optimistic-transition smuggling by one or more of: forbidding optimistic sending in HTTP/1.1, embedding a fixed preamble that deliberately breaks HTTP/1.1 parsing (as in HTTP/2 Section 3.4), or applying high-entropy client-to-server masking.
- Upgrade tokens that do not preserve HTTP semantics should be restricted to `GET` requests with no message content (Section 7.1).
- **IANA Considerations (Section 10):** No IANA actions.
