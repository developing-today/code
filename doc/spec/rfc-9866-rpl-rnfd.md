# RFC 9866: Root Node Failure Detector (RNFD) for RPL

- **Status:** Proposed Standard (October 2025)
- **Author:** K. Iwanicki (University of Warsaw)
- **Working Group / Area:** IETF ROLL WG, Routing Area
- **DOI:** `10.17487/RFC9866`
- **Canonical URL:** https://www.rfc-editor.org/info/rfc9866/
- **Program Tracking:** Refs #21513, Refs #18437, Refs #20785 (Track F, F943-F945)

## 1. Purpose and Scope

RFC 9866 specifies the Root Node Failure Detector (RNFD), a collaborative
protocol extension to the Routing Protocol for Low-Power and Lossy Networks
(RPL, RFC 6550) that enables fast, distributed detection of LLN Border Router
(LBR / DODAG root) crashes. Without RNFD, RPL nodes can experience prolonged
routing blackholes and slow rank-poisoning convergence when a DODAG root fails
silently.

## 2. Node Roles and Local State Machine (Section 3.1, Section 5.3)

Every node participating in a DODAG Version assumes one of two roles:

- **Sentinel:** A direct neighbor of the DODAG root that actively monitors the
  root link and contributes local failure observations.
- **Acceptor:** Any non-Sentinel node that disseminates and aggregates RNFD
  state across the DODAG. The DODAG root itself is always an Acceptor.

Each node maintains a Local Observation of Root State (**LORS**):

| LORS State       | Valid Roles        | Semantics                                                                                                                                                                                              |
| ---------------- | ------------------ | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| `UP`             | Sentinel, Acceptor | Root is believed operational.                                                                                                                                                                          |
| `SUSPECTED DOWN` | Sentinel only      | Sentinel suspects root failure based on local link monitoring; contributes to `PositiveCFRC`.                                                                                                          |
| `LOCALLY DOWN`   | Sentinel only      | Sentinel concludes root is locally unreachable; contributes to `NegativeCFRC` (as well as `PositiveCFRC`).                                                                                             |
| `GLOBALLY DOWN`  | Sentinel, Acceptor | Consensus reached that root has crashed. Terminal state for the current DODAG Version; node MUST advertise `INFINITE_RANK` and detach from its preferred parent until a new DODAG Version is observed. |

## 3. Conflict-Free Replicated Counters (CFRCs) (Section 3.2, Sections 4.1-4.2)

RNFD tracks distributed Sentinel counts using two **Conflict-Free Replicated
Counters (CFRCs)** implemented as linear-counting bit arrays:

- `PositiveCFRC`: Counts Sentinels that have observed or confirmed the root as
  active/participating (or suspected).
- `NegativeCFRC`: Counts Sentinels that have transitioned to `LOCALLY DOWN`.

### 3.1 Algebraic and Merge Properties

- **Merge operator:** Bitwise OR (`A | B`).
- **Properties:** Idempotent, commutative, associative, and partially ordered
  under bit-subset inclusion.
- **Invariant:** `PositiveCFRC >= NegativeCFRC` (every bit set in
  `NegativeCFRC` is set in `PositiveCFRC`).
- **Cardinality estimation:** For a bit array of length `LT` bits with `L0`
  zero bits remaining, estimated count is:

  `ceil(-LT * ln(L0 / LT))`

## 4. RNFD Option Wire Format (Section 4.2, IANA Section 8)

RNFD state is carried in a new RPL Control Message Option inside link-local
DIO and DIS messages:

```
 0                   1                   2                   3
 0 1 2 3 4 5 6 7 8 9 0 1 2 3 4 5 6 7 8 9 0 1 2 3 4 5 6 7 8 9 0 1
+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+
|  Type = 0x0E  | Option Length |   PositiveCFRC (L/2 octets)   |
+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+
|             ...               |   NegativeCFRC (L/2 octets)   |
+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+
```

- **Option Type:** `0x0E` (registered in IANA RPL Control Message Options).
- **Option Length:** MUST be even (`0`, `2`, `4`, ...).
  - `Option Length = 0` signals that RNFD is **disabled** in the current DODAG
    Version.
  - Otherwise, each CFRC occupies `Option Length / 2` octets.
- **Effective bit length (`LT`):** The largest prime number strictly less than
  `8 * (Option Length / 2)`. Example: `Option Length = 16` gives 8 octets (64
  bits) per array, so `LT = 61` bits (remaining padding bits are zero).

## 5. Default Parameters and Operational Rules (Sections 5.4-5.8)

| Parameter                         | Default Value | Purpose                                                               |
| --------------------------------- | ------------- | --------------------------------------------------------------------- |
| `RNFD_CONSENSUS_THRESHOLD`        | `0.51`        | Ratio of `NegativeCFRC` to `PositiveCFRC` triggering `GLOBALLY DOWN`. |
| `RNFD_SUSPICION_GROWTH_THRESHOLD` | `0.12`        | Threshold controlling suspicion/dissemination acceleration.           |
| `RNFD_CFRC_SATURATION_THRESHOLD`  | `0.63`        | Bit-fill fraction above which a CFRC is considered saturated.         |

### 5.1 DODAG Version Progression and Array Sizing (Sections 5.4-5.6)

- If the root observes `GLOBALLY DOWN` (false positive) or CFRC saturation, the
  root MUST initiate a new DODAG Version (optionally with a larger CFRC bit
  length, or with `Option Length = 0` to deactivate RNFD).
- If a node receives an RNFD Option with a shorter `Option Length` than its
  local configuration for the same DODAG Version, it MUST ignore the option.
- If a node receives an RNFD Option with a longer `Option Length`, it extends
  its local arrays to match (or opts out of RNFD if memory-constrained).

### 5.2 Virtual DODAG Roots (Section 6.2)

RFC 9866 analyzes two virtual root deployment architectures:

- **Primary-backup virtual root:** RNFD detects primary crash and accelerates
  failover to the backup root via a new DODAG Version.
- **Active-active virtual root:** Sentinels monitoring different physical
  interfaces must coordinate failure criteria carefully so single-interface
  loss does not trigger premature `GLOBALLY DOWN` consensus.

## 6. Security Considerations (Section 7)

- Spoofed RNFD Options with high `NegativeCFRC` bits can cause a denial-of-
  service by forcing the DODAG into `GLOBALLY DOWN` (`INFINITE_RANK`).
- Deployments SHOULD enable RPL link-layer or message security (RFC 6550,
  RFC 7416) to authenticate DIO/DIS control messages carrying Option `0x0E`.
- A live root receiving spoofed or false-positive `GLOBALLY DOWN` indications
  can recover by incrementing the DODAG Version and, if attacks persist,
  deactivating RNFD via `Option Length = 0`.

## 7. Implementation Checklist

- [ ] Parse and serialize RPL Control Message Option `0x0E` in DIO/DIS.
- [ ] Enforce even `Option Length`, treat `0` as disabled, and compute `LT` as
      largest prime `< 8 * (Option Length / 2)`.
- [ ] Implement `PositiveCFRC` / `NegativeCFRC` bitwise-OR merge and linear
      counting cardinality estimator `ceil(-LT * ln(L0 / LT))`.
- [ ] Implement Sentinel/Acceptor LORS transitions (`UP`, `SUSPECTED DOWN`,
      `LOCALLY DOWN`, `GLOBALLY DOWN` with `INFINITE_RANK` and parent detachment).
- [ ] Apply default thresholds (`0.51`, `0.12`, `0.63`) and root recovery via
      DODAG Version increment.
