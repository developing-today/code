# Research Supplement: IETF RFC 9646 - Conveying a CSR in an SZTP Bootstrapping Request

- **Track / Cells**: Track B (`B880-B882`)
- **Batch**: `21513-b665` (`code-producer-seat`)
- **Primary Source**: IETF RFC 9646, _Conveying a Certificate Signing Request (CSR) in a Secure Zero-Touch Provisioning (SZTP) Bootstrapping Request_ (October 2024, Standards Track), https://www.rfc-editor.org/info/rfc9646/
- **References**: Refs #21513, Refs #18437, Refs #20785

## 1. Executive Summary

RFC 9646 extends the Secure Zero-Touch Provisioning (SZTP, RFC 8572) `get-bootstrapping-data` RPC so a newly booted device (SZTP-client) can convey an optional Certificate Signing Request (CSR) during initial bootstrapping and obtain a domain-specific operational identity certificate (such as an IEEE 802.1AR Local Device Identifier, LDevID) inside its onboarding response. To keep the exchange reusable beyond SZTP, RFC 9646 defines three standalone YANG 1.1 groupings independent of `ietf-sztp-csr`.

## 2. Core Protocol & Verification Mechanisms

1. **Three-Message Bootstrapping CSR Handshake**:
   - The SZTP-client advertises CSR capability/parameters (`csr-support`) when requesting bootstrapping data.
   - The SZTP-server returns `csr-info` specifying acceptable certificate formats, key algorithms, and subject constraints.
   - The SZTP-client generates or selects a key pair and submits the signed CSR; the server delivers the issued certificate via SZTP onboarding data (for example inside `configuration` or `pre-configuration-script`).
2. **Proof-of-Possession (PoP) Verification**:
   - Whether reusing a manufacturer-installed key (IDevID) or generating a fresh asymmetric key, the public key is embedded in the CSR and signed with the corresponding private key. The SZTP-server verifies the CSR signature to prove key possession.
3. **Proof-of-Origin (PoO) Verification**:
   - When reusing an IDevID private key, the server validates the IDevID certification path and checks that the CSR public key matches the IDevID key pair.
   - When generating a fresh key with CMP or CMC formats, authentication rides on protocol-level credentials (IDevID key or shared secret), allowing Registration Authority (RA) validation prior to CA issuance.

## 3. Design Implications for `developing-today/code`

- **Device Onboarding & Fleet Provisioning**: Zero-touch node enrollment in `fleet` and `id` should separate Proof-of-Possession (fresh key signature over the CSR) from Proof-of-Origin (hardware or factory attestation chain), preventing rogue key injection during initial bootstrap.
- **Server-Driven CSR Constraints**: Having the bootstrap server return `csr-info` (permitted key algorithms and subject templates) before the client generates a CSR avoids brittle hard-coded client crypto defaults and supports smoother algorithm migrations.
- **Transport-Agnostic Enrollment Schemas**: Mirroring RFC 9646's split between generic ZTP CSR groupings and SZTP-specific bindings keeps enrollment payloads reusable across HTTP, LAN pairing, and relay-assisted onboarding paths.

## 4. Verification & Contract Notes

- Strictly additive documentation supplement; no production code modified.
- Landing verification: confirm Markdown renders cleanly, all links resolve (`https://www.rfc-editor.org/info/rfc9646/`), and claims match RFC 9646.
