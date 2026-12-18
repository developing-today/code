# RFC 9577: The Privacy Pass HTTP Authentication Scheme (`PrivateToken`)

- **Batch**: `21513-b250` (`Track B`, cells `B331`-`B333`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Primary Source**:
  - T. Pauly, S. Valdez, C. A. Wood, "The Privacy Pass HTTP Authentication Scheme", RFC 9577 (Proposed Standard, June 2024): https://www.rfc-editor.org/info/rfc9577/

## 1. Protocol Role & IANA-Registered Scheme

RFC 9577 defines the `PrivateToken` HTTP authentication scheme (registered in the IANA HTTP Authentication Scheme Registry per RFC 9110 Section 11). It binds Privacy Pass anonymous token challenges and redemptions onto standard HTTP `WWW-Authenticate` and `Authorization` headers so an origin can verify that a client passed an attestation check without linking the redemption back to the issuance event.

## 2. Challenge & Redemption Wire Parameters

### Origin Challenge (`WWW-Authenticate: PrivateToken ...`)

| Parameter   | Requirement            | Encoding & Semantics                                                                                                                                         |
| ----------- | ---------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| `challenge` | Required               | Base64url-encoded (with RFC 4648 padding) serialized `TokenChallenge` structure specifying token type, issuer name, `redemption_context`, and `origin_info`. |
| `token-key` | Optional / Recommended | Base64url-encoded (with padding) issuer public key used to mint the token; may be omitted when clients obtain the key out-of-band.                           |
| `max-age`   | Optional               | Non-negative integer seconds indicating how long the challenge remains valid for token caching/redemption.                                                   |

### Multiple Challenges & `origin_info` Scoping

- **Multiple challenges**: An origin may include multiple `PrivateToken` challenges in a single response (for example, supporting different issuers or token types). Challenges should offer functionally equivalent authorization properties, ordered most-preferred first; the client selects and answers one.
- **`origin_info` field**:
  - An empty `origin_info` permits non-origin-specific tokens (usable across origins accepting that issuer).
  - A non-empty `origin_info` lists one or more comma-separated origin names with **no whitespace**, and the challenging origin MUST include its own origin name in the list.

### Client Redemption (`Authorization: PrivateToken token=<base64url>`)

- Clients present the minted Privacy Pass token in the `Authorization` header using the `PrivateToken` scheme with a base64url-encoded (padded) `token` parameter matching the selected challenge.

## 3. Redemption Context, Privacy & Linkability Trade-Offs

- **Empty `redemption_context`**: Minimizes round-trip latency because clients can pre-fetch and cache tokens before receiving a specific challenge, at the cost of coarser origin-side scoping.
- **Non-empty `redemption_context`** (for example, a PRF-derived value bound to a time window or network/ASN bucket): Tightens replay boundaries and lets origins partition token validity, but introduces a linkability surface if a client reuses a cached token after changing networks or clearing local browsing state.
- **Client cache hygiene**: Clients that cache tokens minted for non-empty redemption contexts MUST clear those cached tokens whenever network context changes or user state is flushed so tokens cannot act as cross-network tracking identifiers.

## 4. Security Mitigations

- **Replay resistance**: Origins must track spent tokens within the active redemption window (or enforce single-origin anti-replay state) and exercise caution with TLS 0-RTT early data, where replayed HTTP requests can trigger duplicate redemptions.
- **Reflection attacks**: Binding challenges to a specific `origin_info` and/or non-empty `redemption_context` prevents a malicious origin from forwarding a victim origin's challenge to harvest tokens valid at the victim.
- **Token exhaustion**: Clients should rate-limit automatic challenge fulfillment per origin so an abusive server cannot drain a client's anonymous token supply.
