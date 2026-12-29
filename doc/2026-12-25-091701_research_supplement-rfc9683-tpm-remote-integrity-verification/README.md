# Research Supplement: IETF RFC 9683 - Remote Integrity Verification of Network Devices Containing Trusted Platform Modules

- **Batch / Track / Cells**: `21513-b672` | Track B | `B889-B891`
- **Primary Source**: [IETF RFC 9683](https://www.rfc-editor.org/info/rfc9683/) (Informational, December 2024, DOI `10.17487/RFC9683`)
- **Authors / WG**: G. C. Fedorkow (Ed., Juniper Networks), E. Voit (Cisco), J. Fitzgerald-McKay (NSA); RATS Working Group, Security Area
- **Related Specifications**: RFC 9334 (RATS Architecture), RFC 9684 (CHARRA YANG Model), RFC 9393 (CoSWID), RFC 6813 (Asokan MitM), IEEE 802.1AR (DevID)
- **Tracking**: Refs #21513, Refs #18437, Refs #20785

## 1. Architectural Scope and Problem Statement

IETF RFC 9683 defines a two-phase hardware-rooted remote integrity verification workflow for network devices (routers, switches, firewalls) equipped with a Trusted Platform Module (TPM 1.2 or TPM 2.0). The workflow separates local boot-time measurement from remote cryptographic appraisal so that an operator or peer network device can detect unauthorized firmware, bootloader, OS kernel, or configuration tampering without trusting the host OS on the Attester.

The two phases are:

1. **Measured Boot (Local)**: Starting from an immutable Root of Trust for Measurement (RTM), each boot stage hashes the next stage before execution and extends the digest into dedicated Platform Configuration Registers (PCRs) inside the TPM while appending a structured measurement record to a host-side event log.
2. **Remote Verification (Challenge-Response)**: A Verifier sends a fresh cryptographic nonce to the Attester over NETCONF or RESTCONF (protected by TLS or SSH, using the CHARRA YANG model in RFC 9684). The TPM signs the requested PCR bank values together with the nonce using a hardware-protected Restricted Attestation Key, returning the signed quote and event logs for appraisal against Reference Integrity Manifests (RIMs).

## 2. Key Hierarchy and MitM Binding (DevID + Attestation Keys)

RFC 9683 requires two distinct TPM-protected asymmetric key pairs to separate transport identity from attestation signing while binding both to the same physical TPM:

| Key Pair                                   | Role                                                           | Provisioning                                                  | Binding Requirement                                                       |
| ------------------------------------------ | -------------------------------------------------------------- | ------------------------------------------------------------- | ------------------------------------------------------------------------- |
| **IDevID / LDevID** (IEEE 802.1AR)         | Authenticates NETCONF/RESTCONF TLS or SSH transport channel    | Factory-provisioned (`IDevID`) or locally enrolled (`LDevID`) | Certificate MUST include device serial number                             |
| **IAK / LAK** (Restricted Attestation Key) | Signs TPM Quote (`TPM2_Quote` / `TPM_Quote`) over PCRs + nonce | Factory-provisioned (`IAK`) or locally enrolled (`LAK`)       | Subject/SAN MUST match DevID certificate to defeat Asokan MitM (RFC 6813) |

- **Nonce Freshness**: A fresh 20-byte (SHA-1 / TPM 1.2) or 32-byte (SHA-256 / TPM 2.0) nonce prevents replay of stale quotes.
- **TPM Version Guidance**: RFC 9683 recommends TPM 2.0 with SHA-256 PCR banks over TPM 1.2 because TPM 1.2 relies on SHA-1, which is vulnerable to practical collision attacks.

## 3. PCR Allocation, Event Logs, and Reference Integrity Manifests

RFC 9683 documents the TCG PC Client / network equipment PCR allocation convention (even registers for executable code, odd registers for configuration/data):

- **PCR 0 / PCR 1**: Static Core Root of Trust for Measurement (CRTM), BIOS/UEFI firmware code (0) and firmware configuration (1).
- **PCR 2 / PCR 3**: Option ROM code (2) and configuration (3).
- **PCR 4 / PCR 5**: OS bootloader code (4) and bootloader configuration / GPT (5).
- **PCR 7**: Secure Boot policy and verification keys.
- **PCR 8 / PCR 9**: OS loader measurements (e.g., GRUB2 command lines and kernel/initrd images).
- **PCR 10**: Linux Integrity Measurement Architecture (IMA) runtime measurement log.

The Verifier replays the event log (encoded in TCG UEFI BIOS Event Log format or TCG Canonical Event Log (CEL)) to verify that the recomputed hash chain matches the signed PCR digest, then compares individual component digests against signed Reference Integrity Manifests (RIMs) formatted as SWID or Concise SWID (CoSWID, RFC 9393).

## 4. Deployment Topologies and Operational Applicability

RFC 9683 supports two deployment models:

- **Centralized Attestation**: A central Verifier polls network elements via NETCONF/RESTCONF and publishes Attestation Results to a Relying Party (e.g., SDN controller or SIEM).
- **Peer-to-Peer Attestation**: Adjacent switches or routers mutually verify platform integrity before admitting links into IEEE 802.1X / IEEE 802.1AE (MACsec) domains.

### Relevance to `developing-today/code`

- Provides a grounded blueprint for hardware-rooted node admission in fleet/attestation subsystems: bind transport identity (DevID) to quote signing keys (IAK/LAK), validate event-log replay against signed CoSWID manifests, and enforce SHA-256 TPM 2.0 PCR banks.
- No IANA allocations are made by RFC 9683; concrete YANG RPCs and data nodes live in companion specification RFC 9684.
