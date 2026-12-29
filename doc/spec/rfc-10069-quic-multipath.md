# RFC 10069: Managing Multiple Paths for a QUIC Connection

- **Source**: [RFC 10069](https://www.rfc-editor.org/info/rfc10069/) (DOI: `https://doi.org/10.17487/RFC10069`)
- **Status**: Proposed Standard (IETF QUIC Working Group, Web and Internet Transport Area)
- **Published**: November 2026
- **Authors**: Y. Liu (Ed.), Y. Ma, Q. De Coninck (Ed.), O. Bonaventure, C. Huitema, M. Kuehlewind (Ed.)
- **Tracking**: Refs #21513, Refs #18437, Refs #20785

## 1. Architecture and Design

RFC 10069 extends QUIC version 1 (RFC 9000, RFC 9001, RFC 9002) to allow simultaneous usage of multiple network paths within a single QUIC connection (across distinct or identical 4-tuples, e.g., for Differentiated Services). Address discovery and packet scheduling algorithms are intentionally left out of scope.

- **Path Identifier (`Path ID`)**: Monotonically increasing 32-bit identifier (`0` for the initial path; maximum `2^32 - 1`), shared in both directions and **never reused** once abandoned.
- **Per-Path Packet Number Spaces**: Each `Path ID` maintains its own 1-RTT packet number space starting at `0`, enabling independent per-path loss detection and congestion control (RFC 9002).
- **Connection ID Binding**: Every Connection ID (CID) binds to exactly one `Path ID` (each path has its own CID sequence number space starting at `0`), and CIDs remain globally unique across the connection. Non-zero-length CIDs are mandatory when multipath is negotiated.
- **Client-Initiated Paths**: Only clients initiate new paths (by sending on an unused `Path ID` for which both peers have issued CIDs); servers validate new paths using standard `PATH_CHALLENGE`/`PATH_RESPONSE` and enforce anti-amplification and 1200-byte minimum MTU validation.

## 2. Negotiation and Cryptographic Packet Protection

### 2.1 Transport Parameter (`initial_max_path_id`)

- **ID**: `0x3e` (variable-length integer, max `2^32 - 1`; `0` enables multipath with no extra paths initially).
- Both endpoints MUST advertise `initial_max_path_id` to enable multipath; all new frames are **1-RTT only** (receiving them in other packet types MUST close the connection with `PROTOCOL_VIOLATION`).
- Values > `2^32 - 1` or cipher suites with AEAD nonce length < 12 bytes MUST fail with `TRANSPORT_PARAMETER_ERROR`.
- Advertising `initial_max_path_id` with a zero-length Source or Destination CID MUST fail with `PROTOCOL_VIOLATION`.
- `initial_max_path_id` MUST NOT be remembered for subsequent connections (0-RTT).

### 2.2 Modified 1-RTT AEAD Nonce Calculation

Because multiple packet number spaces share 1-RTT keys, the 96-bit `Path-and-Packet-Number (PPN)` is formed as:

```text
PPN (96 bits) = Path ID (32 bits, network byte order)
              || 0b00 (2 zero bits)
              || Reconstructed Packet Number (62 bits, network byte order)
Nonce = IV XOR left_pad_zeros(PPN, len(IV))
```

- **Key Phase Updates & Closing/Draining**: Endpoints SHOULD wait at least `3 * max(PTO across all paths)` before initiating a subsequent key update and SHOULD hold closing/draining states for at least `3 * max(PTO across all paths)`. RFC 9001 AEAD usage limits apply to the **aggregate** packets across all paths.

## 3. IANA Frame Types and Transport Error Codes

### 3.1 QUIC Frame Types (1-RTT Only)

| Type         | Frame Name                  | Purpose and Key Fields                                                                                     |
| :----------- | :-------------------------- | :--------------------------------------------------------------------------------------------------------- |
| `0x3e..0x3f` | `PATH_ACK`                  | Per-path ACK (`Path ID` + ACK fields; `0x3f` includes ECN counts). Legacy `ACK` maps to `Path ID 0`.       |
| `0x3e75`     | `PATH_ABANDON`              | Explicit path closure (`Path ID`, `Error Code`); immediately retires peer CIDs for that path.              |
| `0x3e76`     | `PATH_STATUS_BACKUP`        | Signals backup preference (`Path ID`, per-path monotonic `Path Status Sequence Number`).                   |
| `0x3e77`     | `PATH_STATUS_AVAILABLE`     | Signals active availability (`Path ID`, shared per-path `Path Status Sequence Number`).                    |
| `0x3e78`     | `PATH_NEW_CONNECTION_ID`    | Issues CID for a specific `Path ID` (`Path ID`, `Seq`, `Retire Prior To`, `CID`, `Stateless Reset Token`). |
| `0x3e79`     | `PATH_RETIRE_CONNECTION_ID` | Retires a CID for a specific `Path ID` without closing the path (`Path ID`, `Seq`).                        |
| `0x3e7a`     | `MAX_PATH_ID`               | Increases `Maximum Path Identifier` (<= `2^32 - 1`, >= `initial_max_path_id`).                             |
| `0x3e7b`     | `PATHS_BLOCKED`             | Informational signal that peer `Maximum Path Identifier` blocked opening a path.                           |
| `0x3e7c`     | `PATH_CIDS_BLOCKED`         | Informational signal that no unused CIDs exist for `Path ID` (`Path ID`, `Next Sequence Number`).          |

### 3.2 QUIC Transport Error Codes (for `PATH_ABANDON`)

| Value    | Code                          | Meaning                                             |
| :------- | :---------------------------- | :-------------------------------------------------- |
| `0x3e`   | `APPLICATION_ABANDON_PATH`    | Path abandoned at application request               |
| `0x3e75` | `PATH_RESOURCE_LIMIT_REACHED` | Transport resource limit prevented maintaining path |
| `0x3e76` | `PATH_UNSTABLE_OR_POOR`       | Unstable interface or poor path performance         |
| `0x3e77` | `NO_CID_AVAILABLE_FOR_PATH`   | No connection ID available for the path             |

## 4. Lifecycle, Recovery, and Security Invariants

- **Path Abandonment Retention**: Upon receiving `PATH_ABANDON`, the receiver MUST reply with `PATH_ABANDON` (if not already sent), immediately retire peer CIDs for that path, and SHOULD retain locally issued CID and packet-number state for **3 PTOs** to acknowledge in-flight packets on another path and avoid spurious Stateless Resets.
- **Bounds Enforcement**: Receiving any multipath frame with a `Path ID` exceeding the announced limit (or `PATH_CIDS_BLOCKED` with `Next Sequence Number` above expected) MUST close the connection with `PROTOCOL_VIOLATION`. Frames referencing an already-abandoned `Path ID` MUST be silently ignored.
- **Resource & DoS Protection**: Endpoints SHOULD defer full per-path state allocation until path validation succeeds, keep `initial_max_path_id` bounded, and pace concurrent path validations. Coupled congestion control (e.g., LIA RFC 6356 / OLIA) is advised when paths may share bottlenecks.
