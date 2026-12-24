# Research Supplement: RFC 8684 -- TCP Extensions for Multipath Operation with Multiple Addresses (MPTCP v1)

- **Batch**: `21513-b473` (`offset-producer-seat`, Track B, cells `B628-B630`)
- **References**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**: A. Ford, C. Raiciu, M. Handley, O. Bonaventure, and C. Paasch, _TCP Extensions for Multipath Operation with Multiple Addresses_, RFC 8684, Standards Track (obsoletes RFC 6824), March 2020 (`https://www.rfc-editor.org/info/rfc8684/`, DOI `https://doi.org/10.17487/RFC8684`)

## 1. Overview and Evolution from RFC 6824

RFC 8684 specifies **Multipath TCP version 1 (MPTCP v1)** on the IETF Standards Track, obsoleting Experimental RFC 6824 (MPTCP v0). MPTCP enables a single logical transport connection to stripe data across multiple concurrent TCP **subflows** (e.g., Wi-Fi and cellular interfaces) while exposing a standard single-socket TCP byte-stream abstraction to non-MPTCP-aware applications.

MPTCP v1 is **not** wire-backward-compatible with MPTCP v0, and RFC 8684 defines version negotiation for dual-version implementations alongside hardened security mitigations (incorporating residual threat fixes from RFC 7430, including HMAC authentication on `ADD_ADDR`).

## 2. MPTCP Option Signaling and Core Subtypes

All MPTCP control messages share a single TCP Option Kind (`30`) differentiated by a 4-bit **subtype** field:

1. **`MP_CAPABLE` (Connection Initiation, Section 3.1)**:
   - Carried on the initial `SYN`, `SYN/ACK`, and `ACK` of the first subflow to negotiate MPTCP v1 capability and exchange 64-bit host keys used to derive connection tokens and HMAC keys.
   - In MPTCP v1, the initial `SYN` carries only the 4-octet header (`Length = 4`) so that the initiator's key is deferred to the third-leg `ACK` (`Length = 20` carrying both initiator and listener keys, after the listener sends its key in `SYN/ACK` with `Length = 12`). This conserves TCP option space on `SYN` packets.
2. **`MP_JOIN` (Subflow Addition)**:
   - Initiates an additional TCP subflow via a standard 3-way handshake carrying `MP_JOIN`, identifying the existing MPTCP connection via a token derived from the peer's key and authenticating the join with an HMAC over exchanged nonces.
3. **`DSS` (Data Sequence Signal)**:
   - Maps subflow-level TCP sequence numbers onto a **connection-level Data Sequence Number (DSN)** space and carries connection-level Data ACKs and Data FINs, enabling lossless in-order reassembly across heterogeneous-latency paths.
4. **`ADD_ADDR` / `REMOVE_ADDR`**:
   - Advertises or withdraws additional IP addresses on a host. In RFC 8684, `ADD_ADDR` includes a truncated **HMAC** authenticating the advertised address as originating from the connection peer, and the receiver echoes `ADD_ADDR` back to confirm receipt.

## 3. Middlebox Compatibility and Fallback

Because middleboxes may strip, corrupt, or reject unknown TCP options (`MP_CAPABLE`, `MP_JOIN`, `DSS`):

- If either endpoint detects option corruption, stripping, or unexpected ACK behavior during negotiation or data transfer, RFC 8684 specifies a clean **fallback to regular single-path TCP**, ceasing inclusion of MPTCP options on subsequent segments.
- Subflows terminate individually with standard TCP `FIN` handshakes, while the overall MPTCP connection terminates with a connection-level `DATA_FIN`.

## 4. Relevance to Transport Spec and Conformance Testing

For TCP/MPTCP parser and state-machine specs (`developing-today/code`):

- Enforce v1 `MP_CAPABLE` option lengths (`4` on `SYN`, `12` on `SYN/ACK`, `20` on `ACK` without data) and verify clean fallback to regular TCP when `MP_CAPABLE` is stripped on `SYN/ACK`.
- Validate `ADD_ADDR` HMAC verification and echo acknowledgement before initiating `MP_JOIN` to newly advertised addresses.
