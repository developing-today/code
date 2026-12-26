# RFC 9782: Entity Attestation Token (EAT) Media Types

- Batch: `21513-b693` (Track G: `G916-G918`)
- Issues: `Refs #21513`, `Refs #18437`, `Refs #20785`
- Primary Source: [RFC 9782](https://www.rfc-editor.org/info/rfc9782/) -- _Entity Attestation Token (EAT) Media Types_ (L. Lundblade, H. Birkholz, T. Fossati, IETF RATS WG, May 2025, Proposed Standard)

## 1. Scope and Six EAT Wire Formats

RFC 9782 defines reusable media types, a structured syntax suffix, an optional profile parameter, and CoAP Content-Format IDs for conveying Entity Attestation Tokens (RFC 9711) and unprotected EAT claims sets (RFC 9781) over HTTP(S), CoAP(S), and other transports independent of the RATS Conceptual Message (Evidence, Attestation Results, etc.).

The six EAT wire formats covered are:

1. **EAT CWT** (CBOR Web Token, RFC 9711)
2. **EAT JWT** (JSON Web Token, RFC 9711)
3. **Detached EAT Bundle -- CBOR** (`BUN-C`, RFC 9711)
4. **Detached EAT Bundle -- JSON** (`BUN-J`, RFC 9711)
5. **EAT UCCS** (Unprotected CWT Claims Set, RFC 9781)
6. **EAT UJCS** (Unprotected JWT Claims Set, RFC 9781)

## 2. Optional `eat_profile` Media Type Parameter

All six media types accept an optional, case-insensitive **`eat_profile`** parameter mirroring the in-band `eat_profile` claim (RFC 9711 Section 4.3.2), allowing HTTP/CoAP API routers to dispatch payloads to profile-specific processors without inspecting request bodies:

- **URI Profile Value**: MUST use HTTP quoted-string encoding when carrying an absolute URI (e.g., `application/eat+jwt; eat_profile="tag:evidence.example,2022"`).
- **OID Profile Value**: Uses dotted-decimal notation and may use unquoted HTTP token encoding (e.g., `application/eat+cwt; eat_profile=2.999.1`).
- Supports HTTP content negotiation via `Accept` and `Content-Type` headers (for example, submitting Evidence with `eat_profile="tag:evidence.example,2022"` and requesting Attestation Results with `Accept: application/eat+cwt; eat_profile="tag:ar4si.example,2021"`).

## 3. IANA Registrations

### 3.1 Structured Syntax Suffix

- **Suffix**: **`+cwt`** (CBOR Web Token, registered in the IANA Structured Syntax Suffixes registry, binary encoding, change controller: IETF RATS WG).

### 3.2 Media Types and CoAP Content-Formats

| Name                     | Media Type Template        | Encoding     | CoAP Content-Format ID | Reference           |
| ------------------------ | -------------------------- | ------------ | ---------------------- | ------------------- |
| EAT CWT                  | `application/eat+cwt`      | binary       | **`263`**              | RFC 9782            |
| EAT JWT                  | `application/eat+jwt`      | 8bit         | **`264`**              | RFC 9782            |
| Detached EAT Bundle CBOR | `application/eat-bun+cbor` | binary       | **`265`**              | RFC 9782            |
| Detached EAT Bundle JSON | `application/eat-bun+json` | JSON (UTF-8) | **`266`**              | RFC 9782            |
| EAT UCCS                 | `application/eat-ucs+cbor` | binary       | **`267`**              | RFC 9781 / RFC 9782 |
| EAT UJCS                 | `application/eat-ucs+json` | JSON (UTF-8) | **`268`**              | RFC 9782            |

## 4. Security Considerations and Conformance Invariants

1. **Verify Payload Independent of Header**: Media types are processing hints only. Receivers MUST validate that the payload matches the expected wire format and cryptographic/profile constraints regardless of the advertised `Content-Type`, aborting on mismatch to prevent privilege escalation and cross-protocol attacks.
2. **Secure Channel Requirement for Unprotected Types**: `application/eat-ucs+cbor` and `application/eat-ucs+json` MUST only be conveyed over a Secure Channel meeting RFC 9781 Sections 3 and 7.
3. **Parameter Quoting & Case Insensitivity**: Treat `eat_profile` values case-insensitively, quote absolute URIs in HTTP headers, and format OIDs in dotted-decimal notation.
