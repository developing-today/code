# Research Supplement: Track E (E904-E906) -- RFC 9737 Reporting Errors in NFSv4.2 via LAYOUTRETURN

- **Batch**: `21513-b684` (`offset-producer-seat`)
- **Workstream**: Continuation target `developing-today/code #21513` (Refs #21513, #18437, #20785)
- **Primary Source**: [RFC 9737: Reporting Errors in NFSv4.2 via LAYOUTRETURN](https://www.rfc-editor.org/info/rfc9737/) (Proposed Standard, February 2025; T. Haynes, T. Myklebust; NFSV4 WG)
- **Related Standards**: RFC 8435 (pNFS Flexible File Layout), RFC 8881 (NFSv4.1), RFC 7862 (NFSv4.2), RFC 8178 (NFSv4 Extension Rules)

## 1. Executive Summary

RFC 9737 extends the Parallel NFS (pNFS) Flexible File Layout (RFC 8435) for NFSv4.2 so clients performing client-side mirroring can report data-server (DS) I/O errors during a metadata server (MDS) restart grace period. Previously, invalidation of layout stateids across an MDS reboot prevented clients from issuing `LAYOUTRETURN` with `ff_ioerr4` error records during grace recovery, forcing the MDS to assume mirror inconsistency and blindly resilver files. RFC 9737 solves this by requiring the MDS to accept the all-zeros anonymous stateid in `LAYOUTRETURN` strictly during the grace period, enabling targeted resilvering from known-good mirrors.

## 2. Grace-Period Recovery & Stateid Semantics (E904)

### 2.1 Anonymous Stateid Protocol Rules (Section 2)

- During the MDS restart grace period, clients MUST stop normal layout I/O (RFC 8881 Section 12.7.4), and prior layout stateids are no longer valid.
- To report DS write errors that occurred during the MDS outage, the client sends `LAYOUTRETURN` carrying `ff_ioerr4` error details with `lrf_stateid` set to the **anonymous stateid of all zeros** (RFC 8881 Section 8.2.3).
- **Strict Grace-Window Enforcement**:
  - During the grace period, any `lrf_stateid` other than all zeros MUST fail with `NFS4ERR_GRACE`.
  - After the grace period ends, an all-zeros `lrf_stateid` MUST fail with `NFS4ERR_NO_GRACE`.
- When replying to an anonymous-stateid `LAYOUTRETURN`, the MDS MUST NOT increment the `seqid` of `lorr_stateid`.
- If the layout reported in `LAYOUTRETURN` does not match the current mirror instances for the file, the MDS MUST ignore the `LAYOUTRETURN` and resilver the file.

### 2.2 Write-Intent Tracking & Resilvering Trigger (Section 2.1)

The MDS MUST persist and replay outstanding write intents (`LAYOUTIOMODE4_RW`) and resilvering intents across restarts:

1. Client reclaims with `CLAIM_PREVIOUS` and reports no errors -> MDS MUST NOT resilver.
2. Client reports an error via anonymous `LAYOUTRETURN` -> MDS MUST fence the file (RFC 8435 Section 2.2), record resilvering intent, release the write intent, and start resilvering once all write intents clear.
3. Client neither reclaims nor reports an error before grace ends -> MDS MUST resilver (defaulting to conservative recovery).
4. If the MDS allows I/O during resilvering (e.g., via an inserted proxy server copying a good mirror), the client MUST retain the same layout set until the grace period finishes.

## 3. Backward Compatibility & Version Negotiation (E905)

Section 2.2 defines a clean capability probe without adding new protocol versions:

- Clients that do not send anonymous `LAYOUTRETURN` experience unchanged MDS behavior.
- An older MDS that does not implement RFC 9737 MUST return `NFS4ERR_BAD_STATEID`; upon receiving `NFS4ERR_BAD_STATEID` during grace recovery, a client falls back gracefully to the legacy behavior (omitting error reports so the MDS resilvers conservatively).

## 4. Relevance to `developing-today/code` (`pkgs/id`) (E906)

1. **Separated Metadata & Blob-Store Recovery**: In distributed `pkgs/id` deployments where metadata coordinators restart while peers continue writing to mirrored blob/object stores, RFC 9737's grace-window anonymous error-reporting pattern avoids unnecessary full-replica rebuilds while staying safe-by-default on missing reports.
2. **Idempotent Crash-Safe Intents**: Persisting both active write intents and pending repair intents before releasing leases guarantees that a second coordinator crash mid-recovery never loses track of dirty mirrors.
3. **Graceful Error-Code Fallback**: Probing a new recovery extension and falling back cleanly on a deterministic rejection code (`NFS4ERR_BAD_STATEID`) lets `pkgs/id` roll out sync-recovery optimizations without flag-day upgrades.

## 5. Verification Notes

This research supplement is documentation-only (`compiled_by_producer: false`). Landing verification should confirm that the primary RFC URL resolves, all NFSv4 error codes (`NFS4ERR_GRACE`, `NFS4ERR_NO_GRACE`, `NFS4ERR_BAD_STATEID`) match RFC 9737 Section 2, and the file introduces no broken links or non-ASCII characters.
