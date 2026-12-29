# Research Supplement: IETF RFC 7728 -- RTP Stream Pause and Resume

- **Batch / Cells**: `21513-b638` (Track B: `B844-B846`)
- **Primary Source**: B. Burman, A. Akram, R. Even, and M. Westerlund, _RTP Stream Pause and Resume_, IETF RFC 7728 (Proposed Standard, February 2016) -- https://www.rfc-editor.org/info/rfc7728/
- **Tracking**: Refs #21513, Refs #18437, Refs #20785

## 1. Motivation and Relation to RFC 5104

In multi-stream RTP conferences (such as simulcast, SVC, or selective forwarding units), a receiver or middlebox may temporarily stop needing a specific RTP stream (SSRC) without tearing down the session. RFC 7728 specifies real-time RTCP feedback messages to pause and resume individual RTP streams and updates RFC 5104 by defining pause/resume semantics for `TMMBR` (bitrate = 0) and `TMMBN` whenever applicable.

## 2. Protocol Messages and `PauseID` State Machine

RFC 7728 defines four core Codec Control Message (CCM) feedback operations scoped to a single sender SSRC and correlated via a modulo-incrementing **`PauseID`**:

1. **`PAUSE` (Receiver -> Sender)**: Requests that the sender pause transmission of the target SSRC, carrying the current `PauseID`. Subject to RTP/AVPF (RFC 4585) timing rules.
2. **`PAUSED` (Sender -> Receivers)**: Indicates that the sender has paused the SSRC (either in response to `PAUSE` or due to local sender policy), carrying the current `PauseID`.
3. **`RESUME` (Receiver -> Sender)**: Requests that a paused SSRC resume media transmission, referencing the active `PauseID`.
4. **`REFUSED` (Sender -> Receivers)**: Notifies receivers that a `PAUSE` request was denied (for example, because another receiver still requires the stream or local policy forbids pausing); a single `REFUSED` may answer multiple identical `PAUSE` requests.

When a sender transitions back into the **Playing** state, it MUST increment `PauseID` by 1 in modulo arithmetic so stale in-flight `PAUSE`/`RESUME` packets over unreliable UDP transport cannot erroneously re-pause a freshly resumed stream.

## 3. Consensus, Local Policy, and Topology Constraints

- **Multi-receiver consensus**: An RTP sender SHOULD NOT pause an SSRC while any other receiver in the session still wishes to receive it.
- **Local sender precedence**: Local sender considerations (e.g., privacy mute or resource constraints) take precedence over receiver wishes to keep receiving a stream.
- **SSRC scope**: `PAUSED` indications apply strictly to one SSRC; if a paused sender starts transmitting under a new SSRC, receivers must issue a new `PAUSE` request for that SSRC.
- **Excluded mixer case**: Receiver-to-RTP-Mixer pause requests targeting individual CSRC sources inside a mixed stream are explicitly excluded because mixers may omit CSRCs and receivers cannot determine whether other participants still need that source.
- **Capability signaling**: Endpoints declare support via an extension to RFC 5104 CCM SDP signaling (`a=rtcp-fb:<pt> ccm pause`).

## 4. Implementation Checklist

- **Modulo `PauseID` tracking**: Maintain per-SSRC state (`Playing`, `Pausing`, `Paused`, `LocalPaused`) and strictly increment `PauseID` upon entering `Playing`.
- **Idempotency over UDP**: Handle duplicate `PAUSE`/`RESUME` packets gracefully and coalesce identical refusals into a single `REFUSED` indication.
- **AVPF gating**: Transmit pause/resume feedback within AVPF early/regular RTCP bandwidth budgets.
