# RFC 9781: CBOR Tag for Unprotected CBOR Web Token Claims Sets (UCCS)

- Batch: `21513-b693` (Track F: `F916-F918`)
- Issues: `Refs #21513`, `Refs #18437`, `Refs #20785`
- Primary Source: [RFC 9781](https://www.rfc-editor.org/info/rfc9781/) -- _A Concise Binary Object Representation (CBOR) Tag for Unprotected CBOR Web Token Claims Sets (UCCS)_ (H. Birkholz, J. O'Donoghue, N. Cam-Winget, C. Bormann, IETF RATS WG, May 2025, Proposed Standard)

## 1. Scope and Purpose

RFC 9781 defines the **Unprotected CWT Claims Set (UCCS)** and its JSON counterpart **Unprotected JWT Claims Set (UJCS)** for conveying CBOR Web Token (RFC 8392) or JWT (RFC 7519) Claims Sets without a COSE (STD 96) or JWS protective wrapper when authenticity, integrity, and confidentiality are already provided by an underlying **Secure Channel** (such as mutually authenticated TLS 1.3, PCIe IDE, or local TEE/TPM IPC). RFC 9781 does not modify RFC 8392; a tagged UCCS is an alternative to a COSE-wrapped CWT.

## 2. Secure Channel Requirements and RATS Usage

- **Mandatory Channel Properties (RATS Section 4)**:
  - The receiver MUST authenticate the sender as part of Secure Channel establishment.
  - The channel MUST provide communication integrity between RATS roles.
  - When confidentiality is required, the receiver MUST also be authenticated (mutual authentication).
  - Replay protection can be layered using a freshness claim such as CWT `Nonce` (claim key `10`).
- **Scope Boundary**: Using CBOR tag `601` outside RATS MUST be accompanied by scope-specific security considerations and explicit endpoint role definitions in the transport/application protocol (e.g., TLS + ALPN).
- **Post-Channel Trust Boundary**: Once a UCCS exits the Secure Channel into the receiver, it carries no cryptographic proof of origin; if forwarded, it is treated as originating from the receiver.
- **No Circular Trust**: Evidence inside a UCCS conveyed over a Secure Channel generally cannot be used to establish trust in the credentials that set up that same Secure Channel.
- **Nested CWT Boundary**: A Secure Channel endorses a UCCS (and UCCS nested in UCCS), but does NOT endorse a fully formed COSE-wrapped CWT/EAT transferred through it.
- **Delegated Attestation (Composite Devices)**: A signing-key-less sub-Attester can send a UCCS over a local Secure Channel to a lead Attester, which hashes the UCCS and signs the digest (e.g., in an EAT Detached-Submodule-Digest or Detached EAT Bundle, RFC 9711).
- **Privacy Preservation**: Even over a privacy-preserving Secure Channel, including correlatable claims such as EAT `ueid` allows a Verifier to link sessions from the same Attesting Environment.

## 3. Normative CDDL and EAT Extension Points

- `UCCS-Untagged = Claims-Set`
- `UCCS-Tagged = #6.601(UCCS-Untagged)`
- `UJCS = Claims-Set` (with CDDL feature `"json"` enabled and `"cbor"` disabled)
- Standard CWT claim keys mapped in `$$Claims-Set-Claims`: `iss` (`1`), `sub` (`2`), `aud` (`3`), `exp` (`4`), `nbf` (`5`), `iat` (`6`), `cti` (`7`, CBOR-only; JWT uses `jti`).
- **EAT Integration (Appendix C)**:
  - `$EAT-CBOR-Tagged-Token /= UCCS-Tagged`
  - `$EAT-CBOR-Untagged-Token /= UCCS-Untagged`
  - `$JSON-Selector /= [type: "UJCS", nested-token: UJCS]`

## 4. IANA Registrations

| Registry                 | Value / Template                             | Details                                                                               |
| ------------------------ | -------------------------------------------- | ------------------------------------------------------------------------------------- |
| **CBOR Tags**            | **`601`** (1+2 size, Specification Required) | Data item: `map` (`Claims-Set` per Appendix A); Semantics: Unprotected CWT Claims Set |
| **Media Types**          | `application/uccs+cbor`                      | Binary CBOR data item; file extension `.uccs`; Intended usage: COMMON                 |
| **Media Types**          | `application/ujcs+json`                      | UTF-8 JSON; file extension `.ujcs`; Intended usage: COMMON                            |
| **CoAP Content-Formats** | **`601`**                                    | Content Type: `application/uccs+cbor`, Content Coding: `-`                            |

## 5. Conformance Checklist and Implementation Invariants

1. Encode tagged UCCS as CBOR tag `601` wrapping a CBOR map of CWT claims (`#6.601(Claims-Set)`), never inside a CWT tag (`61`).
2. Enforce authenticated, integrity-protected Secure Channel establishment before accepting any UCCS/UJCS, applying JWT BCP 225 (RFC 8725) algorithm hygiene and RFC 9053 considerations (AES-CBC-MAC, AES-GCM, AES-CCM, ChaCha20/Poly1305).
3. Reject circular trust chains where UCCS Evidence vouches for the Secure Channel's own authentication credentials.
4. Strip Secure Channel origin endorsement when persisting or forwarding an extracted UCCS outside the channel boundary.

## 6. Related Living Specifications

- [`fleet-schedule-registry.md`](../../../fleet-schedule-registry.md) — Surface 3 (`L791–L800`, 1 retired Jules entry, 0 orphaned repo files) and companion Surface 4 (`L801–L921`, `106/107` top-level `on.schedule` workflows across `202` `.github/workflows/*.yml` files, with `.github/workflows/tofu-cloudflare.yml` unregistered) statically audited at `663af9fa8cc9` (`compiled_by_producer: false`).
- [`patch-series-exchange.md`](../../patch-series-exchange.md) — Flat `r3` producer exchange contract.
