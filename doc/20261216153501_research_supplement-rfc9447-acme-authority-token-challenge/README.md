# RFC 9447: Automated Certificate Management Environment (ACME) Challenges Using an Authority Token

- **Batch**: `21513-b257` (`Track B`, cells `B340`-`B342`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Producer-complete research supplement (`compiled_by_producer: false`)

## 1. Purpose: Delegated Authority Proof Beyond DNS/HTTP

Standard ACME (RFC 8555) assumes the applicant can prove control of a domain directly via DNS (`dns-01`) or HTTP/TLS endpoints (`http-01`, `tls-alpn-01`). Many non-DNS namespaces -- such as telephone number blocks (`TNAuthList` in STIR/SHAKEN, RFC 9448) or registry-assigned identifiers -- are governed by an authoritative third party rather than a web server or DNS zone.

**RFC 9447** (_Automated Certificate Management Environment (ACME) Challenges Using an Authority Token_, Proposed Standard, September 2023; J. Peterson, M. Barnes, D. Hancock, C. Wendt) defines a generic **Authority Token challenge** in which an external **Token Authority** attests that an ACME client is authorized to obtain a certificate for a specific identifier.

## 2. Challenge Structure and `tkauth-type` Registry

| Element                 | Specification Role                                                                                                                                                                                                                   |
| ----------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| **`tkauth-type`**       | ACME challenge field identifying the Authority Token subtype. Managed in an IANA registry under a _Specification Required_ policy (Section 6.3).                                                                                     |
| **`token-authority`**   | Optional ACME challenge field naming a location (URL/host) where the ACME client can acquire the required Authority Token.                                                                                                           |
| **`atc` subtype**       | Registered by RFC 9447 itself: carries a standard JWT (RFC 7519) signed with JWS (RFC 7515), reusable across multiple ACME identifier types (for example, `TNAuthList` in RFC 9448 via `tktype: "TNAuthList"`).                      |
| **Account Key Binding** | The token request conveys the ACME identifier type/value and an account-key binding (fingerprint) so the signed Authority Token is cryptographically bound to the requesting ACME account and cannot be replayed by another account. |

## 3. Token Acquisition and Freshness Requirements

1. **Client-to-Token-Authority Request**: The ACME client authenticates to the Token Authority (baseline RESTful HTTP POST pattern in Section 5) and sends the identifier type, identifier value, and ACME account binding.
2. **Signed Attestation**: The Token Authority verifies that the client is authorized for the requested resource and returns a signed Authority Token embedding the identifier scope and binding.
3. **Challenge Response & CA Verification**: The ACME client submits the token in its ACME challenge response. The CA verifies the Token Authority's signature, validates the `atc` claim structure and mandatory fields, checks that the identifier and account binding match the ACME order, and verifies token freshness (`exp` / `jti`).
4. **Regular Refresh**: Because resource assignments change over time, every registered `tkauth-type` specification must define how authority freshness is enforced; CAs expect regularly refreshed short-lived tokens.

## 4. Security and Privacy Considerations

- **Least-Privilege Token Scoping**: Because any CA inspecting an Authority Token learns what resources the token attests, tokens should be scoped strictly to the specific identifiers requested in the active ACME order rather than granting broad wildcard authority.
- **Non-Replayability**: Signing the ACME client's account-key fingerprint inside the token guarantees that the party who requested the token from the Token Authority is the same ACME account presenting it to the CA.

## 5. Primary References

- RFC 9447: _Automated Certificate Management Environment (ACME) Challenges Using an Authority Token_ (September 2023): https://www.rfc-editor.org/info/rfc9447/
- RFC 9448: _TNAuthList Profile of Automated Certificate Management Environment (ACME) Authority Token_ (September 2023): https://www.rfc-editor.org/info/rfc9448/
