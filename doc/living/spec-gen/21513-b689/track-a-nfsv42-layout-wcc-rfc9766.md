# RFC 9766: Extensions for Weak Cache Consistency in NFSv4.2's Flexible File Layout (Track A, A913-A915)

- **Batch:** `21513-b689` (Track A: `A913`, `A914`, `A915`)
- **Primary Source:** RFC 9766, _Extensions for Weak Cache Consistency in NFSv4.2's Flexible File Layout_ (T. Haynes, T. Myklebust, IETF NFSV4 WG, April 2025, Proposed Standard; extends NFSv4.2 RFC 7862 / RFC 7863 and RFC 8435 per RFC 8178) - https://www.rfc-editor.org/info/rfc9766/
- **Issue References:** Refs #21513, Refs #18437, Refs #20785

## 1. Motivation and Operation 77 (`LAYOUT_WCC`) Wire Contract (A913)

In pNFS Flexible File Layouts (RFC 8435) backed by NFSv3 data servers (DS), clients are restricted to data operations (`READ`, `WRITE`, `COMMIT`) while the metadata server (MDS) otherwise has to poll DS instances via costly NFSv3 `GETATTR` calls to learn modified `size`, `mtime`, `ctime`, or `atime`. RFC 9766 introduces optional NFSv4.2 **Operation 77 (`LAYOUT_WCC`)** so clients can forward NFSv3 Weak Cache Consistency (WCC) post-operation attributes directly to the MDS.

### 1.1 XDR Operation Arguments and Result (Sections 3.1-3.3)

```text
struct LAYOUT_WCC4args {
    stateid4    lowa_stateid;
    layouttype4 lowa_type;
    opaque      lowa_body<>;
};

struct LAYOUT_WCC4res {
    nfsstat4    lowr_status;
};
```

- **Target identification:** The current filehandle (`CURRENT_FH`) plus `lowa_stateid` identify the layout; `lowa_type` comes from the IANA `pNFS Layout Types` registry.
- **Weak consistency semantics:** Both client and MDS may ignore WCC attributes; the MDS MAY use them to skip NFSv3 `GETATTR` probes or still query DS instances for stronger consistency. Because server acceptance is optional, `LAYOUT_WCC4res` returns only `lowr_status` (no `bitmap4`).
- **Optional extension (Section 3.6):** `LAYOUT_WCC` is OPTIONAL for both NFSv4.2 (RFC 7863) and Flexible File Layout (RFC 8435).

## 2. Attribute Mappings, Triggers, and Flexible File Layout Payload (A914)

### 2.1 Mandatory NFSv3-to-NFSv4.2 Attribute Mapping (Section 3.4.2)

`LAYOUT_WCC` MUST provide all 8 mapped attributes to the MDS (`uid` and `gid` are stringified into `owner` and `owner_group` so the MDS can reconcile permission mismatches on `NFS4ERR_ACCESS`):

| NFSv3 WCC Attribute | NFSv4.2 `fattr4` Attribute |
| :------------------ | :------------------------- |
| `size`              | `size`                     |
| `used`              | `space_used`               |
| `mode`              | `mode`                     |
| `uid`               | `owner`                    |
| `gid`               | `owner_group`              |
| `atime`             | `time_access`              |
| `mtime`             | `time_modify`              |
| `ctime`             | `time_metadata`            |

### 2.2 Recommended Client Invocation Triggers (Section 3.4.1)

1. Alongside `GETATTR` for any of `size`, `space_used`, `change`, `time_access`, `time_metadata`, or `time_modify`.
2. When reporting `NFS4ERR_ACCESS` via `LAYOUTRETURN` or `LAYOUTERROR` (conveying DS `uid`/`gid` from the failing NFSv3 `READ`/`WRITE`/`COMMIT` WCC).
3. When sending `SETATTR` to refresh proxied times (RFC 9754 Section 5) so the MDS can correlate subsequent modifications.

### 2.3 Flexible File Layout Body (`ff_layout_wcc4`, Section 3.7)

```text
struct ff_data_server_wcc4 {
    deviceid4 ffdsw_deviceid;
    stateid4  ffdsw_stateid;
    nfs_fh4   ffdsw_fh_vers<>;
    fattr4    ffdsw_attributes;
};

struct ff_mirror_wcc4 {
    ff_data_server_wcc4 ffmw_data_servers<>;
};

struct ff_layout_wcc4 {
    ff_mirror_wcc4 fflw_mirrors<>;
};
```

- **1-to-1 structural correspondence** with RFC 8435 Section 5.1: `ff_data_server4 -> ff_data_server_wcc4`, `ff_mirror4 -> ff_mirror_wcc4`, `ff_layout4 -> ff_layout_wcc4`.
- **Composite key requirement:** Positional matching is insufficient (clients may omit unchanged mirrors or submit empty attribute masks). All three fields -- `ffdsw_deviceid`, `ffdsw_stateid`, and `ffdsw_fh_vers` -- are required to uniquely identify each data file on a storage device.
- `ffdsw_attributes` is processed analogously to `obj_attributes` in `SETATTR` (RFC 8881 Section 18.30).

## 3. Allowed Errors, XDR Extraction, and Verification Assertions (A915)

### 3.1 Valid Error Codes (Section 3.5)

No new NFSv4 error codes are defined; `LAYOUT_WCC` permits 27 existing RFC 8881 Section 15.1 errors: `NFS4ERR_ADMIN_REVOKED`, `NFS4ERR_BADXDR`, `NFS4ERR_BAD_STATEID`, `NFS4ERR_DEADSESSION`, `NFS4ERR_DELAY`, `NFS4ERR_DELEG_REVOKED`, `NFS4ERR_EXPIRED`, `NFS4ERR_FHEXPIRED`, `NFS4ERR_GRACE`, `NFS4ERR_INVAL`, `NFS4ERR_ISDIR`, `NFS4ERR_MOVED`, `NFS4ERR_NOFILEHANDLE`, `NFS4ERR_NOTSUPP`, `NFS4ERR_NO_GRACE`, `NFS4ERR_OLD_STATEID`, `NFS4ERR_OP_NOT_IN_SESSION`, `NFS4ERR_REP_TOO_BIG`, `NFS4ERR_REP_TOO_BIG_TO_CACHE`, `NFS4ERR_REQ_TOO_BIG`, `NFS4ERR_RETRY_UNCACHED_REP`, `NFS4ERR_SERVERFAULT`, `NFS4ERR_STALE`, `NFS4ERR_TOO_MANY_OPS`, `NFS4ERR_UNKNOWN_LAYOUTTYPE`, `NFS4ERR_WRONG_CRED`, `NFS4ERR_WRONG_TYPE`. On error, the MDS may ignore the entire operation or partially apply valid payload portions.

### 3.2 Security, IANA, and Conformance Assertions (Sections 5 & 6)

- No new IANA actions and no new security considerations beyond RFC 8435.
- **Verification assertions:**
  - XDR encoder/decoder round-trips Operation `77` (`LAYOUT_WCC4args`/`LAYOUT_WCC4res`) and `ff_layout_wcc4` cleanly against RFC 7863 base types.
  - Client WCC builder includes all 8 required attributes with stringified `owner` and `owner_group`.
  - MDS matcher keys updates by the full 3-tuple `(ffdsw_deviceid, ffdsw_stateid, ffdsw_fh_vers)` rather than array index, handling sparse mirror subsets and empty attribute masks.
