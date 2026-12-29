# RFC 9843: IGP Flexible Algorithms: Bandwidth, Delay, Metrics, and Constraints

- **Document**: [RFC 9843](https://www.rfc-editor.org/info/rfc9843/)
- **Status**: Proposed Standard (September 2025)
- **Stream / Area / WG**: IETF / Routing Area (RTG) / Link State Routing (LSR)
- **Authors**: S. Hegde, W. Britto, R. Shetty, B. Decraene, P. Psenak, T. Li
- **Relationships**: Updates RFC 9350; Updated by RFC 9917
- **Issue References**: Refs #21513, Refs #18437, Refs #20785

## 1. Scope and Overview

RFC 9843 extends IGP Flexible Algorithms (RFC 9350) for IS-IS and OSPF (OSPFv2 and OSPFv3) with:

1. **Generic Metric Sub-TLVs** to advertise arbitrary new link metric types (such as Bandwidth Metric and user-defined metrics) without defining a separate sub-TLV per metric type.
2. **Flexible Algorithm Definition (FAD) Constraint Sub-TLVs** to prune links based on minimum bandwidth (**FAEMB**) or maximum unidirectional delay (**FAEMD**).
3. **Automatic Bandwidth Metric Calculation** using either a reference-bandwidth formula (**FADRB**) or a staircase threshold table (**FADBT**), supporting both Simple Mode and Interface Group Mode (parallel L3 links).

## 2. Generic Metric Sub-TLV

### 2.1 Wire Encodings

- **IS-IS Generic Metric Sub-TLV**:
  - **Type**: `17`
  - **Length**: `4` octets
  - **Fields**: 1-octet `Metric-Type`, followed by a 24-bit unsigned integer `Value` (`0` to `0xFFFFFF`).
  - **Carry Contexts**: Extended IS Reachability TLV (`22`), IS Neighbor Attribute TLV (`23`), MT-ISN TLV (`222`), MT IS Neighbor Attribute TLV (`223`), L2 Bundle Member Attributes TLV (`25`), Inter-AS Reachability TLV (`141`), and Application-Specific Link Attributes (ASLA) Sub-TLV (`16`).
- **OSPF Generic Metric Sub-TLV**:
  - **Types**:
    - `25` in OSPFv2 Extended Link TLV
    - `36` in OSPFv2 Traffic Engineering Link TLV (TLV `2`)
    - `34` in OSPFv3 Extended-LSA (E-Router-LSA / Router-Link TLV)
  - **Length**: `8` octets
  - **Fields**: 1-octet `Metric-Type`, 3-octet `Reserved` (MUST be set to zero on transmission and ignored on receipt), and 32-bit unsigned integer `Value` (`0` to `0xFFFFFFFF`).

### 2.2 Metric-Type Registry Rules

- Legacy metric types MUST NOT be advertised inside the Generic Metric Sub-TLV:
  - `0`: IGP Metric (disallowed in Generic Metric)
  - `1`: Min Unidirectional Link Delay (disallowed in Generic Metric)
  - `2`: Traffic Engineering Default Metric (disallowed in Generic Metric)
- New Generic Metric types (`Allowed = Yes`):
  - `3`: **Bandwidth Metric**
  - `128-255`: **User-Defined Metric** space
- **Last-Resort Semantics**: Advertising the maximum value (`0xFFFFFF` in IS-IS; `0xFFFFFFFF` in OSPF) designates a link as a last-resort link for that metric type.

## 3. FAD Constraint Sub-TLVs

### 3.1 Flexible Algorithm Exclude Minimum Bandwidth (FAEMB)

- **Sub-TLV Type**: `6` (in both IS-IS FAD Sub-TLV and OSPF FAD Sub-TLV).
- **Length**: `4` octets.
- **Value**: 32-bit IEEE 754 floating-point bandwidth in bytes per second.
- **Validation & Pruning Rules**:
  - MUST appear at most once in a FAD; if multiple FAEMB sub-TLVs appear, the entire FAD MUST be ignored.
  - A link whose advertised Maximum Link Bandwidth is strictly less than the FAEMB threshold is excluded from the Flex-Algorithm topology.
  - Links that do **not** advertise Maximum Link Bandwidth MUST NOT be excluded by FAEMB.

### 3.2 Flexible Algorithm Exclude Maximum Delay (FAEMD)

- **Sub-TLV Type**: `7` (in both IS-IS FAD Sub-TLV and OSPF FAD Sub-TLV).
- **Length**: `3` octets in IS-IS (24-bit delay in microseconds); `4` octets in OSPF (1-octet Reserved MBZ + 24-bit delay in microseconds).
- **Validation & Pruning Rules**:
  - MUST appear at most once in a FAD; duplicate occurrences cause the FAD to be ignored.
  - A link whose advertised Min Unidirectional Link Delay exceeds the FAEMD threshold is excluded.
  - Links that do **not** advertise Min Unidirectional Link Delay MUST NOT be excluded by FAEMD.

## 4. Automatic Bandwidth Metric Calculation

When a Flex-Algorithm uses Metric-Type `3` (Bandwidth Metric), routers may compute link metrics automatically from link bandwidth using one of two mutually exclusive FAD sub-TLVs. If **both** FADRB and FADBT appear in the same FAD, the FAD MUST be ignored.

### 4.1 Modes of Operation

- **Simple Mode**: Each L3 link is evaluated independently using its own Maximum Link Bandwidth.
- **Interface Group Mode (`G-flag`)**: Parallel L3 links between the same pair of routers are grouped so that cumulative bandwidth across the parallel link bundle is used when deriving the automatic bandwidth metric.

### 4.2 Reference Bandwidth Sub-TLV (FADRB, Type `8`)

- Encodes a **Reference Bandwidth** and optional **Granularity Bandwidth** as IEEE 754 floats (bytes/sec).
- Reference Bandwidth MUST be non-zero.
- Computed via integer division of Reference Bandwidth by link (or interface-group) bandwidth; a computed result of `0` is clamped to `1`, and results exceeding the protocol maximum metric are capped at the maximum metric.

### 4.3 Bandwidth Thresholds Sub-TLV (FADBT, Type `9`)

- Encodes an ordered staircase of `N >= 1` `(Threshold, Metric)` entries.
- Links with bandwidth below Threshold 1 are assigned the protocol maximum automatic metric (`4,261,412,864` in IS-IS; `4,294,967,296` in OSPF).

### 4.4 Explicit Override Precedence

- An explicitly advertised Generic Metric (`Metric-Type = 3`) overrides automatic calculation.
- In Interface Group Mode, **all** parallel links in the group MUST advertise an explicit Bandwidth Metric for the override to apply; partial advertisements across parallel links are ignored so that routers do not form inconsistent views.

## 5. Implementation and Interoperability Checklist

- Reject Generic Metric Sub-TLVs carrying legacy types `0`, `1`, or `2`.
- Enforce single-occurrence rules for FAEMB (`6`) and FAEMD (`7`) and mutual exclusion between FADRB (`8`) and FADBT (`9`).
- Preserve non-exclusion behavior when a link omits Maximum Link Bandwidth (FAEMB) or Min Unidirectional Link Delay (FAEMD).
- Clamp zero auto-calculated bandwidth metrics to `1` and enforce full-group consistency for explicit overrides in Interface Group Mode.
