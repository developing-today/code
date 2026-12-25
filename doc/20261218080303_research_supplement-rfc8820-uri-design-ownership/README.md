# RFC 8820 (BCP 190) -- URI Design and Ownership

- **Track / Cells**: Track C (`C448`, `C449`, `C450`)
- **Primary Source**: M. Nottingham, _RFC 8820: URI Design and Ownership_ (Best Current Practice, BCP 190, June 2020; obsoletes RFC 7320; updates RFC 3986): https://www.rfc-editor.org/info/rfc8820/

## Core Principle: URI Ownership

URIs (RFC 3986) frequently embed application-specific structure in their authority, path, or query components. While a URI **owner** may freely delegate structure to servers or applications they choose to run, third-party protocol specifications must **not** intrude on URI namespace owned by others by hardcoding fixed path segments, query parameter names, or hostname prefixes outside explicitly delegated mechanisms.

### 1. Component-by-Component Rules (Section 2)

- **URI Schemes (2.1)**: Specifications should reuse existing schemes (e.g., `https`) rather than minting new schemes unless a genuinely distinct naming or access architecture is required.
- **URI Authorities (2.2)**: Standards must not mandate fixed hostnames, subdomains, or port numbers within a domain owner's namespace (for example, requiring `api.example.com` as a protocol invariant) without explicit discovery.
- **URI Paths (2.3)**: Standards must **not** specify fixed path prefixes, suffixes, or segments (such as `/api/v1` or `/.myproto`) in an authority's path space. The sole standardized exception for site-wide fixed paths is the **Well-Known URI** registry under `/.well-known/` (RFC 8615).
- **URI Queries (2.4)**: Standards must **not** reserve fixed query parameter names or prefixes (such as `myapp_token=...`). Prefixing does not eliminate collision risk because prefixes themselves are not reserved.
- **URI Fragment Identifiers (2.5)**: Fragment semantics are defined by the **media type** of the retrieved representation, not by unrelated protocol specifications.

### 2. Recommended Alternatives to Hardcoded Structure (Section 3)

Instead of mandating fixed URI layouts, protocol designers should use:

1. **Hypermedia links and link relations** (e.g., RFC 8288 `Link` headers or typed links in JSON/HTML payloads) so servers advertise runtime endpoints.
2. **URI Templates (RFC 6570)** published by the server to describe parameterized URLs dynamically.
3. **Well-Known URIs (`/.well-known/...`, RFC 8615)** strictly for bootstrapping discovery metadata (such as OpenID Connect discovery or `api-catalog`) that then points to owner-chosen URIs.
4. **Dedicated media types or HTTP headers** when semantics belong to the message exchange rather than the identifier path.

## Security Implications (Section 4)

Assuming a hardcoded path segment or query parameter has special security meaning creates **false positives and namespace confusion** on sites that already use those strings for unrelated application functionality (see also RFC 6943). Respecting URI ownership prevents unintended feature activation and deployment collisions.

- **Primary Source**: M. Nottingham, _RFC 8820: URI Design and Ownership_ (Best Current Practice, BCP 190, June 2020; obsoletes RFC 7320; updates RFC 3986): https://www.rfc-editor.org/info/rfc8820/
