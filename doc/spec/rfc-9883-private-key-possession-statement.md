# RFC 9883: An Attribute for Statement of Possession of a Private Key

- **Identifier:** RFC 9883
- **Status:** Proposed Standard
- **Published:** October 2025
- **Working Group / Area:** LAMPS WG / SEC Area
- **Author:** R. Housley
- **DOI:** `10.17487/RFC9883`
- **Canonical Reference:** https://www.rfc-editor.org/info/rfc9883/
- **Tracking:** Refs #21513, Refs #18437, Refs #20785

## 1. Scope and Purpose

RFC 9883 defines the `privateKeyPossessionStatement` attribute for Certificate Signing Requests (CSRs) formatted with PKCS #10 (RFC 2986) or the Certificate Request Message Format (CRMF, RFC 4211). It enables a subject requesting a certificate for a key-establishment public key (such as ML-KEM or ECDH) -- which cannot directly generate a digital signature over the CSR -- to assert possession of the corresponding private key by signing the CSR with a previously issued signature certificate held by the same subject. This provides a lightweight, non-interactive alternative when RFC 6955 Diffie-Hellman Proof-of-Possession (POP) or encrypted-certificate challenge flows do not apply.

## 2. Object Identifier and ASN.1 Syntax

The attribute is identified by the OID `id-at-statementOfPossession` (`1.3.6.1.4.1.22112.2.1`), which is also aliased as a CRMF registration control `regCtrl-privateKeyPossessionStatement` (`id-regCtrl-statementOfPossession` = `1.3.6.1.4.1.22112.2.1`):

```asn1
id-at-statementOfPossession OBJECT IDENTIFIER ::= {
    1 3 6 1 4 1 22112 2 1 }

privateKeyPossessionStatement ATTRIBUTE ::= {
    TYPE PrivateKeyPossessionStatement
    IDENTIFIED BY id-at-statementOfPossession }

PrivateKeyPossessionStatement ::= SEQUENCE {
    signer  IssuerAndSerialNumber,
    cert    Certificate OPTIONAL }
```

- **`signer` (`IssuerAndSerialNumber`):** Identifies the subject's previously issued signature certificate (from RFC 5652) whose private key was used to sign the CSR.
- **`cert` (`Certificate`, OPTIONAL):** Optionally embeds the signature certificate directly so the Certification Authority (CA) does not need to retrieve it out of band.
- **Cardinality:** A CSR MUST contain at most one `privateKeyPossessionStatement` attribute, and that attribute MUST contain a single `PrivateKeyPossessionStatement` value.

## 3. CSR Construction (PKCS #10 and CRMF)

1. **Subject Public Key:** The CSR's `subjectPublicKeyInfo` (PKCS #10) or `CertTemplate.publicKey` (CRMF) contains the new key-establishment public key (e.g., ML-KEM or ECDH).
2. **Attribute / Control Inclusion:** The requester includes `privateKeyPossessionStatement` in `CertificationRequestInfo.attributes` (PKCS #10) or `regCtrl-privateKeyPossessionStatement` in `CertRequest.controls` (CRMF), referencing the subject's active signature certificate.
3. **CSR Signature:** The requester signs the CSR (PKCS #10 `CertificationRequest.signature` or CRMF `popo.signature`) using the private key corresponding to the signature certificate identified by `signer`.

## 4. CA Verification Procedure

Upon receiving a CSR containing `privateKeyPossessionStatement`, the CA MUST execute all of the following checks before issuing the certificate:

1. **Locate Signature Certificate:** Obtain the signature certificate identified by `signer` (using the optional embedded `cert` if present, or local CA storage/directory lookup) and verify that `signer` matches its issuer and serial number.
2. **Path Validation (RFC 5280 Section 6):** Perform full X.509 certification path validation on the signature certificate, confirming it is valid, unexpired, unrevoked, authorized for signing, and chains to a trust anchor acceptable under the CA's Certificate Policy.
3. **CSR Signature Verification:** Validate the CSR signature using the public key in the validated signature certificate.
4. **Subject / Identity Consistency:** Verify that the requested subject identity (`subject` DN and/or `subjectAltName` extensions) matches the identity in the signature certificate. If there is a mismatch that cannot be resolved under the CA's Certificate Policy, the CA MUST reject the CSR.
5. **Key-Establishment Policy Check:** Confirm that the requested certificate is for a key-establishment key (and NOT a signature key).

## 5. Security Considerations

- **Prohibition for Signature Certificates:** `privateKeyPossessionStatement` MUST NOT be used to obtain a signature certificate; signature keys MUST prove possession directly by signing the CSR with the requested key itself.
- **Revocation Coupling:** Because the statement relies on the trustworthiness of the existing signature private key, if that signature certificate is later revoked due to key compromise, the CA SHOULD also revoke any key-establishment certificates issued on the strength of statements signed by that compromised key.
- **Cryptographic Strength Alignment:** The signature key pair used to sign the possession statement SHOULD provide at least as much cryptographic security strength (including post-quantum strength where applicable) as the key-establishment key pair being certified.
- **Statement vs. Cryptographic POP:** This mechanism provides an authenticated attestation of possession by an already-identified subject rather than a mathematical zero-knowledge proof of private-key knowledge; CAs must decide in their Certificate Policy whether this level of assurance suffices for key-establishment issuance.

## 6. IANA Registrations

- **SMI Security for PKIX Module Identifier Registry (`1.3.6.1.5.5.7.0`):** Assigned value `118` for `id-mod-private-key-possession-stmt-2025`.
