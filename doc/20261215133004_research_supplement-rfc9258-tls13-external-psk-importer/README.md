# RFC 9258: Importing External Pre-Shared Keys (PSKs) for TLS 1.3

- **Batch**: `21513-b207` (Track B, items `B274`-`B276`)
- **Refs**: `developing-today/code#21513`, `#18437`, `#20785`
- **Primary Source**: [IETF RFC 9258 -- Importing External Pre-Shared Keys (PSKs) for TLS 1.3](https://www.rfc-editor.org/info/rfc9258/)

## 1. Motivation and `ImportedIdentity` Structure (`B274`)

In TLS 1.3 (RFC 8446), external Pre-Shared Keys (EPSKs) provisioned out of band are bound to a single KDF hash and lack standardized domain separation across protocols or peer roles. RFC 9258 defines an importer interface that derives an Imported PSK (IPSK) from an EPSK and encodes the derivation parameters in a structured `ImportedIdentity` wire identity:

| Field               | Purpose and Wire Constraints                                                                                                                               |
| ------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `external_identity` | Opaque identifier of the provisioned EPSK.                                                                                                                 |
| `context`           | Application-supplied binding context; sent in cleartext on the wire unless protected by Encrypted Client Hello (ECH), so it must not carry sensitive data. |
| `target_protocol`   | Target protocol version (for example, `0x0304` for TLS 1.3 / QUICv1); importers MUST NOT derive IPSKs for (D)TLS 1.2 or earlier.                           |
| `target_kdf`        | Target HKDF algorithm identifier (for example, `HKDF_SHA256 = 0x0001`).                                                                                    |

## 2. Hash Discipline and KDF Diversification (`B275`)

RFC 9258 enforces strict cryptographic separation when deriving an IPSK from an EPSK:

- **EPSK-associated hash**: The HKDF extraction and expansion steps inside the importer use the hash function associated with the EPSK (defaulting to SHA-256 if no hash was provisioned with the EPSK), NOT the hash of `target_kdf`.
- **Single-KDF key isolation**: Diversifying the derived IPSK by `target_kdf` guarantees that the same derived keying material is never supplied as input keying material (IKM) to two different KDF algorithms, enabling clean cryptographic agility and hash deprecation.
- **Protocol separation**: Including `target_protocol` in the derivation label prevents cross-protocol key reuse between distinct TLS/QUIC versions.

## 3. Reflection Mitigation and `"imp binder"` Separation (`B276`)

- **Selfie reflection defense**: When an EPSK is shared between peers or derived from an external protocol, `context` MUST incorporate channel bindings (when derived externally) and explicit peer roles or identities so an attacker cannot reflect a client's handshake message back to the client (mitigating Selfie-class reflection attacks).
- **Binder key domain separation**: TLS 1.3 handshakes using an imported PSK derive the PSK binder key with the distinct HKDF label `"imp binder"` instead of `"ext binder"` (raw external PSK) or `"res binder"` (resumption PSK).
- **Negotiation invariant**: Because `"imp binder"` produces a distinct binder value, client and server can successfully negotiate an EPSK if and only if both sides apply the RFC 9258 importer (or neither side does), preventing silent downgrade or misconfiguration between raw and imported PSKs.

## 4. Implementation Audit Checklist

- Reject any importer invocation targeting `(D)TLS 1.2` or older protocol identifiers.
- Verify that `context` carries role/identity disambiguation without embedding sensitive cleartext payloads.
- Confirm TLS 1.3 key-schedule tests distinguish `"imp binder"` from `"ext binder"` and `"res binder"` and fail closed on mismatched importer usage.
  | Field | Purpose and Wire Constraints |
  | --- | --- |
  | `external_identity` | Opaque identifier of the provisioned EPSK. |
  | `context` | Application-supplied binding context; sent in cleartext on the wire unless protected by Encrypted Client Hello (ECH), so it must not carry sensitive data. |
  | `target_protocol` | Target protocol version (for example, `0x0304` for TLS 1.3 / QUICv1); importers MUST NOT derive IPSKs for (D)TLS 1.2 or earlier. |
  | `target_kdf` | Target HKDF algorithm identifier (for example, `HKDF_SHA256 = 0x0001`). |
