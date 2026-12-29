# Research Supplement: RFC 4254 The Secure Shell (SSH) Connection Protocol

- **Batch**: `21513-b351` (`offset-producer-seat`)
- **Track / Cells**: Track B (`B466`-`B468`)
- **Issues**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**: T. Ylonen and C. Lonvick (Ed.), _The Secure Shell (SSH) Connection Protocol_, RFC 4254, January 2006 -- https://www.rfc-editor.org/rfc/rfc4254

## 1. Channel Multiplexing and Lifecycle State Machine (B466)

RFC 4254 specifies the `ssh-connection` protocol layered over the SSH Transport Layer (RFC 4253) and SSH User Authentication Protocol (RFC 4252). It multiplexes multiple independent logical **channels** (interactive shells, SFTP subsystems, TCP port forwards, X11 sessions) over a single encrypted TCP connection:

1. **Channel Opening**:
   - Initiator sends `SSH_MSG_CHANNEL_OPEN` (`90`) carrying `channel type` (`session`, `x11`, `forwarded-tcpip`, `direct-tcpip`), `sender channel` (`uint32`), `initial window size` (`uint32`), and `maximum packet size` (`uint32`).
   - Peer responds with either `SSH_MSG_CHANNEL_OPEN_CONFIRMATION` (`91`) assigning its own `sender channel` ID (channel IDs are independent per direction) or `SSH_MSG_CHANNEL_OPEN_FAILURE` (`92`) with reason code (`ADMINISTRATIVELY_PROHIBITED`, `CONNECT_FAILED`, `UNKNOWN_CHANNEL_TYPE`, `RESOURCE_SHORTAGE`).
2. **Data Transfer & Half-Close**:
   - `SSH_MSG_CHANNEL_DATA` (`94`) carries primary payload bytes; `SSH_MSG_CHANNEL_EXTENDED_DATA` (`95`) carries typed out-of-band data (`SSH_EXTENDED_DATA_STDERR = 1`).
   - `SSH_MSG_CHANNEL_EOF` (`96`) signals no more data will be sent on the channel (does NOT consume window space and leaves the reverse direction open).
   - `SSH_MSG_CHANNEL_CLOSE` (`97`) terminates the channel; upon receiving `CLOSE`, a peer that has not yet sent `CLOSE` MUST send `SSH_MSG_CHANNEL_CLOSE` back before recycling the channel ID.

## 2. Per-Channel Window Flow Control and Global Requests (B467)

- **Credit-Based Flow Control (`SSH_MSG_CHANNEL_WINDOW_ADJUST`, `93`)**:
  - Every `CHANNEL_DATA` and `CHANNEL_EXTENDED_DATA` packet decrements the peer's available receive window by the exact payload byte length.
  - A sender MUST NOT transmit more bytes than the remaining window (nor exceed the peer's declared `maximum packet size`).
  - Receivers replenish credit by sending `SSH_MSG_CHANNEL_WINDOW_ADJUST` (`bytes to add`); cumulative window size MUST NOT exceed `2^32 - 1` (`0xFFFFFFFF`).
- **Global Requests (`SSH_MSG_GLOBAL_REQUEST`, `80`)**:
  - Operates outside any single channel (e.g., `tcpip-forward` and `cancel-tcpip-forward` for remote port forwarding).
  - If `want reply` is `TRUE`, the server MUST respond in strict FIFO order with `SSH_MSG_REQUEST_SUCCESS` (`81`) or `SSH_MSG_REQUEST_FAILURE` (`82`).

## 3. Session Requests and Spec-Gen Invariants (B468)

- **Interactive Session Requests (`SSH_MSG_CHANNEL_REQUEST`, `98`)**:
  - Standard session requests include `pty-req`, `x11-req`, `env`, `shell`, `exec`, `subsystem` (e.g., `sftp`), `window-change`, `xon-xoff`, `signal`, `exit-status`, and `exit-signal`.
  - When `want reply` is `TRUE`, the peer replies with `SSH_MSG_CHANNEL_SUCCESS` (`99`) or `SSH_MSG_CHANNEL_FAILURE` (`100`).
  - Only one of `shell`, `exec`, or `subsystem` may be started on a given `session` channel.
- **Protocol Implementation Test Targets**:
  1. Verify channel IDs are mapped independently per direction (`recipient_channel` vs. `sender_channel`) without assuming numeric equality.
  2. Verify sender pauses `CHANNEL_DATA` when remaining peer window reaches `0` and resumes only after `CHANNEL_WINDOW_ADJUST`.
  3. Verify `CHANNEL_EOF` neither decrements the receive window nor closes the reverse data stream, and `CHANNEL_CLOSE` triggers a symmetric `CHANNEL_CLOSE` before channel-ID reuse.
  4. Verify `GLOBAL_REQUEST` replies (`REQUEST_SUCCESS` / `REQUEST_FAILURE`) are emitted in strict request order when `want reply == true`.
- **Primary Source**: T. Ylonen and C. Lonvick (Ed.), _The Secure Shell (SSH) Connection Protocol_, RFC 4254, January 2006 -- https://www.rfc-editor.org/rfc/rfc4254
