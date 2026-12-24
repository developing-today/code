# Research Supplement: IETF RFC 8837 -- DSCP Packet Markings for WebRTC QoS

- **Track / Cells**: Track C (`C805-C807`)
- **Batch**: `21513-b608` (`offset-producer-seat`)
- **Tracking**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**:
  - IETF RFC 8837 (January 2021, Standards Track): _Differentiated Services Code Point (DSCP) Packet Markings for WebRTC QoS_: https://www.rfc-editor.org/info/rfc8837/

## 1. Purpose and Target Network Environments

RFC 8837 defines default Differentiated Services Code Point (DSCP, RFC 2474) packet markings for WebRTC browsers and endpoints, mapping abstract application QoS inputs (flow type and priority level) to per-hop forwarding behaviors based on RFC 4594.

RFC 8837 notes three environments where DSCP markings are most likely to yield measurable real-time QoS gains:

- **Private wide-area networks** where administrators control marking and queue scheduling;
- **Residential broadband uplinks** (cable/DSL) where home routers/NATs honor DSCP prioritization; and
- **Local wireless networks** where Wi-Fi WMM access categories map DSCP values onto prioritized queues.

## 2. Key DSCP Mapping Rules (Section 5)

1. **Per-Hop Behavior families**: RFC 8837 maps WebRTC audio, interactive video, and data flows onto Expedited Forwarding (`EF`, RFC 3246), Assured Forwarding (`AF`, RFC 2597), Default Forwarding (`DF`, best-effort, RFC 2474), and Lower Effort (`LE`, less-than-best-effort, RFC 8622).
2. **`LE` replaces `CS1` for very-low priority**: Early drafts recommended `CS1` for very-low-priority traffic; RFC 8837 updates implementations to use `LE` (RFC 8622) instead, while warning that many networks still treat `LE` identically to `DF` (RFC 7657).
3. **Interactive vs. non-interactive video restriction**: All browser WebRTC video is assumed to be interactive (RFC 8835). Browsers **MUST NOT** use `AF3x` (non-interactive video) DSCP values for WebRTC applications; only non-browser WebRTC endpoints that know a stream is strictly non-interactive MAY use `AF3x`.

## 3. Operational Caveats and Connectivity Fallback

- **Multi-DSCP blocking**: Sending packets with non-default DSCP values on the same 5-tuple can trigger packet drops on broken middleboxes or Wi-Fi drivers; RFC 8837 cross-references RFC 8835 Section 4.2 for detecting DSCP-induced blackholing and falling back to `DF` to preserve connectivity.
- **Statistical, not guaranteed**: DSCP markings provide statistical improvement only where intermediate hops honor Diffserv; endpoints cannot rely on DSCP alone in place of WebRTC congestion control.
