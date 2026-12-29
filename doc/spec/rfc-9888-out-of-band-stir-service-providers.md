# RFC 9888: Out-of-Band STIR for Service Providers

- **Status:** Proposed Standard (June 2026)
- **IETF Stream / WG / Area:** IETF / STIR Working Group / ART Area
- **Author:** J. Peterson
- **DOI:** `10.17487/RFC9888`
- **Canonical Reference:** <https://www.rfc-editor.org/info/rfc9888/>
- **Related Standards:** RFC 8224 (STIR), RFC 8225 (PASSporT), RFC 8226 (STIR Certificates / `TNAuthList`), RFC 8588 (`origid`), RFC 8816 (Out-of-Band STIR / CPS), RFC 9060 (Delegate Certificates), RFC 9110 (HTTP Semantics), RFC 9325 (TLS Recommendations), RFC 7258 (Pervasive Monitoring)

## 1. Purpose and Scope

RFC 9888 defines a service-provider deployment model for Out-of-Band Secure Telephone Identity Revisited (OOB STIR) that conveys PASSporT objects (RFC 8225) through Call Placement Services (CPS, RFC 8816) whenever end-to-end in-band SIP signaling cannot carry the `Identity` header -- for example across PSTN gateways, legacy non-IP interconnects, or transit carriers that strip SIP headers.

In the general RFC 8816 model, end-user endpoints may seek to hide caller and callee identities from a third-party CPS. In the service-provider model defined by RFC 9888, the terminating telephone service provider (or a contracted CPS operator acting on its behalf) already receives call signaling for its served telephone numbers. Consequently, concealing caller and callee identities from the terminating CPS is omitted, simplifying discovery, storage, and retrieval.

## 2. Architecture and Actors

1. **Out-of-Band Authentication Service (OOB-AS):** Operated by or on behalf of the originating service provider. Signs a PASSporT using its STIR credential (RFC 8226), discovers the terminating provider's CPS URI from CPS Advertisements, and submits the PASSporT to that CPS over TLS.
2. **Call Placement Service (CPS):** Operated by or contracted for the terminating service provider (including multi-provider CPS deployments). Accepts PASSporT submissions via the RFC 8816 Section 9 REST interface, stores them briefly without requiring encryption at rest, and serves them to authorized verification services.
3. **Out-of-Band Verification Service (OOB-VS):** Operated by the terminating service provider. Retrieves PASSporTs corresponding to incoming calls from its CPS via REST pull (or optional push/subscription) and validates signatures against the originating STIR certificate chain.
4. **Gateways (Section 7):** Interconnect gateways bridging in-band SIP INVITEs and legacy PSTN or OOB-VS-only providers. Gateways MAY be issued delegate certificates (RFC 9060) so they can authenticate or verify on behalf of served number ranges when transitioning between in-band and out-of-band STIR domains.

## 3. CPS Advertisements (Section 4)

Terminating service providers advertise which CPS endpoint serves their telephone numbers or Service Provider Codes (SPCs) using a **CPS Advertisement** JSON object.

### 3.1 Key Encoding (`TNAuthList` `TNEntry` Mapping)

Each JSON member maps a hyphen-separated string encoding an RFC 8226 `TNAuthList` `TNEntry` to a CPS `https://` URI (RFC 9110 Section 4.2.2):

| `TNEntry` Choice            | Prefix | Key Format             | Example                                            |
| :-------------------------- | :----: | :--------------------- | :------------------------------------------------- |
| Service Provider Code (SPC) |  `0`   | `0-<spc>`              | `"0-1234": "https://cps.example.net/v1"`           |
| Telephone Number Range      |  `1`   | `1-<start-tn>-<count>` | `"1-15714341000-99": "https://cps.example.net/v1"` |
| Single Telephone Number     |  `2`   | `2-<tn>`               | `"2-15714341000": "https://cps.example.net/v1"`    |

### 3.2 Authentication and Distribution

- CPS Advertisements MUST be authenticated so an OOB-AS can verify authority over the advertised SPC or TN entries.
- Advertisements may be signed with a STIR credential (RFC 8226) whose `TNAuthList` covers the advertised entries, or carried directly within a STIR certificate field.
- When an SPC key (`0-<spc>`) is used, operational ecosystems must maintain an authoritative SPC-to-TN authorization mapping so originating OOB-AS instances resolve destination TNs to the correct SPC entry.

## 4. PASSporT Submission (Section 5)

- **Transport Security:** The OOB-AS MUST connect to the CPS over TLS (REQUIRED).
- **Client Authentication:** The OOB-AS SHOULD authenticate using mutual TLS (mTLS, following RFC 9325) presenting its STIR credential. Authenticating submitters mitigates CPS flooding, unauthenticated storage exhaustion, and replay abuse.
- **Submission Protocol:** The OOB-AS MUST submit PASSporTs using the RFC 8816 Section 9 REST interface.
- **Storage and Retention:** Because the CPS is operated by or on behalf of the terminating provider, PASSporTs do not require encryption at rest at the CPS. A CPS MUST NOT retain submitted PASSporTs longer than the STIR freshness interval (maximum 60 seconds).

## 5. PASSporT Retrieval (Section 6)

- **Mandatory Pull Interface:** A CPS MUST support the RFC 8816 Section 9 REST pull interface for OOB-VS retrieval.
- **Optional Push/Subscription:** A CPS MAY additionally support push or subscription delivery to reduce call-setup verification latency.
- **Multi-Provider Authorization:** A CPS serving multiple terminating providers MUST inspect the PASSporT `dest` element and authorize each retrieving OOB-VS against the `TNAuthList` in the OOB-VS's STIR credential (via mTLS or a signed authorization token) before releasing the PASSporT.

## 6. Gateway Interworking (Section 7)

- Interconnect gateways translating between SIP and non-IP PSTN trunks may act as OOB-AS (extracting or generating PASSporTs for out-of-band submission when leaving IP) or OOB-VS (retrieving PASSporTs from the CPS when re-entering IP).
- Gateways MAY receive delegate certificates (RFC 9060) scoped to the numbers or trunks they serve to sign or authenticate CPS interactions without holding the carrier's root SPC credential.

## 7. Security, Privacy, and IANA Considerations

- **Pervasive Monitoring and Data Collection:** Centralizing call metadata in a multi-provider CPS introduces aggregation risk (RFC 7258). Short retention (at most 60 seconds) and strict `dest`-based access control limit exposure.
- **PASSporT Extensions:** Extension claims such as `origid` (RFC 8588) may carry provider-internal identifiers across OOB hops; operators should evaluate privacy and disclosure policies for extension claims stored transiently at third-party-operated CPS instances.
- **SPC-to-TN Mapping Integrity:** Tampering with SPC-to-TN resolution can redirect PASSporT submissions to an unauthorized CPS or cause verification failures.
- **IANA Considerations:** RFC 9888 defines **no IANA actions**.

## 8. Conformance Checklist

- [ ] Parse and validate CPS Advertisement JSON keys (`0-<spc>`, `1-<start>-<count>`, `2-<tn>`) and `https://` target URIs.
- [ ] Enforce TLS on all OOB-AS to CPS submissions and support mTLS with RFC 8226 STIR credentials.
- [ ] Submit and retrieve PASSporTs via the RFC 8816 Section 9 REST interface.
- [ ] Enforce PASSporT TTL expiration at or below the 60-second freshness window.
- [ ] Authorize multi-provider OOB-VS retrieval against PASSporT `dest` and credential `TNAuthList`.
- [ ] Support RFC 9060 delegate certificates for PSTN/SIP gateway interworking.
