# Canonical origin admission for the Desktop Commander Worker

Issue: [developing-today/code#13404](https://github.com/developing-today/code/issues/13404)

## Decision

The Worker serves the public OAuth/MCP front door only at its configured
OAuth issuer, `https://commander.security.cab`. At the top of `fetch`, compare
the parsed request URL's `origin` with the existing `ISSUER`. A mismatch gets
JSON status 421 and is not redirected. The check precedes route selection,
credential checks, KV access, and bridge fetches.

The `Request` URL is the platform's request target; `Host`, `Forwarded`, and
`X-Forwarded-*` are not authority sources. Matching the origin exactly
therefore rejects other hostnames, HTTP, and non-default ports while avoiding
false trust in spoofed proxy headers. URL parsing normalizes an explicit
standard HTTPS port to the same origin; it is not a distinct authority.

## Boundary

This is only application-level admission for this Worker. It does not change
Cloudflare routes, disable account-side `workers.dev` addresses, alter OAuth,
or affect the separate bridge door. Those account and deployment concerns
remain separate work.

## Verification model

`test/origin.test.ts` defines route cases and their expected canonical
responses / expected KV and upstream counts, then applies that same table to
alternate origins, methods, and spoofed headers. The admission oracle is:

- every non-issuer origin returns 421 without a `Location` header;
- request body is not consumed;
- KV get/put/delete and global fetch are untouched;
- canonical-origin requests preserve route outcomes and expected side effects,
  regardless of misleading Host/forwarding headers.

The OAuth cryptographic and PKCE flow continues to be covered by
`test/oauth.test.ts`.
