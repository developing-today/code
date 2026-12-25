# Research Supplement: RFC 9254 -- Encoding of Data Modeled with YANG in CBOR (YANG-CBOR)

- **Track / Cells**: Track C (`C346`-`C348`)
- **Batch**: `21513-b262`
- **Issue Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Additive docs-only research supplement (`compiled_by_producer: false`)

## 1. Executive Summary

RFC 9254 (IETF Proposed Standard, published July 2022; editors M. Veillette and I. Petrov, with A. Pelov, C. Bormann, and M. Richardson) defines **YANG-CBOR**, a compact binary encoding for data modeled with YANG (RFC 7950) using CBOR (RFC 8949). Designed for constrained nodes and constrained networks (RFC 7228), YANG-CBOR replaces verbose XML/JSON string keys with globally unique 63-bit integer **YANG Schema Item iDentifiers (SIDs)** and shrinks wire sizes further via **parent-relative delta encoding**.

## 2. SIDs, Delta Encoding, and Key Representations

1. **63-Bit YANG Schema Item iDentifiers (SIDs)**:
   - A YANG SID is an unsigned integer in the range `0..9223372036854775807` (`0..0x7fffffffffffffff`), allocated through IANA/RFC 9595 registries (including Private Enterprise Number mega-ranges).
   - YANG-CBOR supports two map-key modes: compact **SID keys** (preferred for constrained deployments) and **namespace-qualified string name keys** (e.g., `"ietf-coreconf:error"`).
2. **Delta Encoding vs. Absolute SIDs (CBOR Tag 47)**:
   - Inside nested containers, RPC/action inputs and outputs, and notifications, inner CBOR map keys are normally encoded as **bare integer deltas**: `delta = current_node_SID - parent_node_SID`.
   - Because sibling schema items in a YANG module are typically assigned contiguous SIDs, even a 64-bit absolute SID range compresses down to 1-byte CBOR integers (`0..23`) for child map keys.
   - Where an absolute SID must appear inside a delta-keyed map (for example, an augmentation from an external module whose SID lies far from the parent), RFC 9254 wraps the absolute SID in **CBOR tag 47** (`47(sid)`) to distinguish it unambiguously from a bare delta.
3. **YANG Data Types in CBOR**:
   - Unsigned YANG integer leaves (`uint8`, `uint16`, `uint32`, `uint64`) map directly to CBOR major type 0 (unsigned integers), signed integers to major types 0/1, binary values to byte strings (`bstr`), and `yang-data` extensions to single-entry outer CBOR maps keyed by either the extension container's SID or its namespace-qualified name.

## 3. Verification Commands (For Integrator / Landing Side)

- Confirm file presence and ASCII/Markdown cleanliness:
  - `git status --short`
  - `python3 -c "import pathlib; t=pathlib.Path('doc/20261216181400_research_supplement-rfc9254-yang-cbor-sid-delta-encoding/README.md').read_text(); assert t.isascii()"`

## 4. Primary Sources

- RFC 9254: Encoding of Data Modeled with YANG in the Concise Binary Object Representation (CBOR) (`https://www.rfc-editor.org/info/rfc9254/`)
- IETF Draft on YANG-CBOR SID ranges for PEN holders (referencing RFC 9254 & RFC 9595): `https://www.ietf.org/archive/id/draft-ietf-core-yang-sid-pen-06.html`
