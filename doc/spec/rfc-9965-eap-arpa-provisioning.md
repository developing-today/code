# RFC 9965: The eap.arpa. Domain and Extensible Authentication Protocol (EAP) Provisioning

- **RFC:** [RFC 9965](https://www.rfc-editor.org/info/rfc9965/)
- **DOI:** `10.17487/RFC9965`
- **Status:** Proposed Standard (IETF Standards Track)
- **Updates:** RFC 5216, RFC 9140, RFC 9190
- **Working Group / Area:** EMU WG / Security Area (SEC)
- **Published:** May 2026
- **Author:** A. DeKok (InkBridge Networks)
- **Tracking:** `Refs #21513`, `Refs #18437`, `Refs #20785`

## 1. Scope and Overview

RFC 9965 defines the `eap.arpa.` special-use domain and **EAP Provisioning Identifiers (EPIs)** so unauthenticated Extensible Authentication Protocol (EAP) peers can request limited network access for credential provisioning -- either via a captive portal (RFC 8952) or in-band via EAP/TEAP (RFC 9930). It establishes uniform syntax, peer/server protocol behavior, network containment rules, updates to EAP-TLS and EAP-NOOB, and a new IANA registry.

## 2. EPI Format and Sub-Realm Delegation (Sections 3.2-3.3)

An EPI is a strict subset of the Network Access Identifier (NAI, RFC 7542) rooted under `eap.arpa`:

- **Case and Length:** Lowercase, treated case-insensitively; ideally `<= 63` octets and never exceeding `253` octets (RADIUS RFC 2865 attribute limit).
- **Username Component:** MAY be empty (e.g., `@noob.eap.arpa`) or a fixed method-defined string (e.g., `portal@tls.eap.arpa`). MUST NOT be `"anonymous"`.
- **Implicit `v.` Vendor / SDO / Experimental Delegation:** Realms under `v.` (such as `example.com.v.tls.eap.arpa` or `emu.ietf.org.v.eap.arpa`) permit self-assignment by domain holders without IANA registration. Organizations SHOULD avoid `v.` self-assignment unless they expect to retain control of the underlying domain for the lifetime of deployed devices.

## 3. Peer, Server, and RADIUS/DNS Operation (Sections 3.4-3.5, 3.7)

- **EPI Selection:** Peers select an EPI according to the configured provisioning method, not via free-text user input.
- **Retry Rate-Limiting:** Peers MUST apply jitter and exponential backoff (attempting no more than once every few minutes during active retries, and extending retry intervals to 1 day through 1 month after receiving an EAP Nak).
- **No EAP Method Negotiation on EPIs:** Because each EPI binds to a specific provisioning method, servers MUST NOT offer alternative EAP methods; a server Nak MUST contain only EAP method type `0` (no alternative), and peers MUST ignore any method list present in a Nak.
- **Error Handling:**
  - Malformed EPI -> EAP Failure.
  - Unrecognized EPI or disallowed EAP method -> EAP Nak with type `0`.
- **DNS Non-Resolution:** RADIUS servers implementing dynamic discovery (RFC 7585) **MUST NOT** query DNS for `eap.arpa.`. DNS servers receiving queries for `eap.arpa.` SHOULD return `NXDOMAIN`.

## 4. Network Containment and Server Authentication (Sections 3.4.2, 4.1, 7)

- **Mandatory Isolation:** Servers MUST treat peers authenticating with an EPI as untrusted and confine them to a strictly allowlisted provisioning network:
  - Block general recursive DNS resolvers to prevent DNS tunneling.
  - Prevent peer-to-peer communication.
  - Apply network policy filters (e.g., RADIUS `Filter-Id`).
  - Enforce session duration caps, data-volume limits, concurrent peer caps, and request rate limits.
- **Mandatory Server Authentication:** Every provisioning workflow MUST authenticate the provisioning server -- either at the EAP/TLS layer or via HTTPS after limited network access is granted. Server certificate validation inside EAP may be relaxed ONLY when the provisioned credentials or configuration data are authenticated by an outer/subsequent protocol.

## 5. Updates to Existing EAP Methods (Sections 4.2-4.3)

| Updated RFC(s)     | Method     | EPI Change                                     | Operational Rule                                                                                                                           |
| :----------------- | :--------- | :--------------------------------------------- | :----------------------------------------------------------------------------------------------------------------------------------------- |
| RFC 5216, RFC 9190 | `EAP-TLS`  | Adds `portal@tls.eap.arpa`                     | Peer-unauthenticated EAP-TLS with server authentication (not a well-known PSK) leading to a captive portal                                 |
| RFC 9140           | `EAP-NOOB` | Replaces `eap-noob.arpa` with `@noob.eap.arpa` | Deprecates `eap-noob.arpa`; peers try `@noob.eap.arpa` first; servers RECOMMENDED to accept both `noob@eap-noob.arpa` and `@noob.eap.arpa` |

## 6. IANA Actions (Section 5)

- **`.ARPA Zone Management`:** Deprecates `eap-noob.arpa`, registers `eap.arpa`, and instructs IANA to refuse future direct `.arpa` allocations for EAP.
- **`Special-Use Domain Names` (RFC 6761):** Adds `eap.arpa.`.
- **`EAP Provisioning Identifiers` Registry:** New registry with Expert Review policy, 30-day EMU WG review period, and requirement that the associated EAP Method Type MUST export both MSK and EMSK. Initial registrations:
  - `@noob.eap.arpa` -> `EAP-NOOB`
  - `portal@tls.eap.arpa` -> `EAP-TLS`

## 7. Conformance Checklist

- [ ] Reject EPIs using `"anonymous"` as the username or exceeding 253 octets.
- [ ] Suppress DNS lookups for `*.eap.arpa.` in RFC 7585 RADIUS discovery paths.
- [ ] Return EAP Failure for malformed EPIs and EAP Nak (type `0` only) for unrecognized EPIs or mismatched methods.
- [ ] Enforce allowlist-only containment (no recursive DNS, no peer-to-peer traffic, bounded session/data/concurrency limits) on all EPI sessions.
- [ ] Support `@noob.eap.arpa` (with backward-compatible acceptance of `noob@eap-noob.arpa` on servers) and `portal@tls.eap.arpa`.
