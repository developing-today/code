# RFC 10095 (BCP 249): Protecting Credentials with HTTP APIs

- **Document:** RFC 10095 / BCP 249 (Best Current Practice, December 2026)
- **Authors:** R. Salz, M. Bishop, M. Kleidl
- **Working Group / Area:** Building Blocks for HTTP APIs (HTTPAPI) / Web and Internet Transport (WIT)
- **Canonical URL:** https://www.rfc-editor.org/info/rfc10095/
- **DOI:** https://doi.org/10.17487/RFC10095
- **Tracking:** Refs #21513, Refs #18437, Refs #20785

## 1. Purpose and Problem Statement

Automatic HTTP-to-HTTPS `3xx` redirects are standard UX for human-facing web pages, but they are dangerous for authenticated HTTP APIs. If an API client accidentally connects over plaintext HTTP, the initial request already transmits Bearer tokens, API keys, or Cookies in the clear to any passive network observer. Following a `3xx` redirect causes the call to succeed silently, masking the misconfiguration so the client continues leaking credentials on every call. RFC 10095 (BCP 249) establishes server and client operational best practices to prevent and contain credential exposure.

## 2. Server Recommendations (Section 2)

### 2.1 Pre-Connection Signals (Section 2.1)

Authenticated HTTP API servers SHOULD deploy **both** mechanisms together:

- **HSTS (RFC 6797):** Instructs clients that have previously connected over HTTPS to require HTTPS on future requests.
- **HTTPS DNS records (RFC 9460):** Signals secure-only transport at initial connection establishment (closing HSTS's first-connection gap, though vulnerable to active DNS blocking).

### 2.2 Connection Blocking (Section 2.2)

- Where feasible, API servers MAY refuse unencrypted connections outright (for example, not listening on TCP port `80`), forcing misconfigured clients to fail immediately before sending credentials to the authentic server.
- Alternatively, servers MAY restrict port `80` access to trusted private/VPN or virtual interfaces. (Note: connection blocking alone does not stop an active on-path attacker impersonating port `80`.)

### 2.3 Credential Restriction Metadata (Section 2.3)

- Cookie-based credentials SHOULD carry the `Secure` attribute (RFC 6265 Section 4.1.2.5).
- Bearer tokens MAY adopt the `secret-token` URI format (RFC 8959) to signal secure-context restrictions to clients.

### 2.4 Disclosure Response and Credential Revocation (Sections 2.4-2.4.1)

When a server cannot disable port `80` (for example, shared hostnames with unauthenticated pages):

- **Return `403 Forbidden` (not `3xx`):** Servers SHOULD respond with HTTP status `403` (RFC 9110) to EVERY unencrypted request carrying any credential, regardless of whether the credential is valid.
- **No validity oracle:** The server MUST return the exact same response over the insecure channel whether the presented credential is valid or invalid; any distinction MUST only appear on subsequent use over a secure channel.
- **Immediate revocation (Section 2.4.1):** Servers SHOULD immediately revoke credentials (API keys, Bearer tokens, raw secrets) exposed over plaintext HTTP, and MAY report the revocation reason when the credential is next presented over HTTPS.
- **Derived-value exception:** If authentication uses only derived signatures or MACs (never transmitting the secret itself), the server MAY skip revocation because replay/forgery of arbitrary requests is not enabled by passive capture alone.

## 3. Client Recommendations (Section 3)

1. **Implement protocol signals (Section 3.1):** Clients SHOULD query and honor HTTPS DNS records (RFC 9460) and SHOULD honor and persistently store HSTS directives (RFC 6797).
2. **Respect credential restrictions (Section 3.2):** Clients MUST NOT transmit `Secure` cookies (RFC 6265) or any header field containing a secret token (including `Authorization` and `Proxy-Authorization`, RFC 9110 Sections 11.6.2 and 11.7.2) over an insecure channel.
3. **Disallow insecure by default (Section 3.3):** When authentication is enabled, clients SHOULD require an explicit out-of-band opt-in (such as an API flag or UI preference, distinct from the request URI itself) to permit plaintext HTTP. Absent such explicit opt-in, HTTP API clients MUST use HTTPS exclusively.

## 4. Security and IANA Considerations (Sections 4-5)

- **Revocation-guessing DoS (Section 4):** Because servers revoke valid credentials seen on plaintext HTTP, an attacker could brute-force candidate tokens over HTTP to revoke legitimate users' tokens. Servers implementing automatic revocation MUST rate-limit insecure connection establishment and cap requests per insecure connection before closing it.
- **Misbehaving legitimate clients:** Operators may consider alerting or a short grace period before hard revocation if a legitimate client repeatedly leaks credentials.
- **IANA Considerations (Section 5):** RFC 10095 requires **no IANA actions**.
