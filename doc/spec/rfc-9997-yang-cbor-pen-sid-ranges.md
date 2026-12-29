# RFC 9997: YANG-CBOR: Allocating SID Ranges for Private Enterprise Number (PEN) Holders

- **Document:** [RFC 9997](https://www.rfc-editor.org/info/rfc9997/)
- **DOI:** `10.17487/RFC9997`
- **Status:** Proposed Standard (IETF Standards Track)
- **Date:** July 2026
- **Working Group / Area:** Constrained RESTful Environments (CORE) / Web and Internet Transport (WIT)
- **Author:** C. Bormann (Universitaet Bremen TZI)
- **Relationships:** Builds on RFC 9254 (YANG-CBOR) and RFC 9595 (YANG SID)

## 1. Purpose and Scope

YANG-CBOR (RFC 9254) identifies YANG schema items with globally unique 63-bit unsigned integers called YANG Schema Item iDentifiers (YANG SIDs), managed via IANA registries defined in RFC 9595. RFC 9997 allocates two IANA YANG-SID mega-ranges that give every holder of an IANA Private Enterprise Number (PEN) a zero-interaction, deterministic block of YANG SIDs without needing to register a separate mega-range.

## 2. Deterministic PEN-to-SID Mapping (Section 1)

| PEN Eligibility               | Representation Size | Block Size per PEN | Formula (`p` = zero-padded PEN digits)                                     | Mega-Range Span                                           |
| ----------------------------- | ------------------- | ------------------ | -------------------------------------------------------------------------- | --------------------------------------------------------- |
| `PEN < 1,000,000` (`ppp ppp`) | 64-bit SID          | `100,000` SIDs     | `3pp ppp p00 000` .. `3pp ppp p99 999` (`300,000,000,000 + PEN * 100,000`) | `300,000,000,000` .. `399,999,999,999` (100 billion SIDs) |
| `PEN < 100,000` (`pp ppp`)    | 32-bit SID          | `10,000` SIDs      | `3 ppp pp0 000` .. `3 ppp pp9 999` (`3,000,000,000 + PEN * 10,000`)        | `3,000,000,000` .. `3,999,999,999` (1 billion SIDs)       |

- At publication (~38 years after PEN registry creation), roughly 66,000 PENs were registered. PENs `< 100,000` are projected to exhaust around 2040, after which new PEN holders still receive the 64-bit block (`PEN < 1,000,000`).
- Because YANG-CBOR encodes SIDs as deltas relative to parent items, the larger absolute value of 64-bit SIDs typically adds minimal wire overhead.

## 3. Documentation Example: PEN 32473 (Sections 2 and 4)

Using RFC 5612 documentation Enterprise Number `32473`, IANA marks both derived ranges as **Reserved for Documentation**:

- 64-bit documentation range: `303,247,300,000` .. `303,247,399,999`
- 32-bit documentation range: `3,324,730,000` .. `3,324,739,999`

## 4. Discovery and Operational Guidance (Section 3)

RFC 9997 deliberately does not mandate a global discovery service mapping a PEN-derived SID back to its YANG module. Where public discoverability is desired, PEN holders are encouraged to:

1. Publish their YANG models and `.sid` files in a public repository (such as a git forge).
2. Expose a YANG Library (RFC 8525) or a constrained YANG module library on devices using PEN-based SIDs.

## 5. IANA Considerations (Section 4)

Allocates two entries in the **YANG-SID Mega-Ranges** registry (`YANG SIDs` registry group, per RFC 9595 Section 6.3):

- **Entry Point `3,000,000,000`**, Size `1,000,000,000`, Allocation `Private`, Org `IANA`, URL `https://rfc-editor.org/info/rfc9997`
- **Entry Point `300,000,000,000`**, Size `100,000,000,000`, Allocation `Private`, Org `IANA`, URL `https://rfc-editor.org/info/rfc9997`
- Additional contacts: IETF CORE Working Group (`core@ietf.org`) or ART Area (`art@ietf.org`).
- The 10-year technical management requirement (RFC 9595 Section 6.3.2) is satisfied by IANA's long-term operation of the Private Enterprise Numbers registry, with management of each individual 10,000- or 100,000-SID block delegated directly to the corresponding PEN holder.

## 6. Security Considerations (Section 5)

Inherits RFC 9595 Section 5 and RFC 9254 Section 8. Crucially, the appearance of a PEN inside a YANG SID is **not** proof of provenance: it does not cryptographically guarantee that the SID or underlying YANG module originated from the registered PEN holder. Consumers must still verify authoritative provenance out of band.
