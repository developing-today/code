# IETF RFC 8851: RTP Payload Format Restrictions (`a=rid`)

- **Track / Cells**: Track C (`C793-C795`)
- **Batch**: `21513-b599` (`code-producer-seat`, backfill of released `21513-b598`)
- **Tracking**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**: [IETF RFC 8851 -- RTP Payload Format Restrictions](https://datatracker.ietf.org/doc/html/rfc8851)

## 1. Problem Statement and Motivation

In multi-stream and simulcast WebRTC/RTP sessions, a single SDP media section (`m=video`) often carries multiple encodings of the same media source at different resolutions, framerates, or bitrates (for example, 1080p high, 540p medium, and 180p low simulcast layers). Historically, SDP only allowed payload-type-wide codec parameters (`a=fmtp`), which could not express independent per-stream spatial/temporal caps without allocating separate payload types or non-standard attributes.

IETF RFC 8851 defines the media-level SDP **`a=rid`** (Restriction Identifier) attribute to declare named, directional per-stream payload format restrictions cleanly and codec-agnostically.

## 2. SDP Syntax and Parameters

```text
a=rid:<rid-id> <direction> [pt=<fmt-list>;] [<restriction>=<value>;...]
```

Key syntax components:

- **`<rid-id>`**: Case-sensitive alphanumeric token (`[a-zA-Z0-9_-]`) uniquely identifying the restricted RTP stream within the `m=` section (carried in RTP packets via the `RtpStreamId` / `RepairedRtpStreamId` header extensions defined in RFC 8852).
- **`<direction>`**: Either `send` or `recv` (from the perspective of the SDP generator).
- **`pt=<fmt-list>`**: Optional comma-separated list of allowed RTP payload types (referencing `m=` line formats) permitted for this `rid`.
- **Standard video/media restriction keys**:
  - `max-width` / `max-height`: Maximum pixel dimensions.
  - `max-fps`: Maximum frame rate (frames per second).
  - `max-fs`: Maximum frame size in pixels (`width * height`).
  - `max-br`: Maximum bitrate in bits per second.
  - `max-pps`: Maximum pixel rate (pixels per second).
  - `max-bpp`: Maximum bits per pixel (floating-point).
  - `depend=<rid-list>`: Declares layered/SVC coding dependencies on other `rid` streams.

## 3. Offer/Answer and Simulcast Integration

- **Offer/Answer symmetry**: A `send` `rid` in an SDP Offer corresponds to a `recv` `rid` with the same `<rid-id>` in the Answer (and vice versa). An answerer may narrow restriction ceilings (for example, lowering `max-br` or `max-width`) or omit unsupported `rid` lines.
- **Simulcast (`a=simulcast`, RFC 8853)**: `a=rid` lines define the individual layer profiles, while `a=simulcast:send hi;mid;lo` binds those `rid` tokens into a simulcast group with preference ordering and pause/resume semantics (`~lo`).
- **Mid-call SSRC agility**: Because receivers demultiplex simulcast layers by the RTP `RtpStreamId` header extension rather than static SSRC signaling, senders can rotate SSRCs or recover from collisions without renegotiating SDP.

## 4. Verification Notes (Integrator Side)

- Confirm Markdown renders cleanly and the primary RFC URL resolves (`https://datatracker.ietf.org/doc/html/rfc8851`).
- Confirm `git apply --check` and `sha256sum -c SHA256SUMS` pass cleanly on the target commit.
