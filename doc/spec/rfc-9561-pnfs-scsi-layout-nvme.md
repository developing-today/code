# RFC 9561: Using the Parallel NFS (pNFS) SCSI Layout to Access Non-Volatile Memory Express (NVMe) Storage Devices

## Metadata

- **RFC**: 9561
- **Title**: Using the Parallel NFS (pNFS) SCSI Layout to Access Non-Volatile Memory Express (NVMe) Storage Devices
- **Published**: April 2024
- **Status**: Proposed Standard (IETF NFSV4 Working Group, WIT Area)
- **Authors**: C. Hellwig (Ed.), C. Lever, S. Faibish, D. Black
- **DOI**: `10.17487/RFC9561`
- **Source**: https://www.rfc-editor.org/info/rfc9561/

## 1. Scope and Transport Independence (Section 1)

RFC 9561 specifies how NFSv4.1 (RFC 8881) clients using the Parallel NFS (pNFS) SCSI layout type (RFC 8154) can access Non-Volatile Memory Express (NVMe) Namespaces implementing the NVM Command Set without modifying RFC 8154. Instead, it defines a direct mapping from the SCSI concepts used by RFC 8154 to corresponding NVMe Base Specification constructs. The mapping is transport-independent and supports NVMe over PCIe, RDMA, TCP, and Fibre Channel (FC).

## 2. SCSI Layout Mapping to NVMe (Section 2)

### 2.1 Volume Identification (Section 2.1)

The pNFS SCSI layout identifies block devices via SCSI VPD page `83h`. For NVMe namespaces:

- Namespaces MUST support either **EUI64** or **NGUID** in the Namespace Identification Descriptor and Identify Namespace data structures; **NGUID** SHOULD be preferred when both are available because it is the larger identifier.
- `PS_DESIGNATOR_T10` and `PS_DESIGNATOR_NAME` have no NVMe equivalent and cannot be used.
- `pnfs_scsi_base_volume_info4` SHALL be populated as:
  - `sbv_code_set` = `PS_CODE_SET_BINARY`
  - `pnfs_scsi_designator_type` = `PS_DESIGNATOR_EUI64`
  - `sbv_designator` (XDR variable-length `opaque<>`, RFC 4506) = **16 octets** for NGUID or **8 octets** for EUI64. All other lengths MUST NOT be used.

### 2.2 Client Fencing via NVMe Reservations (Section 2.2)

Maps SCSI `PERSISTENT RESERVE IN` / `PERSISTENT RESERVE OUT` to NVMe Reservation commands:

| Operation       | NVMe Command         | Key Fields                                                                                                       |
| :-------------- | :------------------- | :--------------------------------------------------------------------------------------------------------------- |
| Register Key    | Reservation Register | `RREGA = 000b` (Register Reservation Key), key in `NRKEY`                                                        |
| Unregister Key  | Reservation Register | `RREGA = 001b` (Unregister Reservation Key), key in `CRKEY`                                                      |
| MDS Reservation | Reservation Acquire  | `RACQA = 000b` (Acquire), `RTYPE = 4h` (Exclusive Access - Registrants Only)                                     |
| Fence Client    | Reservation Acquire  | `RACQA = 001b` (Preempt) or `010b` (Preempt and Abort), `CRKEY` = server key, `PRKEY` = client key, `RTYPE = 4h` |

- **Host-Wide Scope**: NVMe reservation keys automatically apply to all controllers sharing a host's NVMe Host Identifier (analogous to SCSI `ALL_TG_PT`, which is always supported in NVMe).
- **Fencing Detection**: Clients distinguish fencing errors from other I/O failures via the NVMe **Reservation Conflict** status code.
- **Client Recovery (Section 2.2.4)**: Upon receiving a non-retryable error (Do Not Retry, `DNR` bit set) from an NVMe command, the client MUST commit all layouts using the device through the MDS, return all outstanding layouts for the device, forget the device ID, and unregister its reservation key.

### 2.3 Volatile Write Caches (Section 2.3)

An NVMe controller has an active volatile write cache when bit 0 of the Identify Controller `VWC` field is set and bit 00 (`WCE`) of the Volatile Write Cache Feature (Feature Identifier `06h`) is set. When enabled, the MDS MUST issue the **NVMe Flush** command (equivalent to SCSI `SYNCHRONIZE CACHE`) to flush data to stable storage before `LAYOUTCOMMIT` returns.

## 3. Security and IANA Considerations (Sections 3, 4)

- **Transport Protection**: Because NFSv4/RPC security does not cover direct data-path NVMe I/O, IP-based deployments such as NVMe over TCP SHOULD protect client-to-storage traffic using TLS 1.3 (RFC 8446) per NVMe/TCP, unless physical or logical isolation (e.g., air gaps, isolated VLANs) meets data sensitivity requirements.
- **Granularity and Revocation**: NVMe enforces initiator-to-volume access rather than NFSv4 user-to-file permissions; the pNFS client enforces layout boundaries. When an MDS revokes a layout, it MUST fence the client at the storage device per Section 2.2.
- **IANA Considerations (Section 4)**: This document has no IANA actions.
