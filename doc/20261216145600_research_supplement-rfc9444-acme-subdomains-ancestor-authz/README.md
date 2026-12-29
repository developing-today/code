# RFC 9444: Automated Certificate Management Environment (ACME) for Subdomains

- **Batch**: `21513-b255` (`Track B`, cells `B337`-`B339`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Producer-complete research supplement (`compiled_by_producer: false`)

## 1. Motivation and Core Mechanism

RFC 9444 (_Automated Certificate Management Environment (ACME) for Subdomains_, Proposed Standard, August 2023; O. Friel, R. Barnes, T. Hollebeek, M. Richardson) extends ACME (RFC 8555) so an ACME client can obtain certificates for subdomain identifiers without fulfilling a separate ownership challenge against every individual subdomain. Instead, when Certification Authority (CA) policy permits, the client fulfills an ownership challenge against an **ancestor domain** and reuses that ancestor authorization for subsequent subdomain orders.

### Protocol Workflow

1. **Ancestor Pre-Authorization (`newAuthz` or `newOrder`)**: The client requests authorization for an ancestor domain (for example, `example.org`) and signals subdomain-granting eligibility; the ACME server indicates in the authorization object that the authorization is valid for subdomains under that ancestor domain.
2. **First Subdomain Issuance**: Once the ancestor authorization is valid, the client submits a `newOrder` for `sub1.example.org`, posts a CSR to the `finalize` resource, and downloads the issued certificate without repeating a per-subdomain challenge.
3. **Subsequent Subdomain Issuance**: The client submits another `newOrder` for `sub2.example.org`. Because `sub2.example.org` is a subdomain of the pre-authorized ancestor domain, the server satisfies the order directly under the existing ancestor authorization.

## 2. Subdomain Determination Rules

RFC 9444 adopts the RFC 8499 definition of a subdomain and highlights two strict matching invariants:

- **No Self-Subdomain Reflexivity**: A domain is never a subdomain of itself (for example, `mmm.example.com` is not a subdomain of `mmm.example.com`).
- **Full-Label Comparison Only**: Implementations **must** compare complete DNS labels from the rightmost root boundary rather than performing raw string suffix/prefix matching. Naive string comparisons can falsely authorize unrelated domains (such as matching `notexample.org` against `example.org`).

## 3. Security Model and CA Policy Considerations

RFC 9444 does not alter ACME account key management, ACME transport security, or validation channel threat models; all RFC 8555 security considerations (Threat Model, Integrity of Authorizations, Denial-of-Service, Server-Side Request Forgery, and CA Policy) apply unchanged.

| Policy Dimension              | ACME Server Configuration Choice                                                                                                                                                                                  |
| ----------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **Deployment Ecosystem**      | Public Web PKI (must comply with CA/Browser Forum Baseline Requirements), Private Enterprise CA, or IoT device PKI with organization-defined rules.                                                               |
| **Ancestor Allowlisting**     | Allow ancestor-based subdomain issuance globally or restrict it to an explicit allowlist of ancestor domains.                                                                                                     |
| **Permitted Challenge Types** | Restrict ancestor proof-of-ownership to DNS-based challenges, HTTP-based challenges, or both.                                                                                                                     |
| **Delegated Subdomain Risk**  | In multi-tenant environments where control of an ancestor domain does not imply administrative authority over delegated subdomains, CAs must apply stricter policy checks before enabling ancestor-wide issuance. |

## 4. Primary References

- RFC 9444: _Automated Certificate Management Environment (ACME) for Subdomains_ (August 2023): https://www.rfc-editor.org/info/rfc9444/
- IETF ACME Working Group specification index: https://datatracker.ietf.org/wg/acme/
