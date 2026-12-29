# Research Supplement: IETF RFC 9595 - YANG Schema Item iDentifier (YANG SID)

- **Batch / Track**: `21513-b654` / Track D (`D865-D867`)
- **Primary Source**: IETF RFC 9595, _YANG Schema Item iDentifier (YANG SID)_ (Proposed Standard, M. Veillette, A. Pelov, I. Petrov, C. Bormann, M. Richardson, July 2024)
- **Canonical Reference**: `https://www.rfc-editor.org/info/rfc9595/`
- **Programme References**: `Refs #21513`, `Refs #18437`, `Refs #20785`

## 1. Scope and Problem Statement

YANG data models identify schema items using human-readable string names, which incur significant wire-size overhead in constrained environments (such as CoAP and CBOR-based device management). RFC 9595 defines **YANG Schema Item iDentifiers (YANG SIDs)** -- globally unique 63-bit unsigned integers that compactly represent YANG schema items -- along with the registration governance, allocation lifecycle, and `.sid` file format used to persist and publish SID assignments for IETF-managed YANG modules.

## 2. Normative Specification Summary

### 2.1 Core Immutability and Uniqueness Objectives

- **Objective 1 (MUST)**: Every 63-bit unsigned integer is either:
  1. unassigned as a SID, or
  2. **immutably mapped to EXACTLY one YANG name**.
     Only the one-way transition from unassigned to that immutable mapping is permitted; SIDs are assigned permanently and never reassigned.
- **Objective 2 (SHOULD)**: Every YANG name in active use has exactly one SID assigned (avoiding both unassigned active names and duplicate SIDs for the same name).
- When a new revision of a YANG module introduces additional schema items, newly allocated SIDs are appended to the existing set of permanently assigned SIDs.

### 2.2 Allocation Architecture and `.sid` Files

- To enable autonomous allocation without premature disclosure, SIDs are registered in contiguous blocks called **SID ranges** (backed by Mega-Ranges and individual SID ranges).
- RFC 9595 defines distinct ecosystem roles:
  - **Module controller**: owns the YANG module and controls its evolution.
  - **SID range registry**: supplies SID ranges to assigners (requiring technical capacity for at least 5 years of sustained operation, or at least 10 years if Private-category registrations are allowed).
  - **SID assigner**: assigns SIDs for a module (ideally a single assigner per module, with `.sid` files enabling organized handover).
  - **SID repository** and **SID user**: publish and consume `.sid` files.

### 2.3 Registry Metadata Requirements

- Each SID range registry entry records:
  - SID range entry point and SID range size,
  - YANG module name, and
  - document reference making the registration.
- Each module-level `.sid` registration records:
  - YANG module name (matching the "YANG Module Names" registry),
  - URI for the associated `.yang` file,
  - URI for the IANA-stored `.sid` allocation file, and
  - count of actually allocated SIDs in the `.sid` file.

## 3. Architectural Relevance to `developing-today/code`

1. **Append-Only Numeric Schema Evolution**: Treating numeric field/schema identifiers as permanently immutable 63-bit unsigned integers guarantees backward-compatible wire decoding in CBOR/binary protocols without string keys.
2. **Decentralized Range Delegation**: Pre-allocating contiguous numeric ranges lets independent sub-modules evolve without central coordination bottlenecks while preventing global ID collisions.
3. **Artifact-Driven Handover**: Storing assignments in versioned `.sid` manifest files makes schema evolution auditable, deterministic, and transferable across maintainers.

## 4. Verification Checklist for Downstream Implementers

- Verify that `.sid` parsers reject any non-monotonic reassignment or collision where one 63-bit SID maps to two distinct YANG names.
- Confirm new module revisions preserve all previously allocated SIDs verbatim and only append new entries from the module's assigned SID range.
- Validate that SID values fit strictly within unsigned 63-bit integer bounds (`0 <= sid < 2^63`).
