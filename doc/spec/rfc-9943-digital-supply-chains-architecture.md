# RFC 9943: An Architecture for Trustworthy and Transparent Digital Supply Chains

- **RFC:** [RFC 9943](https://www.rfc-editor.org/info/rfc9943/)
- **Title:** An Architecture for Trustworthy and Transparent Digital Supply Chains
- **Status:** Proposed Standard (IETF Standards Track)
- **Working Group / Area:** Supply Chain Integrity, Transparency, and Trust (SCITT) WG / Security Area (SEC)
- **Published:** June 2026
- **Authors:** H. Birkholz (Fraunhofer SIT), A. Delignat-Lavaud (Microsoft), C. Fournet (Microsoft), Y. Deshpande (ARM), S. Lasker
- **DOI:** `10.17487/RFC9943`
- **Tracking:** Refs #21513, Refs #18437, Refs #20785

## 1. Overview and Scope

RFC 9943 defines the **Supply Chain Integrity, Transparency, and Trust (SCITT)** architecture for content-agnostic, single-issuer signed statement transparency over digital supply chain artifacts (illustrated via Software Supply Chain use cases such as vulnerability disclosures, component promotion, and multi-tier automotive integration). Generalizing Certificate Transparency (RFC 9162), SCITT combines **COSE_Sign1** (STD 96 / RFC 9052), **CBOR** (STD 94 / RFC 8949), **CWT Claims in COSE Headers** (RFC 9597), and **COSE Receipts** (RFC 9942) to provide universally verifiable, offline-checkable proofs of registration.

## 2. Core Roles and Concepts (Sections 3 - 5)

- **Issuer:** Entity signing Statements about an **Artifact** into a **Signed Statement** (`#6.18(COSE_Sign1)`), binding metadata in the COSE Envelope.
- **Transparency Service (TS):** Evaluates Signed Statements against an explicit, transparent **Registration Policy**, records them in an append-only, non-equivocating, replayable **Verifiable Data Structure (VDS)**, and issues COSE **Receipts** (RFC 9942). Multi-tenant TSs may use distinct subdomain `iss` Claims.
- **Transparent Statement:** A Signed Statement augmented with one or more Receipts in its unprotected header (`receipts` label `394`). Remains a valid Signed Statement and can be registered across multiple independent TSs.
- **Relying Party / Auditor:** Relying Parties verify Receipts and/or Signed Statements before trusting an Artifact; Auditors replay the Statement Sequence to detect **Equivocation** and verify policy enforcement.

## 3. Normative Message Structures and Registration (Sections 5 - 7)

### 3.1 Protected and Unprotected Headers (CDDL, Section 6.1)

- **Mandatory Protected Header (`15: CWT_Claims`, RFC 9597):** MUST include `iss` (label `1`, Issuer Claim; 1-8192 char URI string when `x5t` or `x5chain` is present) and `sub` (label `2`, Subject Claim correlating multiple Statements about the same Artifact).
- **Key / Certificate Identification:** When using X.509, either `x5t` (`34`) or `x5chain` (`33`) in the protected header is REQUIRED to implement; `kid` (`4`) MUST be present when neither `x5t` nor `x5chain` is in the protected header; an unprotected `x5chain` (`33`) MAY accompany `x5t` or `kid`.
- **Payload Formats & Detached Signing:** Statement payloads are opaque to the TS, tagged via `content_type` (`3`), and may carry SBOMs (CoSWID RFC 9393, CycloneDX, SPDX, SWID), SLSA, or in-toto metadata. Large or sensitive Statements MAY use detached payloads (`payload: nil`) or sign payload hashes.
- **Registration Rules (Section 5.1 & Section 6.3):**
  - TS MUST verify the COSE signature and validate complete X.509 cert paths to registered trust anchors.
  - Registration Policies and trust anchors MUST themselves be registered on the VDS as Signed Statements; TS MUST apply the most recently committed policy and support at least one bootstrapping method (preconfigured, initial Registration Policy statement, or authenticated out-of-band interface).
  - Before appending to the Statement Sequence, the Signed Statement's unprotected header MUST be set to an empty map `{}`.
  - TS MUST ensure the Signed Statement is registered in the VDS before releasing its Receipt.

### 3.2 Validation (Section 7.1)

Relying Parties MUST verify COSE signatures per RFC 9052 Section 4.4 and trust at least one Receipt Issuer's verification key/certificate; they MAY accept a single trusted Receipt without re-verifying the Issuer's Signed Statement or unknown VDSs.

## 4. Security, Privacy, and IANA Considerations (Sections 8 - 10)

- **Threat Model & Key Hygiene:** Decentralized multi-TS operation avoids single-point trust; registration proves authenticity and transparency, not factual accuracy (superseded statements reuse the same `iss` and `sub`). Issuers and TSs MUST separate key purposes and rotate keys per cryptoperiod.
- **Privacy:** Issuers must vet Statements for PII before submission; TSs may store hashes in the VDS while keeping artifacts in Adjacent Services (noting timing/order metadata correlation risks).
- **IANA Registrations (Section 10):**

| Media Type                         | File Extension | CoAP Content-Format ID | Reference                  |
| ---------------------------------- | -------------- | ---------------------- | -------------------------- |
| `application/scitt-statement+cose` | `.scitt`       | `277`                  | RFC 9943, Section 6 & 10.1 |
| `application/scitt-receipt+cose`   | `.receipt`     | `278`                  | RFC 9943, Section 7 & 10.2 |
