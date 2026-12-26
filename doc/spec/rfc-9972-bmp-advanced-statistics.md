# RFC 9972: Advanced BGP Monitoring Protocol (BMP) Statistics Types

- **Document:** [RFC 9972](https://www.rfc-editor.org/info/rfc9972/)
- **Status:** Proposed Standard (IETF Standards Track)
- **Working Group / Area:** GROW / Operations and Management (OPS)
- **Published:** May 2026
- **DOI:** `10.17487/RFC9972`
- **Authors:** M. Srivastava (Ed., HPE), Y. Liu (China Mobile), C. Lin (Ed., New H3C), J. Li (China Mobile)
- **Tracking:** `Refs #21513`, `Refs #18437`, `Refs #20785`

## 1. Purpose and Scope

RFC 9972 defines 24 new BGP Monitoring Protocol (BMP) Statistics Report TLV
types to expand operational visibility into Adj-RIB-In, Loc-RIB, and Adj-RIB-Out
state beyond the original statistics defined in RFC 7854 and RFC 8671. The
extensions enable BGP monitoring stations to observe inbound/outbound policy
accepts and rejects, Route Flap Damping (RFD) suppression, Graceful Restart (GR)
and Long-Lived Graceful Restart (LLGR) staleness, received-route and
license-customized capacity headroom, maximum `AS_PATH` length rejections, and
RPKI Route Origin Validation (ROV) state distributions.

## 2. TLV Encoding and Framing Rules (Section 3.1)

RFC 9972 reuses the existing BMP Statistics Report message TLV layout from
RFC 7854 (`Stat Type` 2 bytes, `Stat Len` 2 bytes, `Stat Data` variable). Every
newly defined statistics type uses a **64-bit unsigned integer Gauge** rather
than a 32-bit counter.

| Scope                              | `Stat Len` | `Stat Data` Layout                               | Uniqueness & Inclusion Rules                                                                                       |
| ---------------------------------- | ---------- | ------------------------------------------------ | ------------------------------------------------------------------------------------------------------------------ |
| Global Statistics                  | `8`        | 8-byte unsigned Gauge                            | Each global `Stat Type` MUST appear at most once per Statistics Report.                                            |
| Per-AFI/SAFI Statistics (RFC 4760) | `11`       | 2-byte AFI + 1-byte SAFI + 8-byte unsigned Gauge | No duplicate `(AFI, SAFI)` pairs per `Stat Type`; MUST NOT be included when no data exists for that `(AFI, SAFI)`. |

Additional framing constraints:

- **Loc-RIB Applicability:** For statistics types that may apply to Loc-RIB
  (Types `26`, `27`, `28`, `31`, and `32`), the BMP Per-Peer Header `Peer Type`
  MUST be set to `3` (Loc-RIB Instance Peer, RFC 9069).
- **Unknown Type Handling:** A BMP monitoring station receiving an unrecognized
  `Stat Type` MUST ignore it without disrupting the BMP session.

## 3. IANA BMP Statistics Types Registry Additions (Sections 3.2, 3.3, 4, 8)

IANA assigns 24 new values in the `BMP Statistics Types` registry. Types `24`
and `25` are not assigned by RFC 9972.

### 3.1 Adj-RIB-In and Loc-RIB Statistics Types (18 Types)

| Stat Type | Scope (`Stat Len`)  | RIB Applicability                   | Semantic Definition                                                                                                                           |
| --------- | ------------------- | ----------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------- |
| `18`      | Global (`8`)        | Adj-RIB-In (pre-policy)             | Number of routes in Adj-RIB-In pre-policy; mirrors Type `7` with explicit pre-policy scope.                                                   |
| `19`      | Per-AFI/SAFI (`11`) | Adj-RIB-In (pre-policy)             | Number of routes in Adj-RIB-In pre-policy per AFI/SAFI; mirrors Type `9` with explicit pre-policy scope.                                      |
| `20`      | Global (`8`)        | Adj-RIB-In (post-policy)            | Number of routes in Adj-RIB-In post-policy.                                                                                                   |
| `21`      | Per-AFI/SAFI (`11`) | Adj-RIB-In (post-policy)            | Number of routes in Adj-RIB-In post-policy per AFI/SAFI.                                                                                      |
| `22`      | Per-AFI/SAFI (`11`) | Adj-RIB-In (pre-policy)             | Number of routes rejected by inbound policy per AFI/SAFI (64-bit Gauge, unlike Type `0` 32-bit counter).                                      |
| `23`      | Per-AFI/SAFI (`11`) | Adj-RIB-In (post-policy)            | Number of routes accepted by inbound policy per AFI/SAFI.                                                                                     |
| `26`      | Per-AFI/SAFI (`11`) | Adj-RIB-In (post-policy) or Loc-RIB | Number of routes suppressed by Route Flap Damping (RFC 2439).                                                                                 |
| `27`      | Per-AFI/SAFI (`11`) | Adj-RIB-In (post-policy) or Loc-RIB | Number of routes marked stale via Graceful Restart (RFC 4724).                                                                                |
| `28`      | Per-AFI/SAFI (`11`) | Adj-RIB-In (post-policy) or Loc-RIB | Number of routes marked stale via Long-Lived Graceful Restart (RFC 9494).                                                                     |
| `29`      | Global (`8`)        | Adj-RIB-In (post-policy)            | Number of routes remaining before reaching the configured received-route threshold (RFC 4271 Section 6.7).                                    |
| `30`      | Per-AFI/SAFI (`11`) | Adj-RIB-In (post-policy)            | Number of routes remaining per AFI/SAFI before reaching the received-route threshold (RFC 4271 Section 6.7).                                  |
| `31`      | Global (`8`)        | Adj-RIB-In (post-policy) or Loc-RIB | Number of routes remaining before reaching a license-customized route threshold; MUST NOT be reported if no hard license limit exists.        |
| `32`      | Per-AFI/SAFI (`11`) | Adj-RIB-In (post-policy) or Loc-RIB | Number of routes remaining per AFI/SAFI before reaching a license-customized threshold; MUST NOT be reported if no hard license limit exists. |
| `33`      | Global (`8`)        | Adj-RIB-In (pre-policy)             | Number of routes rejected due to exceeding maximum `AS_PATH` length.                                                                          |
| `34`      | Per-AFI/SAFI (`11`) | Adj-RIB-In (pre-policy)             | Number of routes rejected per AFI/SAFI due to exceeding maximum `AS_PATH` length.                                                             |
| `35`      | Per-AFI/SAFI (`11`) | Adj-RIB-In (post-policy)            | Number of routes with RPKI ROV state `Invalid` (RFC 6811).                                                                                    |
| `36`      | Per-AFI/SAFI (`11`) | Adj-RIB-In (post-policy)            | Number of routes with RPKI ROV state `Valid` (RFC 6811).                                                                                      |
| `37`      | Per-AFI/SAFI (`11`) | Adj-RIB-In (post-policy)            | Number of routes with RPKI ROV state `NotFound` (RFC 6811).                                                                                   |

### 3.2 Adj-RIB-Out Statistics Types (6 Types)

| Stat Type | Scope (`Stat Len`)  | RIB Applicability         | Semantic Definition                                                               |
| --------- | ------------------- | ------------------------- | --------------------------------------------------------------------------------- |
| `38`      | Per-AFI/SAFI (`11`) | Adj-RIB-Out (pre-policy)  | Number of routes rejected by outbound policy per AFI/SAFI.                        |
| `39`      | Global (`8`)        | Adj-RIB-Out (pre-policy)  | Number of routes filtered due to exceeding maximum `AS_PATH` length.              |
| `40`      | Per-AFI/SAFI (`11`) | Adj-RIB-Out (pre-policy)  | Number of routes filtered per AFI/SAFI due to exceeding maximum `AS_PATH` length. |
| `41`      | Per-AFI/SAFI (`11`) | Adj-RIB-Out (post-policy) | Number of routes with RPKI ROV state `Invalid` (RFC 6811).                        |
| `42`      | Per-AFI/SAFI (`11`) | Adj-RIB-Out (post-policy) | Number of routes with RPKI ROV state `Valid` (RFC 6811).                          |
| `43`      | Per-AFI/SAFI (`11`) | Adj-RIB-Out (post-policy) | Number of routes with RPKI ROV state `NotFound` (RFC 6811).                       |

## 4. Implementation, Operational, and Security Requirements (Sections 5-7)

1. **Backward Compatibility:** Implementations are RECOMMENDED to emit pairs
   `(7, 18)` and `(9, 19)` simultaneously so legacy BMP stations continue to
   function while updated collectors transition to explicit pre-policy gauges.
2. **Feature-Gated Emission:** Feature-specific statistics types (`26`-`37` and
   `39`-`43`) SHOULD only be transmitted when the corresponding BGP feature
   (RFD, GR/LLGR, route limits, license limits, max `AS_PATH`, or RPKI ROV) is
   enabled on the router.
3. **Convergence Priority:** During Graceful Restart or LLGR events, routers
   SHOULD prioritize BGP routing convergence over generating Types `27` and `28`
   statistics reports.
4. **Discrepancy Handling:** Monitoring stations detecting gauge discontinuities
   or discrepancies between a global gauge and the sum of its per-AFI/SAFI
   gauges SHOULD log a warning without terminating or disrupting the BMP
   protocol session.
5. **Rate Limiting:** Implementations SHOULD rate-limit BMP Statistics Report
   generation to prevent telemetry bursts from exhausting router control-plane
   or collector resources.

## 5. Verification Checklist for Implementations

- Validate exact `Stat Len` (`8` for global, `11` for per-AFI/SAFI) and reject
  or ignore malformed TLV lengths cleanly.
- Reject duplicate global `Stat Type` entries and duplicate `(AFI, SAFI)` tuples
  within a single Statistics Report.
- Enforce `Peer Type == 3` when interpreting Loc-RIB scoped reports for Types
  `26`, `27`, `28`, `31`, and `32`.
- Confirm Types `31` and `32` are omitted whenever no hard license route limit
  is configured.
- Verify unrecognized `Stat Type` values are ignored without tearing down the
  BMP session.
