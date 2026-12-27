# RFC 9994: MPLS Network Action (MNA) Sub-Stack Specification Including In-Stack Network Actions and Data

- **Document:** [RFC 9994](https://www.rfc-editor.org/info/rfc9994/)
- **DOI:** `10.17487/RFC9994`
- **Status:** Proposed Standard (IETF Standards Track)
- **Date:** June 2026
- **Working Group / Area:** MPLS / Routing (RTG)
- **Authors:** J. Rajamanickam, Ed. (Cisco), R. Gandhi, Ed. (Cisco), R. Zigler (Broadcom), H. Song (Futurewei), K. Kompella (Juniper)
- **Relationships:** Updates RFC 9789 (Section 5)

## 1. Purpose and Scope

RFC 9994 defines the wire encoding, processing rules, scope semantics, ECMP mutability constraints, and node-role behaviors for the MPLS Network Action (MNA) Sub-Stack (NAS) carrying In-Stack Network Actions (NAs) and In-Stack Ancillary Data (ISD) within an MPLS label stack.

## 2. Label Stack Entry (LSE) Formats (Section 4)

An MNA Sub-Stack (NAS) consists of a Format A indicator LSE, followed immediately by a Format B initial opcode LSE, followed by `0..15` Format C (subsequent opcode) and Format D (additional data) LSEs:

| Format       | Role                                     | Bit Layout (32 bits)                                                                             | Normative Rules                                                                                                                                     |
| ------------ | ---------------------------------------- | ------------------------------------------------------------------------------------------------ | --------------------------------------------------------------------------------------------------------------------------------------------------- |
| **Format A** | Network Action Sub-Stack Indicator (NSI) | `MNA bSPL=4 (20b) \| TC (3b) \| S (1b) \| TTL (8b)`                                              | `S` MUST be `0` (drop packet if `S=1`). `TTL` is preserved from top forwarding label to tolerate legacy PHP Uniform Mode TTL copy.                  |
| **Format B** | Initial Opcode LSE (always 2nd LSE)      | `Opcode (7b) \| Data (13b) \| R (1b=0) \| IHS (2b) \| S (1b) \| NASL (4b) \| U (1b) \| NAL (3b)` | Drop if `S=1` and `NASL > 0`. `NASL` counts Format C+D LSEs (max 15). `NAL` counts Format D LSEs for this opcode and MUST be `<= NASL` (else drop). |
| **Format C** | Subsequent Opcode LSE                    | `Opcode (7b) \| Data (16b) \| S (1b) \| Data (4b) \| U (1b) \| NAL (3b)`                         | Carries 20 bits of ancillary data (`16b + 4b`). `NAL` MUST be `<= NASL`.                                                                            |
| **Format D** | Additional Data (AD) LSE                 | `1 (1b MSB) \| Data (22b) \| S (1b) \| Data (8b)`                                                | MSB MUST be `1` to prevent bSPL misinterpretation. Carries 30 bits of ancillary data (`22b + 8b`).                                                  |

### 2.1 `IHS` (In-Stack Scope) and `U` (Unknown NA Handling)

- **`IHS` (2 bits in Format B):**
  - `00`: Ingress-to-Egress (I2E)
  - `01`: Hop-by-Hop (HbH)
  - `10`: Select
  - `11`: Reserved (handle according to `U` bit)
- **`U` (1 bit in Formats B and C):** Unknown Network Action handling: `0` = skip unknown NA (and its `NAL` Format D LSEs), `1` = drop packet.

## 3. ECMP Mutability Constraints and Special Opcodes (Sections 5 and 6)

### 3.1 ECMP-Safe Mutable Bit Budgets

To preserve ECMP flow hashing stability across transit LSRs, ancillary data that changes per-packet within a flow or is modified in transit MUST NOT occupy the top 20 bits of any LSE (and MUST NOT occupy the top 23 bits where legacy ECMP hashes the `TC` field). Resulting mutable bit budgets per LSE:

- **Format A:** `0` mutable bits
- **Format B:** `0` mutable bits
- **Format C:** `7` mutable bits (bits 20-22 and 25-28)
- **Format D:** `11` mutable bits (bits 20-22 and 24-31)

### 3.2 Special Opcodes

- **Opcode `0` (Reserved):** Prevents accidental collision with base Special-Purpose Labels (bSPLs).
- **Opcode `1` (Flag-Based NAIs without AD):** Packs 1-bit network action flags MSB-to-LSB: up to 13 bits in Format B, 20 bits in Format C, plus 30 bits per Format D LSE (up to 440 flags, indices `0..439`).
- **Opcode `2` (No-Op):** Used in Format B when no immediate opcode applies; skipped by processors, ignoring `IHS` scope.
- **Opcode `127` (Extension):** Reserved for future opcode extension; a node that does not support Extension MUST drop the packet regardless of the `U` bit value.

## 4. Scope Ordering, RLD/MSD Placement, and Node Roles (Sections 5.3, 5.5, 7-9)

1. **Single Scope per NAS:** Each NAS carries one scope (`IHS`). When multiple NASes coexist in the label stack, I2E NASes MUST be placed below HbH and Select NASes; actions are processed top-to-bottom.
2. **RLD and MSD Compliance:** Every NAS MUST fit within the Readable Label Depth (RLD) of downstream nodes that must process it, and SR-MPLS Maximum SID Depth (MSD) calculations MUST account for inserted NAS LSEs. An ingress or transit node MUST NOT expose a NAS at the top of the label stack on an MNA-incapable downstream node.
3. **Penultimate Hop Behavior:** A penultimate node MUST NOT remove the last HbH or I2E NAS; it MUST forward it to the egress LER.
4. **Egress Behavior:** The egress LER MUST remove all received NASes before forwarding the payload.
5. **Select Scope Behavior:** A Select NAS is processed and removed by the node that pops the preceding forwarding label(s) exposing the Select NAS at the top of the stack.

## 5. Updates to RFC 9789 and IANA Allocations (Sections 10 and 13)

- **RFC 9789 Section 5 Update:** Every future Network Action Indicator (NAI) specification MUST explicitly document five facets: **Format**, **Scope**, **Ancillary Data**, **Processing**, and **Interactions**.
- **IANA Allocations:**
  - Base Special-Purpose MPLS Label Values: allocates **bSPL `4`** (`MPLS Network Actions`).
  - Creates the **MPLS Network Actions** registry group containing:
    - **Network Action Flags Without Ancillary Data:** `0-14` and `20-439` (IETF Review), `15-16` (Experimental), `17-19` (Private Use).
    - **Network Action Opcodes:** `1-110` and `127` (IETF Review), `111-114` (Experimental), `115-126` (Private Use); initial allocations: `0` (Reserved), `1` (Flag-Based NAIs without AD), `2` (No-Op), `127` (Extension).

## 6. Security and Operational Considerations (Sections 11 and 12)

- **Domain Border Filtering:** MPLS domain border nodes MUST implement MNA filtering before MNA is deployed in the domain, and border nodes MUST have an RLD strictly greater than the RLD of all internal nodes (`RLD_border > RLD_all_internal_nodes`) so unauthorized external NASes cannot bypass edge inspection.
- **Confidentiality:** Sensitive ancillary data MUST be encrypted in transit.
- **Operational Telemetry:** Implementations SHOULD expose counters for received NASes, processed NASes, per-NA executions, dropped-unknown NAs, skipped-unknown NAs, and malformed NAS drops.
