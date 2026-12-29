# Research Supplement: IETF RFC 9684 - YANG Data Model for Challenge-Response-Based Remote Attestation (CHARRA) Using TPMs

- **Batch / Track / Cells**: `21513-b672` | Track C | `C889-C891`
- **Primary Source**: [IETF RFC 9684](https://www.rfc-editor.org/info/rfc9684/) (Proposed Standard, December 2024, DOI `10.17487/RFC9684`)
- **Authors / WG**: H. Birkholz, M. Eckel, S. Bhandari, E. Voit, B. Sulzen, L. Xia, T. Laffey, G. C. Fedorkow; RATS Working Group, Security Area
- **Related Specifications**: RFC 9683 (TPM Remote Integrity Verification), RFC 8348 (YANG Hardware), RFC 9642 (YANG Keystore), RFC 8341 (NACM)
- **Tracking**: Refs #21513, Refs #18437, Refs #20785

## 1. Module Architecture and Imports

IETF RFC 9684 standardizes two YANG 1.1 modules that operationalize Challenge-Response-Based Remote Attestation (CHARRA) over NETCONF and RESTCONF:

| Module                        | Revision     | Prefix | Namespace / Scope                                                                                                |
| ----------------------------- | ------------ | ------ | ---------------------------------------------------------------------------------------------------------------- |
| `ietf-tpm-remote-attestation` | `2024-12-05` | `tpm`  | `urn:ietf:params:xml:ns:yang:ietf-tpm-remote-attestation`; RPCs and `/rats-support-structures` state/config tree |
| `ietf-tcg-algs`               | `2024-12-05` | `taa`  | Encodes TCG Algorithm Registry Table 3 (Rev 1.34) with `tpm12` and `tpm20` feature flags                         |

`ietf-tpm-remote-attestation` imports `ietf-yang-types`, `ietf-hardware` (RFC 8348), `ietf-keystore` (RFC 9642), and `ietf-tcg-algs`. Optional YANG `feature` flags allow implementations to advertise capabilities cleanly:

- `mtpm`: Multi-TPM composite devices (e.g., chassis routers with independent supervisor and line-card TPMs).
- `bios`: Support for BIOS/UEFI firmware measurement event logs.
- `ima`: Support for Linux Integrity Measurement Architecture (IMA) runtime logs.
- `netequip_boot`: Support for network-equipment-specific boot log formats.

## 2. Standard RPC Surface

RFC 9684 defines three RPCs for challenge-response evidence collection and bounded log retrieval:

1. **`tpm12-challenge-response-attestation`**: Accepts a nonce, target TPM identifier(s), and PCR selection for TPM 1.2 devices; returns signed `TPM_Quote` structures and associated attestation certificate metadata.
2. **`tpm20-challenge-response-attestation`**: Accepts a fresh nonce, PCR bank/hash algorithm selections (`taa` identities), and target TPMs; returns raw `TPM2_Quote` (`quote-data`, `quote-signature`) plus optional `unsigned-pcr-values` enabling fast incremental verification before full log replay.
3. **`log-retrieval`**: Retrieves BIOS, IMA, or network-equipment boot event logs incrementally using cursors (`last-entry-value`, `last-index-number`, or `timestamp`) and bounded page sizes (`log-entry-quantity`) to prevent unbounded memory or bandwidth exhaustion.

## 3. Data Tree and Support Structures

Under the top-level `/rats-support-structures` container, RFC 9684 models:

- **`compute-nodes`**: Maps logical compute blades or line cards to hardware inventory entries (`ietf-hardware`).
- **`tpms`**: Lists each TPM instance, its firmware/manufacturer metadata, active PCR banks, and certificate chains (Endorsement Key `EK`, Initial Attestation Key `IAK`, Local Attestation Key `LAK`) linked with `ietf-keystore`.
- **`attester-supported-algos`**: Exposes supported TCG hash and signature algorithms so Verifiers can select compatible PCR banks before issuing a quote challenge.

## 4. Security and Access Control Requirements

- **Transport Protection**: All RPCs and state reads MUST run over authenticated, encrypted NETCONF (SSH/TLS) or RESTCONF (TLS) sessions.
- **NACM Hardening (RFC 8341)**: RFC 9684 mandates strict Network Configuration Access Control Model (NACM) policies with a default `deny-all` posture on attestation RPCs and `/rats-support-structures`. Unrestricted access would allow unprivileged observers to fingerprint exact firmware/OS patch levels via event logs or mount CPU/bandwidth denial-of-service attacks through repeated `tpm20-challenge-response-attestation` or `log-retrieval` calls.

### Relevance to `developing-today/code`

- Provides a concrete schema pattern for fleet attestation APIs: separate cryptographic quote RPCs from cursor-paginated `log-retrieval` (`last-index-number` + `log-entry-quantity`), support multi-TPM composite nodes (`mtpm`), and gate log access behind explicit least-privilege authorization.
