# Research Supplement: `RFC 9293` (`STD 7`) -- TCP Specification Consolidation, ISN, RST & Option Rules

- **Batch**: `21513-b108` (`offset-producer-seat`)
- **Track / Cells**: Track B (`B142`-`B144`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes the consolidated core TCP requirements from [RFC 9293 (STD 7): Transmission Control Protocol (TCP)](https://www.rfc-editor.org/rfc/rfc9293.txt) (August 2022, W. Eddy) and the [RFC Editor TCP Subject Index](https://www.rfc-editor.org/subjects/tcp/).

## 2. Primary Specification & Grounded Mechanics

### 2.1 Specification Consolidation (`STD 7`)

RFC 9293 replaces RFC 793 as the authoritative base TCP specification (`STD 7`):

- **Obsoletes**: RFC 793, RFC 879 (MSS), RFC 2873, RFC 6093 (Urgent mechanism), RFC 6429, RFC 6528 (ISN randomization defending against off-path sequence prediction), and RFC 6691 (MSS calculation).
- **Updates & Incorporates**: Updates RFC 1011, RFC 1122, and RFC 5961 (specifically clarifying `RST` processing in the `SYN-RECEIVED` state), and incorporates RFC 3168 Explicit Congestion Notification (`CWR` and `ECE`) header control bits directly into the core TCP header definition.

### 2.2 Mandatory Checksums (`MUST-2` / `MUST-3`)

- TCP checksums are non-optional: implementations MUST generate valid TCP checksums on all outgoing segments (`MUST-2`) and MUST validate checksums on incoming segments (`MUST-3`), discarding segments with invalid checksums.

### 2.3 Mandatory Option Set & Safe Option Parsing (`MUST-7` / `MUST-64`)

- **Mandatory Options**: Every TCP implementation must support End of Option List (`Kind=0`), No-Operation (`Kind=1`), and Maximum Segment Size (`Kind=2`).
- **Illegal Option Lengths (`MUST-7`)**: Parsers MUST handle illegal option lengths (for example, a zero length field on a multi-byte option) without entering an infinite loop or crashing.
- **Unaligned Options (`MUST-64`)**: Implementations MUST be prepared to parse TCP options beginning on any byte boundary (not assuming 32-bit word alignment).

## 3. Architecture & Operational Guardrails

| Hazard                                             | Root Cause                                                                                                     | Guardrail                                                                                                 |
| -------------------------------------------------- | -------------------------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------- |
| Infinite loop or DoS on malformed TCP options      | Option parser increments offset by raw option `Length` without checking `Length < 2` or remaining header bytes | Enforce `MUST-7` bounds checks before advancing the option cursor and support unaligned reads (`MUST-64`) |
| Off-path session injection / blind reset           | Predictable Initial Sequence Numbers (legacy RFC 793 clock-only ISN)                                           | Implement RFC 9293 / RFC 6528 cryptographic ISN randomization and RFC 5961 RST mitigation rules           |
| Silent corruption on middlebox or NIC offload bugs | Skipping software/hardware TCP checksum verification                                                           | Enforce `MUST-2` / `MUST-3` checksum generation and validation on every segment path                      |

## 4. Verification Guidance (For Integrator / Landing Side)

- Confirm this document exists at the declared path, is strict ASCII, and all external URLs resolve cleanly.
- Confirm zero code changes are introduced by this docs-only research supplement.

## 5. Sources

- [RFC 9293 (STD 7): Transmission Control Protocol (TCP) -- RFC Editor](https://www.rfc-editor.org/rfc/rfc9293.txt)
- [RFCs about TCP -- RFC Editor](https://www.rfc-editor.org/subjects/tcp/)
  | Hazard | Root Cause | Guardrail |
  | --- | --- | --- |
  | Infinite loop or DoS on malformed TCP options | Option parser increments offset by raw option `Length` without checking `Length < 2` or remaining header bytes | Enforce `MUST-7` bounds checks before advancing the option cursor and support unaligned reads (`MUST-64`) |
  | Off-path session injection / blind reset | Predictable Initial Sequence Numbers (legacy RFC 793 clock-only ISN) | Implement RFC 9293 / RFC 6528 cryptographic ISN randomization and RFC 5961 RST mitigation rules |
  | Silent corruption on middlebox or NIC offload bugs | Skipping software/hardware TCP checksum verification | Enforce `MUST-2` / `MUST-3` checksum generation and validation on every segment path |
