# Research Supplement: IETF RFC 9645 - YANG Groupings for TLS Clients and TLS Servers

- **Track / Cells**: Track A (`A880-A882`)
- **Batch**: `21513-b665` (`code-producer-seat`)
- **Primary Source**: IETF RFC 9645, *YANG Groupings for TLS Clients and TLS Servers* (October 2024, Standards Track), https://www.rfc-editor.org/info/rfc9645/
- **References**: Refs #21513, Refs #18437, Refs #20785

## 1. Executive Summary

RFC 9645 defines three YANG 1.1 modules (`ietf-tls-common`, `ietf-tls-client`, and `ietf-tls-server`) together with an IANA-maintained cipher-suite enumeration module (`iana-tls-cipher-suite-algs`) to configure and monitor TLS 1.2 and TLS 1.3 endpoints. Rather than embedding ad-hoc TLS parameters directly in application schemas, RFC 9645 factors handshake version bounds, user-ordered cipher-suite lists, server/client authentication credentials, and external pre-shared key (EPSK) references into reusable YANG groupings that compose cleanly with RFC 9641 (truststore) and RFC 9642 (keystore).

## 2. Core Protocol & Schema Mechanisms

1. **Feature-Gated Common Primitives (`ietf-tls-common`)**:
   - Declares explicit capability flags: `tls12`, `tls13`, `hello-params`, `asymmetric-key-pair-generation`, and `supported-algorithms`.
   - Defines an abstract base identity `tls-version-base` with derived identities `tls12` and `tls13` so version selection is extensible without breaking schema compatibility.
   - Provides `hello-params-grouping` containing `tls-versions` (`min`, `max` identityrefs) and an `ordered-by user` `cipher-suites` list referencing `tlscsa:tls-cipher-suite-algorithm`.
2. **Client and Server Groupings (`ietf-tls-client`, `ietf-tls-server`)**:
   - Decouples client identity presentation (`client-identity`) from server peer verification (`server-authentication`), and symmetrically separates `server-identity` from `client-authentication`.
   - Supports X.509 certificates, raw public keys (RPKs), and pre-shared keys (PSKs / TLS 1.3 EPSKs per RFC 9257 and RFC 9258) using `ks:inline-or-keystore-symmetric-key-grouping` and truststore bag references.
3. **IANA-Maintained Algorithm Registry (`iana-tls-cipher-suite-algs`)**:
   - Isolates cipher-suite churn from core module revisions by generating the algorithm enumeration module from the IANA TLS Cipher Suite registry.

## 3. Design Implications for `developing-today/code`

- **Bounded TLS Handshake Policies**: Transport configuration for `pkgs/id` and hosted workers should separate minimum/maximum TLS protocol version identities from ordered cipher-suite preference lists, rejecting empty or mutually incompatible version ranges at config validation time.
- **Credential & Truststore Indirection**: TLS client and server identities should reference named keystore/truststore handles (matching RFC 9641/9642 patterns) rather than inlining PEM blobs across service definitions, reducing secret sprawl and enabling zero-downtime rotation.
- **Registry-Driven Cipher Governance**: Maintaining cipher-suite allowlists in a dedicated, versioned catalog prevents deprecated TLS 1.2 suites from silently remaining enabled when upgrading services.

## 4. Verification & Contract Notes

- Strictly additive documentation supplement; no production code modified.
- Landing verification: confirm Markdown renders cleanly, all links resolve (`https://www.rfc-editor.org/info/rfc9645/`), and claims match RFC 9645.
