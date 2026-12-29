# RFC 9944: Device Schema Extensions to the System for Cross-Domain Identity Management (SCIM) Model

- **RFC:** 9944
- **Title:** Device Schema Extensions to the System for Cross-Domain Identity Management (SCIM) Model
- **Status:** Proposed Standard (IETF Standards Track)
- **Stream / Area / Working Group:** IETF / Security Area (SEC) / SCIM WG
- **Published:** May 2026
- **Authors:** M. Shahzad (North Carolina State University), H. Iqbal (North Carolina State University), E. Lear (Cisco Systems)
- **DOI:** `10.17487/RFC9944`
- **Source:** https://www.rfc-editor.org/info/rfc9944/

## 1. Purpose and Architectural Model

RFC 9944 extends the System for Cross-Domain Identity Management (SCIM) core schema (RFC 7643) and protocol (RFC 7644) from user provisioning to bulk onboarding and lifecycle management of IoT and network devices. In this architecture, the SCIM server operates inside the local enterprise or administrative deployment (functionally analogous to a network AAA database), while the SCIM client is a device vendor service or local onboarding application. Non-normative appendices supply a JSON Schema (Appendix A), an OpenAPI 3.1.0 description (Appendix B), and a FIDO Device Onboard (FDO) integration flow (Appendix C).

## 2. Core Resource Types and Schemas

RFC 9944 defines two core SCIM ResourceTypes and corresponding schemas (Sections 2-6, Section 9.1):

| ResourceType  | Endpoint        | Schema URN                                          | Key Attributes                                                                                                                                                                                                                                        |
| ------------- | --------------- | --------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `Device`      | `/Devices`      | `urn:ietf:params:scim:schemas:core:2.0:Device`      | `displayName` (optional, readWrite), `active` (required boolean, readWrite), `mudUrl` (optional, case-exact, RFC 8520), `groups` (optional multivalued, readOnly)                                                                                     |
| `EndpointApp` | `/EndpointApps` | `urn:ietf:params:scim:schemas:core:2.0:EndpointApp` | `applicationType` (required, immutable: `deviceControl` or `telemetry`), `applicationName` (required, readWrite), `clientToken` (optional, up to 500 chars, readOnly, case-exact), `certificateInfo` (`rootCA`, `subjectName` or `dnsName`), `groups` |

### 2.1 Group Membership and EndpointApp Authentication Rules

- **Group membership:** When `Device` or `EndpointApp` resources belong to SCIM Groups, each Group entry's `members.type` MUST be `Device` or `EndpointApp`.
- **Credential generation and dual validation:** For `EndpointApp`, the SCIM server generates `clientToken` if `certificateInfo` is not supplied. `certificateInfo.rootCA` carries a base64-encoded DER X.509 certificate per RFC 4648, paired with `subjectName` (Distinguished Name) or `dnsName` (Subject Alternative Name per RFC 5280). If a server accepts both certificate credentials and `clientToken`, the control or telemetry server MUST validate both.

## 3. IANA-Registered Device Extension Schemas

RFC 9944 registers ten device onboarding and endpoint extension schemas (Sections 7 and 9.2):

1. **Bluetooth Low Energy (BLE)** (`urn:ietf:params:scim:schemas:extension:ble:2.0:Device`):
   - `deviceMacAddress` (required, regex `^[0-9A-Fa-f]{2}(:[0-9A-Fa-f]{2}){5}$`), `isRandom` (boolean, default `false`), `separateBroadcastAddress` (multivalued; MUST NOT be set when `irk` is provided), `irk` (Identity Resolving Key, writeOnly, never returned), `mobility` (boolean), `versionSupport` (required multivalued), `pairingMethods` (required multivalued URIs).
   - Nested pairing method extension schemas: `pairingNull`, `pairingJustWorks` (`key: null`), `pairingPassKey` (6-digit string `^[0-9]{6}$`), and `pairingOOB` (`key`, `randomNumber`, optional `confirmationNumber`).
2. **Wi-Fi Easy Connect / DPP** (`urn:ietf:params:scim:schemas:extension:dpp:2.0:Device`):
   - `dppVersion` (required integer), `bootstrapKey` (required, writeOnly, never returned; base64 ECDH P-256 / P-384 / P-521 public key of 80 / 96 / 120 characters), optional `deviceMacAddress`, `serialNumber`, `bootstrappingMethod` (e.g., `["QR", "NFC"]`), and `classChannel` (e.g., `["81/1", "115/36"]`).
3. **Ethernet MAC Authentication Bypass (MAB)** (`urn:ietf:params:scim:schemas:extension:ethernet-mab:2.0:Device`):
   - `deviceMacAddress` (required). Noted as legacy weak authentication that is incompatible with MAC address randomization.
4. **FIDO Device Onboard (FDO)** (`urn:ietf:params:scim:schemas:extension:fido-device-onboard:2.0:Device`):
   - `fdoVoucher` (required PEM-encoded FDO 1.1 ownership voucher, writeOnly, never returned).
5. **Zigbee** (`urn:ietf:params:scim:schemas:extension:zigbee:2.0:Device`):
   - `deviceEui64Address` (required 64-bit EUI-64 identifier), `versionSupport` (required multivalued, e.g., `["3.0"]`).
6. **Endpoint Applications Extension** (`urn:ietf:params:scim:schemas:extension:endpointAppsExt:2.0:Device`):
   - `deviceControlEnterpriseEndpoint` (required URL, readOnly, enterprise-unique), `telemetryEnterpriseEndpoint` (optional URL, readOnly), `applications` (required multivalued list of `{value: UUID, $ref: URI}` references).

## 4. Security and Operational Considerations

- **Client authentication and least privilege (Section 8):** All SCIM clients MUST be authenticated, and servers MUST enforce least-privilege authorization across create, read, update, and delete operations.
- **Write-only secrets:** Onboarding secrets (`irk`, `bootstrapKey`, `fdoVoucher`) are strictly writeOnly and MUST never be returned in read responses.
- **Deletion semantics:** Deleting a `Device` resource signals decommissioning intent and SHOULD trigger a local network revocation workflow.
- **Audit logging:** SCIM transaction logs contain sensitive device identity and onboarding metadata and MUST be encrypted both at rest and in transit.
