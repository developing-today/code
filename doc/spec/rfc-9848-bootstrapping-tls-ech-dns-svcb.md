# RFC 9848: Bootstrapping TLS Encrypted ClientHello with DNS Service Bindings

- **Document**: [RFC 9848](https://www.rfc-editor.org/info/rfc9848/)
- **Status**: Proposed Standard (March 2026)
- **Stream / Area / WG**: IETF / Security Area (SEC) / Transport Layer Security (TLS)
- **Authors**: B. Schwartz, M. Bishop, E. Nygren
- **Issue References**: Refs #21513, Refs #18437, Refs #20785

## 1. Scope and Overview

RFC 9848 defines the DNS Service Binding (`SVCB` / `HTTPS`, RFC 9460) parameter **`ech`** (`SvcParamKey` number `5`) as the primary bootstrap mechanism for delivering TLS Encrypted ClientHello (ECH, RFC 9849) configuration (`ECHConfigList`) to clients prior to initiating a TLS-based connection (TLS 1.3, DTLS 1.3, QUIC v1).

## 2. The `ech` SvcParam (Section 3 & IANA Section 9)

- **Registry**: `DNS SVCB Service Parameter Keys (SvcParamKeys)` (DNS Service Bindings group).
- **Number**: `5`, **Name**: `ech`, **Meaning**: `TLS Encrypted ClientHello Config`, **Change Controller**: IETF.
- **Wire Format**: Raw `ECHConfigList` (Section 4 of RFC 9849), including its redundant 2-octet length prefix.
- **Presentation Format**: Standard Base64 encoding (Section 4 of RFC 4648) of the `ECHConfigList`. To keep parsing simple, the presentation value **MUST NOT** contain escape sequences.

## 3. Server Deployment Requirements (Section 4)

- Publishers of an `ech` SvcParam **MUST** ensure that every IP address of `TargetName` corresponds to a server that either possesses the matching ECH private key or is authoritative (holds a valid certificate) for the `public_name` (enabling RFC 9849 retry recovery). Otherwise connections fail entirely.
- Servers **SHOULD** support an ECH-compatible protocol version (TLS 1.3, DTLS 1.3, or QUIC v1) to avoid retry round-trips.

## 4. Client Implementation Requirements (Section 5)

- **Disabling Fallback (Section 5.1)**: ECH-capable, SVCB-optional clients **MUST** switch to **SVCB-reliant** connection establishment if SVCB resolution succeeds and **all** alternative endpoints include an `ech` SvcParam. Falling back to a direct non-SVCB connection would strip ECH and leak SNI in cleartext.
- **ClientHello Construction (Section 5.2)**: Other SVCB parameters (such as `alpn`) and the target service SNI apply to the **inner** `ClientHello`; the **outer** `ClientHello` is governed strictly by the `ECHConfig`.
- **Performance & Ordering (Section 5.3)**: Clients MAY prefetch A/AAAA records in parallel with SVCB lookup, but ECH-capable clients **MUST NOT** emit any TLS `ClientHello` until SVCB resolution has completed.

## 5. Interaction with HTTP `Alt-Svc` (Section 6)

- Because `Alt-Svc` (RFC 7838) has no ECH parameter, an ECH connection is treated as consistent with an `Alt-Svc` header that omits ECH.
- Origins publishing `ech` in their `HTTPS` record **SHOULD** also publish an `HTTPS` record with `ech` for every `alt-authority` advertised via `Alt-Svc` so clients do not leak SNI to an alternative authority.
- When all `HTTPS` records for an `alt-authority` contain `ech`, clients **MUST** use SVCB-reliant behavior for that RRSet.

## 6. Deployment Patterns and Security Considerations (Sections 7-8)

- **Zone Patterns**: Supports simple apex+www records, heterogeneous server pools with distinct `ech` keys, aliasing-based CDNs (`HTTPS 0 pool.cdn.example.`), ECH-only zones (`mandatory=ech`), multi-CDN server-side selection, and encrypted DNS servers (`_dns` SVCB with `alpn=dot,doq,h3`).
- **Mixed RRSets**: Mixing RRs with and without `ech` in a single RRSet enables downgrade attacks and is **NOT RECOMMENDED**; if unavoidable during staged rollouts, `ech`-enabled RRs **SHOULD** have lower (more preferred) `SvcPriority`.
- **Residual Privacy Boundaries**: ECH hides SNI only within the client-facing server's anonymity set (`1/K` baseline; further narrowed by traffic analysis). Plaintext DNS still exposes the queried hostname unless encrypted DNS (DoH/DoT/DoQ) is used, and hostile resolvers or intermediaries blocking SVCB queries can attempt downgrade (clients should abandon connections when downgrade is detected per RFC 9460 Section 3.1).
