# Research Supplement: RFC 6525 -- SCTP Stream Reconfiguration (`RE-CONFIG`)

- **Issue Tracking**: Refs #21513, Refs #18437, Refs #20785
- **Track / Slot**: Track B (`B700-B702`)
- **Primary Standard**: IETF RFC 6525 (February 2012), _Stream Control Transmission Protocol (SCTP) Stream Reconfiguration_
- **Related Standards**: RFC 9260 (SCTP), RFC 8831 (WebRTC Data Channels -- uses RFC 6525 Outgoing SSN Reset to close channels)
- **Producer Mode**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Scope and Motivation

Base SCTP negotiates a fixed number of inbound (`MIS`) and outbound (`OS`) streams during `INIT` / `INIT-ACK` and never resets Stream Sequence Numbers (SSNs) over the life of an association. RFC 6525 defines the `RE-CONFIG` chunk (`Type = 130` / `0x82`) so endpoints can dynamically:

1. Reset outgoing and/or incoming Stream Sequence Numbers (SSNs) back to `0` for selected streams (used by WebRTC DataChannels to close and recycle stream IDs).
2. Reset both SSNs and the association TSN.
3. Add new outgoing or incoming streams to an active association without restarting it.

## 2. Capability Negotiation and Chunk Format

- **Negotiation**: Endpoints advertise chunk type `130` (`0x82`, `RE-CONFIG`) in the Supported Extensions Parameter (`0x8008`) of `INIT` / `INIT-ACK`.
- **RE-CONFIG Chunk (`Type = 130`, `Flags = 0x00`)**: Carries **1 or 2** Stream Reconfiguration Parameters (never 0, never > 2). Each request carries a 32-bit **Re-configuration Request Sequence Number** (initialized to the endpoint's Initial TSN and incremented by 1 per new request).

### 2.1 Stream Reconfiguration Parameter Types

| Type | Parameter Name               | Purpose                                                                                                                                                    |
| :--- | :--------------------------- | :--------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `13` | Outgoing SSN Reset Request   | Resets SSNs to 0 for listed outgoing streams (or all outgoing streams if list is empty) once all DATA up to `Sender's Last Assigned TSN` are acknowledged. |
| `14` | Incoming SSN Reset Request   | Requests the peer to initiate an Outgoing SSN Reset Request for the listed incoming streams.                                                               |
| `15` | SSN/TSN Reset Request        | Resets all SSNs to 0 and advances the TSN space (peer supplies new TSNs in Response).                                                                      |
| `16` | Re-configuration Response    | Reports outcome (`Result` code) for a given `Re-configuration Response Sequence Number`.                                                                   |
| `17` | Add Outgoing Streams Request | Increases the sender's number of outgoing streams (up to `65535` total).                                                                                   |
| `18` | Add Incoming Streams Request | Requests the peer to send an Add Outgoing Streams Request for `N` additional streams.                                                                      |

## 3. Response Result Codes (`Parameter Type 16`)

| Code | Name                                 | Meaning                                                                                                                        |
| :--- | :----------------------------------- | :----------------------------------------------------------------------------------------------------------------------------- |
| `0`  | Success -- Nothing to do             | Request valid, no state change required.                                                                                       |
| `1`  | Success -- Performed                 | Reconfiguration completed.                                                                                                     |
| `2`  | Denied                               | Peer policy rejected the request.                                                                                              |
| `3`  | Error -- Wrong SSN                   | Invalid or out-of-range stream number.                                                                                         |
| `4`  | Error -- Request already in progress | Concurrent conflicting request rejected.                                                                                       |
| `5`  | Error -- Bad Sequence Number         | Request sequence number did not match expected next sequence number.                                                           |
| `6`  | In Progress                          | Peer received request and is waiting for `Sender's Last Assigned TSN` to be cumulatively acknowledged before finalizing reset. |

## 4. Ordering, Retransmission, and Deferred Execution Rules

1. **Deferred Outgoing SSN Reset (`In Progress` = `6`)**: When a receiver gets an Outgoing SSN Reset Request whose `Sender's Last Assigned TSN` is greater than the receiver's `Cumulative TSN Ack Point`, the receiver MUST NOT reset the stream SSNs yet (in-flight messages with old SSNs are still arriving). It responds with Result `6` (`In Progress`), buffers the reset, and executes it only after `Cumulative TSN Ack >= Sender's Last Assigned TSN`.
2. **Sender Queuing**: After sending an Outgoing SSN Reset Request for stream `S`, the sender MUST hold any new `DATA` chunks destined for stream `S` until the reset completes (or tag them after reset completion) so pre-reset and post-reset SSNs are never interleaved.
3. **Timer `T-reconfig`**: Sender starts a retransmission timer (initialized to `RTO`) for unacknowledged `RE-CONFIG` chunks and caches the last response for idempotent handling of duplicate requests.
4. **WebRTC DataChannel Close (RFC 8831 Section 6.7)**: Closing a WebRTC DataChannel sends an Outgoing SSN Reset Request for the channel's stream ID; receiving it triggers the peer to send a reciprocal Outgoing SSN Reset Request on the same stream ID before both sides consider the stream fully closed and reusable.

## 5. Implementation & Audit Checklist for Spec-Gen

- Enforce the 1--2 parameter limit per `RE-CONFIG` chunk and reject illegal parameter combinations (RFC 6525 Section 3.1).
- Gate Outgoing SSN Reset execution on `cumulative_tsn_ack >= senders_last_assigned_tsn`, returning `In Progress (6)` until in-flight DATA chunks arrive.
- Guard `Add Outgoing Streams` against 16-bit stream count overflow (`current_streams + added <= 65535`).
- Maintain strict sequential request sequence number tracking (`expected_req_seq`) with duplicate-response caching.
