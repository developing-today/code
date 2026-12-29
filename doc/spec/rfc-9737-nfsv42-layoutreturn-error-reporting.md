# RFC 9737: Reporting Errors in NFSv4.2 via LAYOUTRETURN

- **Status:** Proposed Standard (IETF Standards Track)
- **Published:** February 2025
- **Working Group / Area:** NFSV4 (Web and Internet Transport Area)
- **Authors:** T. Haynes, T. Myklebust
- **Canonical Source:** https://www.rfc-editor.org/info/rfc9737/
- **DOI:** https://doi.org/10.17487/RFC9737
- **Extends:** NFSv4.2 (RFC 7862, XDR RFC 7863 / RFC 4506, extension process RFC 8178) and pNFS Flexible File Layout (RFC 8435, RFC 8881)

## 1. Purpose and Scope

In pNFS Flexible File Layout (RFC 8435) deployments with client-side mirroring, a client may perform WRITE operations to Data Servers (DSs) while the Metadata Server (MDS) restarts. Under RFC 8881 Section 12.7.4, existing layout stateids become invalid on MDS restart and new layouts cannot be acquired during the grace recovery period, leaving the client unable to submit `LAYOUTRETURN` with `ff_ioerr4` error records. Without error reports, the MDS had to assume mirror corruption and resilver blindly. RFC 9737 extends NFSv4.2 so clients can report DS I/O errors during the grace period using the all-zeros anonymous stateid in `LAYOUTRETURN`.

## 2. Layout State Recovery and Stateid Semantics

- **Anonymous stateid acceptance:** During the grace period, the MDS MUST accept the all-zeros anonymous stateid (RFC 8881 Section 8.2.3) in `lrf_stateid` of `LAYOUTRETURN` (RFC 8881 Section 18.44.1) carrying `ff_ioerr4` (RFC 8435 Section 9.1.1) so the MDS can identify healthy vs. errored mirrors for resilvering.
- **During grace period:** If a client sends any `lrf_stateid` other than the all-zeros anonymous stateid in `LAYOUTRETURN`, the MDS MUST respond with `NFS4ERR_GRACE` (RFC 8881 Section 15.1.9.2).
- **After grace period:** If a client sends the all-zeros anonymous stateid in `lrf_stateid`, the MDS MUST respond with `NFS4ERR_NO_GRACE` (RFC 8881 Section 15.1.9.3).
- **Reply `seqid` invariance:** When replying to a `LAYOUTRETURN` whose `lrf_stateid` is all zeros, the MDS MUST NOT bump the `seqid` of `lorr_stateid`.
- **Mirror-set mismatch:** If the layout returned in `LAYOUTRETURN` does not match the current mirror instances for the file, the MDS MUST ignore the `LAYOUTRETURN` and resilver the file.
- **Unrecovered files:** The MDS MUST resilver any file that is neither explicitly recovered via `OPEN` with `CLAIM_PREVIOUS` nor reported with errors via `LAYOUTRETURN` (indicating probable client restart/state loss).

## 3. Write Intents and Resilvering Rules

A **write intent** begins when a client opens a file and obtains `LAYOUTIOMODE4_RW` from the MDS. The MDS MUST durably track both outstanding write intents and resilvering intents across restarts (if the MDS restarts again during grace, it MUST replay recovery for write intents or restart resilvering for resilvering intents).

| Client Recovery Outcome Before Grace Ends                   | Required MDS Action                   |
| :---------------------------------------------------------- | :------------------------------------ |
| Reclaims file (`CLAIM_PREVIOUS`) and reports no errors      | MUST NOT resilver the file            |
| Reports DS I/O error via `LAYOUTRETURN` (all-zeros stateid) | MUST resilver using healthy mirror(s) |
| Neither reclaims nor reports error before grace period ends | MUST resilver the file                |

### 3.1 Resilvering Sequence and Concurrency Constraints

1. Fence the file (RFC 8435 Section 2.2).
2. Record the durable need to resilver.
3. Release the client's write intent.
4. Start resilvering only once **zero** clients hold active write intents on the file (MDS MUST NOT resilver while any write intent remains open).
5. If the MDS allows client I/O during resilvering (e.g., via a proxy server copying a healthy mirror to a new mirror instance while applying incoming writes), the client MUST observe the same layout mirror set after MDS recovery as before, and any inserted proxy server MUST remain in the layout until the grace period finishes.

## 4. Version Mismatch, Security, and IANA Considerations

- **Backward compatibility:** If a client does not use this extension, the MDS functions normally. If a client sends an all-zeros `lrf_stateid` `LAYOUTRETURN` to an MDS that does not support RFC 9737, the MDS MUST reply `NFS4ERR_BAD_STATEID`, and the client should fall back to legacy behavior (not reporting errors during grace).
- **Security:** No new security considerations beyond RFC 7862.
- **IANA:** No IANA actions.

## 5. Conformance Checklist

1. MDS accepts all-zeros `lrf_stateid` in `LAYOUTRETURN` during grace and does not increment `lorr_stateid.seqid`.
2. MDS enforces `NFS4ERR_GRACE` (non-zero stateid during grace) and `NFS4ERR_NO_GRACE` (all-zeros stateid after grace).
3. MDS tracks write intents and resilvering intents durably across nested restarts and defers resilvering until all write intents clear.
4. Client treats `NFS4ERR_BAD_STATEID` during grace `LAYOUTRETURN` as an unsupported MDS and falls back cleanly.
