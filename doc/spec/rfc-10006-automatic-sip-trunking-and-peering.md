# RFC 10006: Automatic SIP Trunking and Peering

## Metadata

- **RFC:** 10006
- **Title:** Automatic SIP Trunking and Peering
- **Status:** Proposed Standard (IETF Standards Track)
- **Working Group / Area:** Automatic SIP trunking And Peering (ASAP) WG / Applications and Real-Time Area (ART)
- **Published:** August 2026
- **DOI:** 10.17487/RFC10006
- **Authors:** K. Inamdar, S. Narayanan, C. Jennings (Cisco Systems)
- **Canonical URL:** https://www.rfc-editor.org/info/rfc10006/

## 1. Scope and Reference Architecture (Sections 1, 3)

RFC 10006 defines the Automatic SIP Trunking and Peering (ASAP) framework, enabling an enterprise edge element (typically a Session Border Controller / B2BUA per RFC 7092) to solicit a machine-readable JSON **Capability Set Document** from a SIP Service Provider (SSP / ITSP) Capability Server over HTTPS. The capability set encodes signaling, media, transport, and security characteristics modeled in YANG 1.1 so enterprise networks can automatically generate trunking configurations.

When calls traverse a transit SSP between the enterprise and terminating SSP, the capability set advertised to the enterprise MUST intersect capabilities with the transit provider (omitting unsupported codecs or SIP extensions such as RFC 3262 `100rel`).

## 2. HTTP Transport, Discovery, and Authentication (Sections 4-5)

- **Method & Media Type:** Enterprise SBC issues an HTTP `GET` (RFC 9110); the Capability Server **MUST** return JSON with `Content-Type: application/json` (no content negotiation).
- **TLS & URI Scheme:** Both client and Capability Server **MUST** support TLS 1.2 (RFC 5246) or TLS 1.3 (RFC 8446) -- or QUIC/TLS for HTTP/3 (RFC 9114) -- and the `https` URI scheme.
- **Client Authentication:** **OAuth 2.0 (RFC 6749) MUST** be used to authenticate the enterprise client (authorization code grant or other provider-supported grant types) and return a per-enterprise capability document.
- **Target Discovery:** Configured manually (CLI/GUI) or discovered dynamically via **WebFinger (RFC 7033)** using the `sip-trunking-capability` link relation (RFC 9409) (`GET /.well-known/webfinger?resource=...&rel=sipTrunkingCapability`).
- **Status Codes:** `200 OK` with JSON body on success; `400 Bad Request` for malformed requests; `403 Forbidden` for invalid/unauthorized OAuth tokens; `3xx` redirects SHOULD include a `Location` header and be handled per RFC 9110.
- **Update Polling (Sec 5):** Recommended polling interval is **every 24 hours**, optionally using RFC 9110 HTTP conditional requests (preconditions) to avoid redundant transfers.

## 3. YANG Data Model (`ietf-sip-auto-peering`, Section 7)

Module: `ietf-sip-auto-peering@2026-06-15.yang` (YANG 1.1, namespace `urn:ietf:params:xml:ns:yang:ietf-sip-auto-peering`, prefix `sipap`). Read-only root container `sip-auto-peering` (`config false`):

| Subtree          | Key Leaf / List Nodes                                                                                                                                                                                                                   | Purpose                                                                                       |
| ---------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------- |
| `variant`        | `identityref` (`v1-0`, mandatory)                                                                                                                                                                                                       | Schema version identifier                                                                     |
| `revision`       | `not-before` (`yang:date-and-time`, mandatory), `location` (`inet:uri`, mandatory)                                                                                                                                                      | Scheduled activation time and URL of next capability document revision                        |
| `transport-info` | `transport` (`udp`, `tcp`), `registrar` (max 3), `realm` (`name`, `username`, `password` as `ianach:crypt-hash`), `call-control` (max 3), `dns-server` (max 2), `outbound-proxy`                                                        | SIP signaling endpoints, DNS NAPTR/SRV fallback servers, and digest realm credentials         |
| `call-spec`      | `early-media`, `signaling-forking`, `supported-method` (14 SIP methods), `caller-id` (`e164-format`, `preferred-method`: `p-asserted-identity`/`from`), `number-range` (`type`: `range`/`collection`/`reference`, `count`, `value`)     | Call handling rules, caller-ID normalization, and DID allocation (inline or by URL reference) |
| `media`          | `media-type-audio` (`pcmu`, `pcma`, `opus`, `g722`, `g729`; ordered by preference with `rate`, `ptime`, `parameter`), `fax` (`t38`, `pass-through`), `rtp` (`rtp-trigger`, `symmetric-rtp`), `rtcp` (`symmetric-rtcp`, `rtcp-feedback`) | Audio codec preference, fax relay/passthrough, media latching, and RTP/AVPF feedback          |
| `dtmf`           | `payload-number` (`96..127`), `iteration` (`true` = RFC 4733, `false` = RFC 2833)                                                                                                                                                       | Named Telephony Events DTMF relay                                                             |
| `security`       | `signaling` (`secure`, `version` via `ietf-tls-common`), `media-security` (`sdes`, `dtls-srtp`), `certificate-location` (PEM chain URL), `secure-telephony-identity` (`stir-compliance`, `certificate-delegation`, `acme-directory`)    | SIP/TLS, SRTP key management, trust chains, and STIR / ACME delegate certificates (RFC 8555)  |
| `extension`      | `leaf-list` of `iana-sip-option-tags:sip-option-tag`                                                                                                                                                                                    | Supported SIP option tags                                                                     |

Vendors and SSPs extend the model via standard YANG `augment "/sipap:sip-auto-peering"` modules (Section 7.3).

## 4. IANA and Security Considerations (Sections 10-11)

- **IANA XML & YANG Registrations (Sec 10):**
  - Registers XML namespaces `urn:ietf:params:xml:ns:yang:ietf-sip-auto-peering` and `urn:ietf:params:xml:ns:yang:iana-sip-option-tags`.
  - Registers `ietf-sip-auto-peering` (prefix `sipap`, not IANA-maintained) and the new IANA-maintained YANG module `iana-sip-option-tags` (prefix `sip-option-tags`), synchronized automatically whenever the IANA SIP `Option Tags` registry changes.
- **Security (Sec 11):**
  - Protect OAuth 2.0 credentials against theft (leaked credentials enable toll fraud / unauthorized trunk impersonation).
  - Strictly enforce HTTPS for all Capability Server requests.
  - Sensitive read-only YANG subtrees requiring strict access control: `registrar`, `realm` (contains hashed trunk credentials), `call-control`, `outbound-proxy`, and `number-range` (customer DID allocations).
