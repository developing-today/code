# RFC 9538: CDNI Delegation Using the Automated Certificate Management Environment (ACME)

- **Status:** Proposed Standard (February 2024)
- **Working Group / Area:** CDNI / Web and Internet Transport (WIT)
- **Authors:** F. Fieau (Ed.), E. Stephan, S. Mishra
- **DOI:** `10.17487/RFC9538`
- **Canonical Source:** https://www.rfc-editor.org/info/rfc9538/
- **Extends:** RFC 8006 (CDNI Metadata), RFC 8008 (CDNI FCI), RFC 9115 (ACME Delegation Profile)
- **Related Standards:** RFC 7336 (CDNI Framework), RFC 8739 (ACME STAR Certificates), RFC 9325 (TLS BCP 195), RFC 9460 (SVCB/HTTPS RRs)

## 1. Overview & Motivation

When an upstream CDN (uCDN) delegates HTTPS content delivery to a downstream CDN (dCDN) using DNS-based redirection (RFC 7336), the dCDN must present a valid X.509 certificate bound to the Content Provider's domain name. Sharing private keys between CDNs creates operational and security risks.

RFC 9538 defines CDNI Footprint & Capabilities Advertisement (FCI) and Metadata Interface (MI) objects that leverage the ACME delegation profile (RFC 9115) -- supporting both Short-Term, Automatically Renewed (STAR, RFC 8739) certificates and long-term non-STAR delegated certificates -- so the uCDN retains revocation control without sharing private key material.

## 2. FCI Capability Advertisement (Section 2)

A dCDN advertises support for ACME delegation to a uCDN via the FCI `FCI.Metadata` capability object (RFC 8008) by listing `"ACMEDelegationMethod"` in the `metadata` array:

```json
{
  "capabilities": [
    {
      "capability-type": "FCI.Metadata",
      "capability-value": {
        "metadata": ["ACMEDelegationMethod"]
      },
      "footprints": ["Footprint objects"]
    }
  ]
}
```

## 3. `ACMEDelegationMethod` Metadata Object (Section 3.1)

The uCDN bootstraps delegation for a dCDN by publishing a `MI.ACMEDelegationMethod` generic metadata object. The dCDN distinguishes STAR vs. non-STAR delegation solely by the **presence or absence of the `lifetime` property**.

| Property          | Type                              | Mandatory                                        | Semantics                                                                                                                                                  |
| ----------------- | --------------------------------- | ------------------------------------------------ | ---------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `acme-delegation` | String (HTTPS URL)                | Yes                                              | URL pointing to an ACME delegation object (RFC 9115 Section 2.3.1.3) for the dCDN account on the uCDN ACME server. MUST use the `https` scheme.            |
| `time-window`     | `TimeWindow` (RFC 8006 Sec 4.3.4) | Yes                                              | Validity window (`start`, `end` Unix timestamps). For STAR: certificate `start-date` and `end-date`. For non-STAR: certificate `notBefore` and `notAfter`. |
| `lifetime`        | Integer                           | Conditional (Yes for STAR; omitted for non-STAR) | STAR certificate lifetime per RFC 8739 Section 3.1.1. Its presence explicitly selects STAR delegation.                                                     |
| `lifetime-adjust` | Integer                           | No                                               | Optional STAR `lifetime-adjust` attribute per RFC 8739 Section 3.1.1.                                                                                      |

### 3.1 STAR Delegation Example

```json
{
  "generic-metadata-type": "MI.ACMEDelegationMethod",
  "generic-metadata-value": {
    "acme-delegation": "https://acme.ucdn.example/delegation/ogfr",
    "time-window": {
      "start": 1665417434,
      "end": 1665676634
    },
    "lifetime": 345600,
    "lifetime-adjust": 259200
  }
}
```

### 3.2 Non-STAR Delegation Example

```json
{
  "generic-metadata-type": "MI.ACMEDelegationMethod",
  "generic-metadata-value": {
    "acme-delegation": "https://acme.ucdn.example/delegation/wSi5",
    "time-window": {
      "start": 1570982234,
      "end": 1665417434
    }
  }
}
```

### 3.3 DNS Mapping Note

Per RFC 9115 Section 2.3.1.3, the underlying ACME delegation object currently expresses DNS mappings only via `CNAME` records; future updates to RFC 9115 may add `SVCB`/`HTTPS` mappings (RFC 9460).

## 4. Security Considerations (Section 5)

- **ACME Account Protection:** Protecting the dCDN's ACME account key is critical; it authorizes all delegation operations over ACME, and the `acme-delegation` resource is accessible exclusively to the account-key holder via `POST-as-GET` (RFC 9115 Section 2.3.1.2).
- **CDNI Interface Security:** Implementers MUST follow MI authentication/confidentiality rules (RFC 8006 Section 8) and FCI security requirements (RFC 8008 Section 7).
- **TLS Guidance:** TLS usage across CDNI and ACME channels MUST adhere to BCP 195 (RFC 9325).

## 5. IANA Considerations (Section 4)

Registered in the IANA `CDNI Payload Types` registry:

| Payload Type              | Interface | Reference |
| ------------------------- | --------- | --------- |
| `MI.ACMEDelegationMethod` | `MI/FCI`  | RFC 9538  |
