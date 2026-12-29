# RFC 9532: HTTP Proxy-Status Parameter for Next-Hop Aliases

- **Status:** Proposed Standard (January 2024)
- **Working Group / Area:** HTTPBIS / Web and Internet Transport (WIT)
- **Author:** T. Pauly
- **DOI:** `10.17487/RFC9532`
- **Canonical Source:** https://www.rfc-editor.org/info/rfc9532/
- **Extends:** RFC 9209 (`Proxy-Status` HTTP Response Header Field)
- **Related Standards:** RFC 1034 (DNS CNAME), RFC 3493 (`getaddrinfo` / `AI_CANONNAME`), RFC 3986 (URI Percent-Encoding), RFC 8941 (Structured Field Values), RFC 9110 (HTTP `CONNECT`), RFC 9298 (Proxying UDP in HTTP)

## 1. Overview & Motivation

HTTP intermediaries (forward proxies, reverse proxies, and gateways) commonly resolve the target hostname of the next hop via DNS before establishing an upstream connection. When a client delegates DNS resolution to a proxy -- for example, via HTTP `CONNECT` (RFC 9110) or UDP proxying in HTTP (RFC 9298) -- the client does not observe intermediate DNS `CNAME` records (RFC 1034) encountered during resolution.

RFC 9532 defines the `next-hop-aliases` parameter for the `Proxy-Status` HTTP response header field (RFC 9209) so an intermediary can report the ordered chain of DNS aliases and canonical names received when resolving the next hop. Primary use cases include:

- **CNAME Cloaking Visibility (Forward Proxies):** Allowing user agents to detect third-party trackers disguised behind first-party `CNAME` aliases for cookie policies or content blocking.
- **Reverse Proxy Diagnostics:** Allowing reverse proxies to expose backend alias chains, optionally prepending the configured next-hop hostname as the first element when `next-hop` is not separately disclosed.

## 2. The `next-hop-aliases` Parameter

- **Registry:** IANA `HTTP Proxy-Status Parameters` (`https://www.iana.org/assignments/http-proxy-status`)
- **Parameter Name:** `next-hop-aliases`
- **Structured Field Type:** String (RFC 8941 Section 3.3.3)
- **Semantics:** A comma-separated, ordered list of DNS domain names representing aliases and canonical names observed in `CNAME` responses when resolving the next hop.

### 2.1 Ordering & Presence Rules

- Elements are ordered in resolution sequence (from initial alias toward the final canonical name).
- A proxy MAY send `next-hop-aliases` without also sending the `next-hop` parameter from RFC 9209.
- An empty string (`next-hop-aliases=""`) MAY be sent to explicitly indicate that DNS resolution succeeded with no `CNAME` records encountered.
- When a reverse proxy includes `next-hop-aliases`, it MAY include the next-hop hostname itself as the first item in the list.
- Because common OS resolver APIs such as POSIX `getaddrinfo` with `AI_CANONNAME` (RFC 3493) expose only the final canonical name rather than intermediate `CNAME` hops, proxies MAY send an incomplete chain containing only the canonical name(s) available to the resolver.

### 2.2 Special Character Encoding (Section 2.1)

DNS labels can contain arbitrary octets, including commas, dots, and backslashes. To avoid ambiguity with the comma list delimiter and dot label separator while staying within RFC 8941 String syntax:

1. **Label-Internal Dot Escaping:** A literal dot (`.`) inside a DNS label MUST first be escaped as `\.` and then percent-encoded as `%5C.`.
2. **Label-Internal Backslash Escaping:** A literal backslash (`\`) inside a DNS label MUST first be escaped as `\\` and then percent-encoded as `%5C%5C`.
3. **Percent-Encoding of Non-Unreserved Characters:** Any character outside RFC 3986 Section 2.3 `unreserved` (`ALPHA / DIGIT / "-" / "." / "_" / "~"`) MUST be percent-encoded per RFC 3986 Section 2.1. In particular, a literal comma (`,`) inside a label is encoded as `%2C`.
4. **Strict Escape Grammar:** After percent-decoding an individual list item, no backslash (`\`) escape sequences other than `\.` and `\\` are permitted.

```http
Proxy-Status: ExampleProxy; next-hop-aliases="alias.example.net,canon.example.org"
Proxy-Status: ExampleProxy; next-hop-aliases=""
```

## 3. Parsing & Validation Requirements

1. Parse `Proxy-Status` as an RFC 8941 List and extract the `next-hop-aliases` parameter only if its value is an RFC 8941 String.
2. Split the string on literal `,` delimiters.
3. For each item, percent-decode per RFC 3986 Section 2.1, then unescape `\.` and `\\` within DNS labels. Reject or ignore malformed items containing invalid percent-encodings or unrecognized backslash escapes.
4. Preserve list ordering so callers can inspect both intermediate aliases and the terminal canonical name.

## 4. Security & Privacy Considerations

- **Advisory Hint Only:** `next-hop-aliases` does NOT carry DNSSEC signatures or imply DNSSEC validation. Clients MUST treat the parameter strictly as a hint and MUST NOT rely on it for security identity decisions (such as TLS certificate verification or origin equivalence).
- **Trust Boundary:** The reported chain is only as trustworthy as the proxy and the DNS resolvers the proxy uses. A malicious or compromised intermediary can forge, omit, or reorder aliases.
- **Information Disclosure:** Intermediaries (especially reverse proxies) should evaluate whether exposing internal backend hostnames or CNAME chains leaks private infrastructure topology.

## 5. IANA Considerations

IANA has registered the following entry in the `HTTP Proxy-Status Parameters` registry (`https://www.iana.org/assignments/http-proxy-status`):

| Name               | Description                                                 | Reference |
| ------------------ | ----------------------------------------------------------- | --------- |
| `next-hop-aliases` | List of DNS aliases encountered when resolving the next hop | RFC 9532  |
