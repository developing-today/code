# Research Supplement: RFC 2971 -- IMAP4 ID Extension (C622-C624)

- **Batch / Track**: `21513-b469` / Track C (`C622-C624`)
- **Primary Sources**:
  - IETF RFC 2971: IMAP4 ID extension (`https://datatracker.ietf.org/doc/html/rfc2971`)
  - IETF Draft / RFC 2971 Specification Details (`https://datatracker.ietf.org/doc/draft-showalter-imap-id/04/`)
  - Cyrus IMAP Supported RFCs (`https://www.cyrusimap.org/3.10/imap/rfc-support.html`)
- **Related Issues**: `Refs #21513`, `Refs #18437`, `Refs #20785`

## 1. Purpose and Protocol State Machine

RFC 2971 (T. Showalter, October 2000, Proposed Standard) defines the IMAP4 **`ID`** command and untagged **`ID`** response, enabling IMAP clients and servers to exchange implementation metadata (such as `name`, `version`, and `vendor`) for interoperability diagnostics and support.

- **Valid in any state**: `ID` is permitted in Non-Authenticated, Authenticated, and Selected states.
- **Wire syntax**: `ID ( "field" "value" ... )` or `ID NIL`. The server responds with an untagged `* ID (...)` or `* ID NIL` followed by a tagged completion response.
- **Operational reality**: Some mail providers (for example NetEase 163/126) enforce an `ID` command after login and before `SELECT`, rejecting mailbox selection until client identification is sent; resilient clients treat `ID` failure as non-fatal against servers that do not advertise `ID` in `CAPABILITY`.

## 2. Syntax Bounds and Integrity Rules

RFC 2971 enforces explicit hard limits on `ID` payloads to prevent unbounded metadata amplification:

| Rule                      | Limit / Requirement                                                                    |
| ------------------------- | -------------------------------------------------------------------------------------- |
| Maximum field-value pairs | `<= 30` pairs per `ID` command or response                                             |
| Maximum field name length | `<= 30` octets (case-insensitive IMAP4 string)                                         |
| Maximum value length      | `<= 1024` octets (IMAP4 string or `NIL`)                                               |
| Duplicate field names     | Prohibited (`MUST NOT` send the same field name more than once)                        |
| Truthfulness vs. privacy  | `MUST NOT` send false information; `MAY` omit fields or send `NIL` to preserve privacy |

## 3. Privacy and Security Considerations

1. **Passive Fingerprinting**: Exposing OS, version, or build details can aid targeted exploitation or user tracking. RFC 2971 explicitly allows sending a minimal subset or `NIL` when privacy is prioritized.
2. **Pre-Auth Exposure**: Because `ID` is valid before authentication, clients and servers should avoid disclosing sensitive internal host or account metadata in unauthenticated states.

## 4. Specification and Design Implications for `developing-today/code`

1. **Bounded Metadata Maps**: Any protocol handshake carrying free-form key/value client metadata should specify explicit caps on pair count, key length, value length, and duplicate-key rejection (mirroring RFC 2971's 30 / 30 / 1024 limits).
2. **Graceful Optionality**: Clients implementing optional capability handshakes should degrade cleanly when a peer does not advertise the extension while remaining configurable for providers that require it.
