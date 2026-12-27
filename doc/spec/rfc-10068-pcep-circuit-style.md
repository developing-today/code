# RFC 10068: PCEP Extensions for Circuit Style Policies

- **Source**: [RFC 10068](https://www.rfc-editor.org/info/rfc10068/) (DOI: `https://doi.org/10.17487/RFC10068`)
- **Status**: Proposed Standard (IETF PCE Working Group, Routing Area)
- **Published**: November 2026
- **Authors**: S. Sidor, P. Maheshwari, A. Stone, L. Jalil, S. Peng
- **Tracking**: Refs #21513, Refs #18437, Refs #20785

## 1. Purpose and Scope

RFC 10068 extends base PCEP (RFC 5440) and Stateful PCE (RFC 8231) to support connection-oriented transport requirements -- specifically **Circuit Style (CS) SR Policies** -- while remaining compatible with any Path Setup Type. It introduces two orthogonal controls:

1. **Strict Hop-by-Hop Path Enforcement**: signaling in stateful PCEP that a path MUST consist exclusively of strict hops (Adjacency SIDs only for SR; Prefix SIDs MUST NOT be used).
2. **Path Modification Control (Path Persistency)**: preventing a PCE from altering the traversed hop sequence of an established LSP under automatic, topology-change, or even operator-triggered conditions.

**Path Modification Definition**: Instructing a PCC via `PCUpd` to use a path whose traversed network hops differ from the current path. Re-encoding the identical hop sequence (e.g., switching SID representation) or changing non-path attributes is NOT a path modification.

## 2. Wire Extensions and IANA Allocations

### 2.1 Capability Flags (`STATEFUL-PCE-CAPABILITY` TLV, RFC 8231)

| Bit Position | Flag Name                      | Meaning                                                      |
| :----------- | :----------------------------- | :----------------------------------------------------------- |
| `18`         | `STRICT-PATH-CAPABILITY`       | Support for `O`-bit (Strict-Path) in `LSP-EXTENDED-FLAG` TLV |
| `19`         | `PATH-MODIFICATION-CAPABILITY` | Support for `PATH-MODIFICATION` TLV in `LSPA` object         |

### 2.2 Strict-Path Flag (`LSP-EXTENDED-FLAG` TLV, RFC 9357)

- **Bit Position `4`** -- `O`-bit (`Strict-Path Flag`): when `1`, requires a path composed exclusively of strict hops. Only valid in stateful messages (`PCRpt`, `PCUpd`, `PCInitiate`); stateless `PCReq`/`PCRep` continue using the `RP` object `O`-bit (RFC 5440 Section 7.4.1).

### 2.3 `PATH-MODIFICATION` TLV (in `LSPA` Object)

- **TLV Type**: `72` (`PATH-MODIFICATION TLV`), **Length**: `4` octets.
- **Fields**: 16-bit `Reserved` (zero on transmit, ignored on receipt) + 16-bit `Flags`:
  - Bits `0-13`: Unassigned (zero on transmit, ignored on receipt).
  - Bit `14` (`P`, Permanent): if `1`, PCE MUST NOT modify the path even if it becomes invalidated or violates constraints; ignored when `F = 1`.
  - Bit `15` (`F`, Force): if `1`, PCE MUST NOT modify the path for any reason, including explicit operator triggers.
- Only the **first instance** of `PATH-MODIFICATION` TLV in an `LSPA` object MUST be processed; subsequent instances MUST be ignored.

### 2.4 PCEP-ERROR Allocation

- `Error-Type = 19` (`Invalid Operation`), `Error-Value = 35` (`Path modification is blocked by constraint`).

## 3. Normative Procedures

### 3.1 Strict Path Enforcement

- Both peers MUST advertise `STRICT-PATH-CAPABILITY` (`bit 18 = 1`) during session establishment before setting the `LSP-EXTENDED-FLAG` `O`-bit to `1`. Receiving `O = 1` without support MUST trigger `PCErr` with `Error-Type = 2` (`Capability not supported`).
- For SR paths (RFC 8664) with `O = 1`, the PCE MUST use only SIDs that explicitly specify adjacencies (Adjacency SIDs SHOULD be used; Prefix SIDs MUST NOT be used even when only one adjacency exists).
- For PCE-initiated LSPs, if the PCE sets `O = 1` in `PCInitiate`/`PCUpd`, the PCC MUST echo `O = 1` in `PCRpt`. For PCC-initiated LSPs requesting `O = 1`, the PCE MUST echo `O = 1` in `PCUpd`.

### 3.2 Path Modification Matrix

Regardless of `P` and `F` flags, a PCE may always tear down an LSP (e.g., `PCUpd` with an empty ERO) or bring it back up with its prior path, and may re-encode the exact same traversed link sequence.

| `PATH-MODIFICATION` TLV State | Topology / Reopt Trigger (Path Valid) | Path Invalidated | Explicit Operator Trigger |
| :---------------------------- | :------------------------------------ | :--------------- | :------------------------ |
| Absent                        | Allowed (local policy)                | Allowed          | Allowed                   |
| Present, `P=0, F=0`           | Blocked                               | Allowed          | Allowed                   |
| Present, `P=1, F=0`           | Blocked                               | Blocked          | Allowed                   |
| Present, `F=1` (`P` ignored)  | Blocked                               | Blocked          | Blocked                   |

- Unrecognized `PATH-MODIFICATION` TLV is ignored per RFC 5440 Section 7.1; recognized-but-unsupported triggers `PCErr` `Error-Type = 2`.
- PCCs MUST reflect active `PATH-MODIFICATION` flags in `PCRpt` to all connected PCEs.
- If a PCC receives a `PCUpd` attempting a blocked path modification, it MUST reject the update, retain the existing path, and send `PCErr` `Error-Type = 19`, `Error-Value = 35`.

## 4. Security and Operational Considerations

- **Tampering Risk**: Without session integrity protection, an attacker could inject `PATH-MODIFICATION` constraints to freeze an invalidated path and cause sustained traffic drops. Activating these extensions only over TLS-secured PCEP sessions (RFC 8253, RFC 9916, BCP 195 / RFC 9325) within a single administrative domain is RECOMMENDED.
- **Operations & YANG**: PCEs SHOULD provide global capability toggles, explicit operator triggers for `P=1, F=0` recovery, and monitoring/YANG notifications (augmenting RFC 9826) when an LSP violates constraints while modification is blocked.
