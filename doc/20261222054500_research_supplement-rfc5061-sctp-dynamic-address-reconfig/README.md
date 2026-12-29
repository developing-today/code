# Research Supplement: RFC 5061 -- SCTP Dynamic Address Reconfiguration (ASCONF / ASCONF-ACK)

- **Issue Tracking**: Refs #21513, Refs #18437, Refs #20785
- **Track / Slot**: Track B (`B697-B699`)
- **Primary Standard**: IETF RFC 5061 (September 2007), _Stream Control Transmission Protocol (SCTP) Dynamic Address Reconfiguration_
- **Related Standards**: RFC 9260 (SCTP, obsoleting RFC 4960), RFC 4895 (SCTP Authenticated Chunks)
- **Producer Mode**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Scope and Motivation

Base SCTP (RFC 4960 / RFC 9260) binds a fixed set of IPv4 and/or IPv6 transport addresses to an association during the four-way `INIT` / `INIT-ACK` handshake. RFC 5061 extends SCTP so either endpoint can dynamically add, remove, or change the primary IP address of an established association without tearing down active streams, enabling hot-swap NIC replacement, IPv6 address renumbering, and mobile handover.

## 2. Capability Negotiation and Security Prerequisites

1. **Supported Extensions Parameter (`0x8008`)**: An endpoint advertises support for `ASCONF` (chunk type `0xC1`) and `ASCONF-ACK` (chunk type `0x80`) in the Supported Extensions Parameter inside `INIT` and `INIT-ACK`.
2. **Mandatory Authentication (RFC 4895)**: RFC 5061 Section 3.3 mandates that `ASCONF` and `ASCONF-ACK` chunks MUST be sent in authenticated packets using SCTP-AUTH (RFC 4895). Both chunk types MUST be listed in the `CHUNKS` parameter during association setup. Unauthenticated `ASCONF` chunks MUST be silently discarded or rejected depending on peer negotiation state, preventing off-path address hijacking.
3. **Adaptation Layer / Wildcard Bind**: Address Parameter `0.0.0.0` (IPv4) or `::` (IPv6) MAY be used as the Lookup Address Parameter when the sender requests the receiver to use the packet's IP source address as the target address.

## 3. Chunk Formats and Parameter Types

### 3.1 ASCONF Chunk (`Type = 0xC1`)

- **Chunk Flags**: `0x00` (ignored by receiver).
- **Serial Number (32-bit unsigned)**: Monotonically incremented by 1 per newly generated `ASCONF` chunk; initialized to the endpoint's Initial TSN.
- **Address Parameter**: Identifies an existing association address (or wildcard `0.0.0.0` / `::`) used to look up the association if needed.
- **ASCONF Parameter List**: One or more TLV parameters, each carrying a 32-bit **ASCONF-Request Correlation ID** used to correlate per-parameter responses inside `ASCONF-ACK`:
  - `0xC001` -- **Add IP Address**: Adds the specified IPv4 (`0x0005`) or IPv6 (`0x0006`) address to the peer's association address list.
  - `0xC002` -- **Delete IP Address**: Removes an existing IP address from the association. MUST NOT delete the last remaining address of an association (otherwise rejected with Error Cause `0x00A0`: _Request to Delete Last Remaining IP Address_).
  - `0xC004` -- **Set Primary Address**: Advises the peer to use the specified address as its primary destination address.
  - `0xC003` -- **Error Cause Indication**: Carried in `ASCONF-ACK` to report failure for a specific Correlation ID.
  - `0xC005` -- **Success Indication**: Optional explicit per-parameter acknowledgment in `ASCONF-ACK`.

### 3.2 ASCONF-ACK Chunk (`Type = 0x80`)

- Echoes the 32-bit **Serial Number** from the corresponding `ASCONF`.
- Contains zero or more `Success Indication` (`0xC005`) or `Error Cause Indication` (`0xC003`) TLV parameters keyed by Correlation ID.
- An empty parameter list in `ASCONF-ACK` implies all requested operations in the matching `ASCONF` succeeded.

## 4. State Machine, Ordering, and Retransmission Rules

| Rule                    | Normative Requirement (RFC 5061 Section 5)                                                                                                                                                                                             |
| :---------------------- | :------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| In-flight concurrency   | At most ONE `ASCONF` chunk may be in flight at a time per endpoint (stop-and-wait on Serial Number).                                                                                                                                   |
| Retransmission timer    | Sender starts `T4-RTO` (initialized to the destination's `RTO`). On expiry, retransmit the same `ASCONF` with identical Serial Number, double `RTO`, and increment error counters.                                                     |
| Duplicate detection     | Receiver caches the last sent `ASCONF-ACK` (and its Serial Number). If an `ASCONF` arrives with `Serial == Last_Processed_Serial`, receiver re-sends the cached `ASCONF-ACK` without re-executing mutations.                           |
| Out-of-sequence Serial  | If `Serial != Expected_Serial` and `Serial != Last_Processed_Serial`, the `ASCONF` is silently discarded.                                                                                                                              |
| Source address deletion | Deleting the IP address currently used as the source of the `ASCONF` packet itself is disallowed (`0x00A2`: _Request to Delete Source IP Address_).                                                                                    |
| Unresolved address      | Deleting or setting primary on an address not part of the association triggers `0x00A1` or `0x00A3` (_Operation Refused Due to Resource Shortage_ / _Request to Delete Source IP Address_ / _Association Aborted_ depending on cause). |

## 5. Error Causes Defined by RFC 5061

- `0x00A0` -- **Request to Delete Last Remaining IP Address**
- `0x00A1` -- **Operation Refused Due to Resource Shortage**
- `0x00A2` -- **Request to Delete Source IP Address**
- `0x00A3` -- **Association Aborted Due to Illegal ASCONF-ACK**
- `0x00A4` -- **Request Refused -- No Authorization**

## 6. Implementation & Audit Checklist for Spec-Gen

- Verify `ASCONF` (`0xC1`) and `ASCONF-ACK` (`0x80`) are gated on RFC 4895 `AUTH` chunk verification before mutating association transport tables.
- Enforce strict stop-and-wait serial number tracking (`Serial == Expected_Serial`) and single-entry `ASCONF-ACK` reply caching for idempotent retransmission handling.
- Reject `Delete IP Address` when `active_addresses.len() <= 1` (`0x00A0`) or when `target_ip == packet.src_ip` (`0x00A2`).
- Confirm new addresses added via `0xC001` enter unconfirmed state and undergo `HEARTBEAT` path verification before carrying bulk `DATA` traffic.
