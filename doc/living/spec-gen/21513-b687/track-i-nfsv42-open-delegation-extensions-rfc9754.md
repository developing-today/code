# Track I (I907-I909): Extensions for Opening and Delegating Files in NFSv4.2 (RFC 9754)

- Batch: `21513-b687` (`offset-producer-seat`)
- Continuation Target: `developing-today/code #21513` (`Refs #21513`, `Refs #18437`, `Refs #20785`)
- Primary Source: [RFC 9754: Extensions for Opening and Delegating Files in NFSv4.2](https://www.rfc-editor.org/info/rfc9754/) (T. Haynes, T. Myklebust, IETF NFSV4 WG, March 2025, Proposed Standard; extends NFSv4.2 / RFC 7862 / RFC 7863)

## 1. I907: Offline File Detection and OPEN Feature Probing

RFC 9754 introduces XDR extensions (following RFC 8178) so NFSv4.2 clients avoid unintended data recall and can probe optional `OPEN` flags per `fsid`:

- **`fattr4_offline` (`FATTR4_OFFLINE = 83`, `bool`)**: Allows `GETATTR`/`READDIR` to detect files archived on tape or cloud storage without triggering costly `OPEN` or pNFS `LAYOUTGET` retrieval.
- **`fattr4_open_arguments` (`FATTR4_OPEN_ARGUMENTS = 86`, `open_arguments4`)**: Exposes five `bitmap4` fields (`oa_share_access`, `oa_share_deny`, `oa_share_access_want`, `oa_open_claim`, `oa_create_mode`) scoped to matching `fsid`.
  - If a server responds `NFS4ERR_ATTRNOTSUPP` to `fattr4_open_arguments`, the client MUST assume all new optional `OPEN` extensions are unsupported.
  - Servers MUST mark currently `REQUIRED` flags as supported; flags may only promote from `OPTIONAL` to `REQUIRED` on a minor-version increment.

## 2. I908: OPEN XOR Delegation Stateid Optimization

- **Flag & Result Codes (Sections 3.1, 4)**:
  - Request flag: `OPEN4_SHARE_ACCESS_WANT_OPEN_XOR_DELEGATION = 0x200000` (enum value `21`).
  - Result flag: `OPEN4_RESULT_NO_OPEN_STATEID = 0x00000010`; when set, `OPEN4resok.stateid` MUST be the special all-zero stateid because the delegation stateid alone authorizes `READ`, `WRITE`, `LOCK`, and `LAYOUTGET`.
- **Hint Semantics & Upgrade Safety**: If the client already holds an open stateid (e.g., upgrading read-only to read-write), the server SHOULD ignore `OPEN4_SHARE_ACCESS_WANT_OPEN_XOR_DELEGATION` and return both the upgraded open stateid and the delegation stateid to avoid stale seqids.
- **Latency Impact (Section 4.1)**: Eliminating the synchronous `CLOSE` compound on a create/write workload cuts synchronous operations by 33% (3 -> 2) and total operations by 25% (4 -> 3), leaving only asynchronous `DELEGRETURN`.

## 3. I909: Proxying Access and Modify Timestamps on Delegations

- **XDR Additions (Section 5.2)**:
  - `FATTR4_TIME_DELEG_ACCESS = 84` (`fattr4_time_deleg_access`)
  - `FATTR4_TIME_DELEG_MODIFY = 85` (`fattr4_time_deleg_modify`)
  - `OPEN4_SHARE_ACCESS_WANT_DELEG_TIMESTAMPS = 0x100000` (enum value `20`)
  - `open_delegation_type4`: `OPEN_DELEGATE_READ_ATTRS_DELEG = 4`, `OPEN_DELEGATE_WRITE_ATTRS_DELEG = 5`.
- **Operation Restrictions & Ordering (Section 5)**:
  - `fattr4_time_deleg_access` and `fattr4_time_deleg_modify` are INVALID in `GETATTR`, `VERIFY`, and `NVERIFY`; they are valid only in `CB_GETATTR` and `SETATTR` by a delegation holder.
  - `SETATTR` flushing proxied timestamps SHOULD execute either in a separate compound before `DELEGRETURN` or earlier in the same compound before `DELEGRETURN` to prevent races.
- **Clock Skew & `time_metadata` Derivation**:
  - Timestamps earlier than existing file times are ignored; timestamps in the future are either clamped to a single snapshot of current server time or rejected with `NFS4ERR_DELAY`.
  - Updating `time_access` MUST NOT advance `time_metadata` (`ctime`); updating `time_modify` past `time_metadata` adjusts `time_metadata` to the modify time (clamped to current server time if in the future).

## 4. Conformance Checklist

1. Query `FATTR4_OFFLINE` (83) before previewing or opening potentially archived files.
2. Probe `FATTR4_OPEN_ARGUMENTS` (86) before sending `OPEN4_SHARE_ACCESS_WANT_OPEN_XOR_DELEGATION` or `OPEN4_SHARE_ACCESS_WANT_DELEG_TIMESTAMPS`.
3. Treat `OPEN4_RESULT_NO_OPEN_STATEID` with all-zero `OPEN4resok.stateid` as valid when a delegation stateid is granted, and never skip `OPEN` stateid upgrades when an open stateid already exists.
4. Restrict `FATTR4_TIME_DELEG_ACCESS` (84) and `FATTR4_TIME_DELEG_MODIFY` (85) strictly to `CB_GETATTR` and pre-`DELEGRETURN` `SETATTR`, comparing all timestamps against a single server-time sample.
