# Research Supplement: IETF RFC 9687 - Border Gateway Protocol 4 (BGP-4) Send Hold Timer

- **Batch / Track / Cells**: `21513-b673` | Track F | `F889-F891`
- **Primary Source**: [IETF RFC 9687](https://www.rfc-editor.org/info/rfc9687/) (Proposed Standard, November 2024, DOI `10.17487/RFC9687`)
- **Authors / WG**: J. Snijders (Fastly), B. Cartwright-Cox (Port 179 Ltd), Y. Qu (Futurewei); IDR Working Group, Routing Area
- **Updates**: RFC 4271 (BGP-4)
- **Tracking**: Refs #21513, Refs #18437, Refs #20785

## 1. Failure Mode: Blocked TCP Windows and BGP Zombies

In standard BGP-4 (RFC 4271), the `HoldTimer` only detects whether the local speaker has received messages from its peer. If a malfunctioning or overloaded remote BGP speaker advertises a TCP Receive Window (`RCV.WND`) of zero while still sending KEEPALIVEs (or leaving the socket half-stalled), the local speaker cannot transmit `UPDATE` or `KEEPALIVE` messages, causing outbound socket buffers to stall indefinitely. Because BGP speakers historically lacked visibility into TCP socket backpressure and relied on the remote peer to tear down the session, the overwhelmed peer could keep forwarding traffic using stale routes ("BGP zombies").

IETF RFC 9687 updates RFC 4271 so the local BGP speaker actively detects outbound stalls via `SendHoldTimer` and tears down blocked connections itself rather than waiting on the remote peer.

## 2. BGP FSM Updates (RFC 4271 Section 8 and Section 10)

RFC 9687 adds two optional per-session attributes, one timer event, and explicit state-transition rules:

| Element                        | Specification                      | Behavior                                                                                                                                                                                                                    |
| ------------------------------ | ---------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Session Attributes 14 & 15     | `SendHoldTimer`, `SendHoldTime`    | Configurable per peer; if non-zero, `SendHoldTime` MUST be strictly greater than negotiated `HoldTime`.                                                                                                                     |
| Timer Event 29                 | `SendHoldTimer_Expires`            | Optional FSM event triggered when no BGP message can be sent for `SendHoldTime`.                                                                                                                                            |
| `OpenConfirm` -> `Established` | Event 26 (`KeepAliveMsg`)          | Restarts `HoldTimer`, starts `SendHoldTimer` (if `SendHoldTime > 0`), enters `Established`.                                                                                                                                 |
| `Established` Send Activity    | Any outbound BGP message           | Restarts `SendHoldTimer` unless `SendHoldTime == 0` or negotiated `HoldTime == 0` (in which case stopped).                                                                                                                  |
| `Established` -> `Idle`        | Event 29 (`SendHoldTimer_Expires`) | Optionally sends NOTIFICATION (only if non-blocking), logs error, releases BGP resources, zeros `ConnectRetryTimer`, drops TCP, increments `ConnectRetryCounter`, optionally damps peer oscillation, transitions to `Idle`. |

## 3. Defaults, Error Signaling, and IANA Allocation

- **Recommended Default**: Implementations SHOULD enable `SendHoldTimer` by default without operator configuration, with default `SendHoldTime = max(8 minutes, 2 * negotiated HoldTime)`.
- **IANA Registration**: Value `8` ("Send Hold Timer Expired") registered in the "BGP Error (Notification) Codes" registry (subcode `0`, no trailing data).
- **Operational Visibility**: Because the TCP send buffer is likely full when `SendHoldTimer` fires, sending the NOTIFICATION is best-effort (`MAY`, never delaying TCP teardown); implementations MUST log the error locally and SHOULD expose it in operational state (such as `bgpPeerLastError` in RFC 4273).

### Relevance to `developing-today/code`

- Directly applicable to long-lived bidirectional TCP/stream peer sessions (such as `id-sync` and federation relays): inbound liveness timers alone do not catch asymmetric backpressure stalls. Pairing an inbound receive timer with a strictly longer outbound send-progress timer (`max(floor, 2 * inbound_hold)`) and non-blocking teardown prevents zombie peers from wedging convergence.
