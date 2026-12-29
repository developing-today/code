# Research Supplement: RFC 9698 -- The JMAPACCESS Extension for IMAP

- **Track / Cells**: Track H (`H892-H894`)
- **Batch**: `21513-b675` (`primary-producer-seat`)
- **References**: Refs #21513, Refs #18437, Refs #20785
- **Primary Source**: [RFC 9698: The JMAPACCESS Extension for IMAP](https://www.rfc-editor.org/info/rfc9698/) (DOI: [10.17487/RFC9698](https://doi.org/10.17487/RFC9698))
- **Publication Metadata**: January 2025 | Proposed Standard | EXTRA WG (ART Area) | Authors: A. Gulbrandsen, B. Gondwana

## 1. Executive Scope

RFC 9698 defines the `JMAPACCESS` extension for IMAP4rev1 (RFC 3501) and IMAP4rev2 (RFC 9051). It enables an IMAP server to advertise that the exact same mailstore is simultaneously accessible via JMAP (RFC 8620), allowing mail clients to migrate incrementally from IMAP to JMAP without re-prompting users for server URLs or re-downloading mailboxes from scratch.

## 2. Mailstore Equivalence Prerequisites

Advertising `JMAPACCESS` carries strict cross-protocol consistency invariants:

- **Mandatory `OBJECTID` Support**: A server advertising `JMAPACCESS` **MUST** also advertise `OBJECTID` (RFC 8474) and guarantee that mailbox and message object IDs exposed over IMAP match the corresponding JMAP object IDs identically.
- **UTF-8 Address Alignment**: Because JMAP natively supports internationalized email (RFC 6530), migrating clients should issue `ENABLE UTF8=ACCEPT` (RFC 6855) on the IMAP side to avoid address-downgrading discrepancies between IMAP and JMAP views of the same messages.

## 3. Authentication Gate and Discovery Protocol (Sections 3-4)

`JMAPACCESS` is strictly gated on authenticated state and credential compatibility:

1. **Post-Authentication Capability**: Only after `LOGIN` or `AUTHENTICATE` transitions the session into the Authenticated state, and only when the server infers that the client's authenticated credentials (such as SASL OAuth per RFC 7628 or a shared password store) are valid for JMAP access, the server **MUST** include `JMAPACCESS` in its post-auth capability list. If password auth is disabled on JMAP or authentication fails, `JMAPACCESS` MUST be omitted.
2. **Command (`GETJMAPACCESS`)**: Extends `command-auth =/ "GETJMAPACCESS"` in the IMAP formal syntax.
3. **Response (`JMAPACCESS`)**: The server responds with an untagged response matching `resp-jmapaccess = "JMAPACCESS" SP quoted` followed by a tagged `OK`:
   ```text
   C: a01 GETJMAPACCESS
   S: * JMAPACCESS "https://example.com/.well-known/jmap"
   S: a01 OK Done
   ```
   If no JMAP server is known or available for the authenticated session, the server returns a tagged `BAD` response.

## 4. IANA Registration and Security Considerations (Sections 6-7)

- **IANA Registry**: Registers `JMAPACCESS` in the IMAP Capabilities Registry.
- **Security Posture**: Because `JMAPACCESS` is advertised only after authentication, it does not leak JMAP endpoint topology to unauthenticated attackers. For authenticated users, RFC 8620 Section 2.2 already defines well-known URL discovery for JMAP sessions, so `GETJMAPACCESS` introduces no new credential or disclosure exposure when the server enforces credential-compatibility checks before advertising the capability.

## 5. Architecture Takeaways for Spec-Gen and Mail Protocol Tooling

- **Dual-Protocol ID Stability**: Any mail backend exposing both IMAP and JMAP must anchor `MAILBOXID` and `EMAILID` (RFC 8474) to the exact same primary keys returned by JMAP `Mailbox/get` and `Email/get`.
- **Credential-Aware Capability Filtering**: Do not statically hardcode `JMAPACCESS` in IMAP post-auth banners; compute it dynamically per session based on whether the active SASL/OAuth or password credential is authorized on the JMAP endpoint.
- **Client Migration Flow**: Clients supporting both protocols should check `JMAPACCESS` + `OBJECTID`, call `GETJMAPACCESS`, bootstrap the JMAP Session object at the returned URL, and map local cached IMAP object IDs directly to JMAP IDs.
