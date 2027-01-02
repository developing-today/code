# RFC 9811 Living Specification: HTTP Transfer for the Certificate Management Protocol (CMP)

- **Batch / Track**: `21513-b700` / Track I (`I925-I927`)
- **Primary Source**: [RFC 9811](https://www.rfc-editor.org/info/rfc9811/) -- _Internet X.509 Public Key Infrastructure -- HTTP Transfer for the Certificate Management Protocol (CMP)_ (IETF Standards Track, Proposed Standard, July 2025; H. Brockhaus, D. von Oheimb, M. Ounsworth, J. Gray; LAMPS WG, SEC Area; DOI `10.17487/RFC9811`)
- **Obsoletes**: RFC 6712; together with [RFC 9810](https://www.rfc-editor.org/info/rfc9810/), obsoletes RFC 9480
- **Normative Dependencies**: RFC 9810 (CMP), RFC 9110 (HTTP Semantics), RFC 9112 (HTTP/1.1), RFC 8615 (Well-Known URIs), ITU-T X.690 (DER)
- **Tracking**: `Refs #21513`, `Refs #18437`, `Refs #20785`

## 1. Scope and Changes from RFC 6712 and RFC 9480

RFC 9811 specifies how to layer DER-encoded CMP `PKIMessage` structures ([RFC 9810](https://www.rfc-editor.org/info/rfc9810/)) over HTTP and HTTPS. It merges Section 3 of RFC 9480 (well-known URI prefixes and path segments) into a single replacement for RFC 6712 and introduces three normative updates:

1. **Drops HTTP/1.0 Requirement**: Removes the requirement to support HTTP/1.0 in line with BCP 56 (RFC 9205 Section 4.1).
2. **Error-Status CMP Forwarding**: Implementations MUST support handling response message content containing a CMP response `PKIMessage` on `2xx`, `4xx`, and `5xx` HTTP status codes.
3. **Streamlined HTTP Semantics**: Removes Section 3.8 of RFC 6712 as redundant with modern HTTP semantics (RFC 9110).

## 2. HTTP Transfer Contract

### 2.1 Request Method, Media Type, and Status Codes

- **Method**: Exclusively HTTP `POST` carrying a DER-encoded `PKIMessage` as the request body (other methods such as `GET` are not used). Multi-exchange PKI transactions correlate via `PKIHeader.transactionID` despite HTTP statelessness.
- **Media Type**: `Content-Type: application/pkixcmp` MUST be set when conveying a `PKIMessage`. Legacy implementations may encounter unregistered `application/pkixcmp-poll`, which conforming implementations MAY treat identically to `application/pkixcmp`.
- **Standard Request/Response Status Codes**:
  - Successful CMP response MUST return `200 OK` (other `2xx` codes MUST NOT be used for standard request/response replies).
  - `3xx` redirects MAY be supported, but automatic following SHOULD be gated carefully because `301 Moved Permanently` can be abused by a meddler-in-the-middle for permanent denial of service.
  - Applicable `4xx` / `5xx` status codes MAY report errors, and clients MUST still inspect and handle any embedded CMP `PKIMessage` body.
  - Missing HTTP response MUST be treated as failed delivery.

### 2.2 Well-Known Request-URI Structure (Section 3.4)

CMP HTTP/HTTPS servers MUST support the `/.well-known/cmp` prefix (RFC 8615), with optional `p/<name>` profile/CA selector and `<operation>` label (as used by Lightweight CMP Profile RFC 9483):

```text
https://www.example.com/.well-known/cmp
https://www.example.com/.well-known/cmp/<operation>
https://www.example.com/.well-known/cmp/p/<name>
https://www.example.com/.well-known/cmp/p/<name>/<operation>
```

### 2.3 Pushed Announcements (Section 3.5)

CAs MAY push four announcement `PKIBody` tags via HTTP `POST` to directory/repository listeners using the same `/.well-known/cmp` URI scheme: `[15]` CA Key Update Announcement, `[16]` Certificate Announcement, `[17]` Revocation Announcement, and `[18]` CRL Announcement.

| HTTP Response  | Meaning for Pushed Announcement                                  | Body         |
| -------------- | ---------------------------------------------------------------- | ------------ |
| `201 Created`  | Stored or already present                                        | Empty        |
| `202 Accepted` | Accepted for deferred processing; sender may retry after backoff | Empty        |
| `4xx` / `5xx`  | Delivery or processing failure                                   | Error status |

## 3. IANA Updates, Security, and Platform Mapping

- **IANA Registry Reference Updates**: `application/pkixcmp` in _Media Types_ and _CoAP Content-Formats_, `cmp` in _Well-Known URIs_, and `p` in _CMP Well-Known URI Path Segments_ now all reference RFC 9811.
- **Security Considerations**:
  - Terminate idle HTTP connections after appropriate timeouts to mitigate connection-exhaustion DoS.
  - Do not allow HTTP-layer headers or status metadata to mutate CMP transaction state; CMP carries its own integrity/authentication, while HTTPS/TLS (RFC 9110 / RFC 8446) or IPsec (RFC 7296) is recommended to protect metadata confidentiality and authenticate the RA/CA before the first CMP message.
  - Do not rely on unauthenticated `201`/`202` announcement responses as authoritative delivery proofs.
- **Mapping to `developing-today/code`**: Defines the exact HTTP/HTTPS endpoint routing (`/.well-known/cmp/p/<profile>/<op>`), `application/pkixcmp` content-type validation, and `200`/`201`/`202`/`4xx`/`5xx` body-forwarding rules for `fleet` and `id` PKI enrollment gateways.

## 4. Related Living Specifications

- [`fleet-schedule-registry.md`](../../../fleet-schedule-registry.md) — Surface 3 (`L791–L800`, 1 retired Jules entry, 0 orphaned repo files) and companion Surface 4 (`L801–L921`, `106/107` top-level `on.schedule` workflows across `202` `.github/workflows/*.yml` files, with `.github/workflows/tofu-cloudflare.yml` unregistered) statically audited at `663af9fa8cc9` (`compiled_by_producer: false`).
- [`patch-series-exchange.md`](../../patch-series-exchange.md) — Flat `r3` producer exchange contract.
