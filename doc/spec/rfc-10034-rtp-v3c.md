# RFC 10034: RTP Payload Format for Visual Volumetric Video-Based Coding (V3C)

## Metadata

- **RFC:** [RFC 10034](https://www.rfc-editor.org/info/rfc10034/)
- **Title:** RTP Payload Format for Visual Volumetric Video-Based Coding (V3C)
- **Status:** Proposed Standard (IETF Standards Track, AVTCORE WG / WIT Area)
- **Published:** August 2026
- **DOI:** `10.17487/RFC10034`
- **Authors:** L. Ilola, L. Kondrad (Nokia Technologies)
- **Normative References:** ISO/IEC 23090-5:2026 (V3C / V-PCC), ISO/IEC 23090-12:2025 (MIV), RFC 3264, RFC 3550, RFC 4648, RFC 5234, RFC 5888, RFC 8083, RFC 8866, RFC 9143

## 1. Scope and Media Architecture (Sections 1 - 4)

RFC 10034 specifies the RTP payload format for Visual Volumetric Video-Based Coding (V3C) **atlas sub-bitstreams** (`application/v3c`) and defines Session Description Protocol (SDP) signaling and grouping (`a=v3cfmtp` and `a=group:V3C`) to combine V3C atlas RTP streams with V3C 2D video component RTP streams (encoded with H.264/AVC, H.265/HEVC, H.266/VVC, etc., using their respective RTP payload formats).

- **V3C Unit Types (`vuh_unit_type`, 5 bits in the 4-byte `v3c_unit_header`):**
  - `0`: `V3C_VPS` (V3C parameter set)
  - `1`: `V3C_AD` (Atlas data)
  - `2`: `V3C_OVD` (Occupancy video data)
  - `3`: `V3C_GVD` (Geometry video data)
  - `4`: `V3C_AVD` (Attribute video data)
  - `5`: `V3C_PVD` (Packed video data)
  - `6`: `V3C_CAD` (Common atlas data, ISO/IEC 23090-12)
  - `7..31`: `V3C_RSVD` (Reserved)
- **Out-of-Band VPS:** The V3C Parameter Set (`V3C_VPS`) is signaled out-of-band (required parameter `sprop-v3c-parameter-set`) so receivers know required video codecs and reconstruction capabilities prior to RTP reception.

## 2. RTP Header and Payload Header (Sections 5.2 - 5.3)

- **RTP Header (RFC 3550):**
  - **Clock Rate:** MUST be `90000` Hz (90 kHz).
  - **Marker Bit (`M`):** Set to `1` on the last packet of an access unit carried in the current RTP stream.
  - **Payload Type (`PT`):** Assigned dynamically or via profile.
  - **Timestamp:** Sampling timestamp of the coded atlas access unit; receivers MUST use the RTP timestamp for display even if atlas frame timing SEI messages are present.
- **2-Byte RTP Payload Header (Network Byte Order):** Matches the 16-bit V3C atlas NAL unit header:
  - `F` (1 bit): `nal_forbidden_zero_bit` (`0` normal; `1` indicates detected bit errors -- receiver discards and conceals).
  - `NUT` (6 bits): `nal_unit_type` (`0..55` passed to decoder; `56..63` MUST NOT be passed to decoder).
  - `NLI` (6 bits): `nal_layer_id`.
  - `TID` (3 bits): `nal_temporal_id_plus1` (MUST NOT be `0`).

## 3. Payload Structures (Section 5.4)

| Structure                   | `NUT`                             | Conditional Fields                                                                                                                                                                                                                                                           | Rules                                                                                                                                                             |
| :-------------------------- | :-------------------------------- | :--------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | :---------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **Single NAL Unit Packet**  | `0..55` (ISO/IEC 23090-5 Table 4) | 16-bit `DONL` (if `sprop-max-don-diff > 0`); 16-bit `v3c-tile-id` (if `sprop-v3c-tile-id-pres == 1` and `NUT` in `0..35`)                                                                                                                                                    | Exact copy of NAL unit header; carries 1 NAL unit.                                                                                                                |
| **Aggregation Packet (AP)** | `56`                              | 16-bit `v3c-tile-id` at AP level (if `sprop-v3c-tile-id-pres == 1`); per-AU `DONL` (16-bit, first AU) / `DOND` (8-bit, subsequent AUs) if `sprop-max-don-diff > 0`; per-AU 16-bit `v3c-tile-id` (if `sprop-v3c-tile-id-pres == 2` and AU NUT in `0..35`); 16-bit `NALU size` | MUST contain `>= 2` AUs from the same access unit; MUST NOT be fragmented; `NLI`/`TID` = minimum of aggregated NALUs; `F = 1` if any aggregated NALU has `F = 1`. |
| **Fragmentation Unit (FU)** | `57`                              | 8-bit FU header (`S                                                                                                                                                                                                                                                          | E                                                                                                                                                                 | FUT[6]`); 16-bit `DONL`(when`S == 1`and`sprop-max-don-diff > 0`); 16-bit `v3c-tile-id`(when`S == 1`, `sprop-v3c-tile-id-pres == 1`, and `FUT`in`0..35`) | `S` and `E` MUST NOT both be `1`; FUs MUST NOT be nested; FU payload MUST NOT be empty; fragments sent consecutively in ascending RTP sequence order. |

- **Decoding Order (`AbsDon`, Section 5.5):** When `sprop-max-don-diff == 0`, transmission order MUST equal decoding order (`AbsDon[n] = n`). When `> 0`, `DON` wrap-around uses modulo-65536 signed-distance arithmetic (`32768` threshold) to reconstruct `AbsDon` and reorder before decoding.

## 4. SDP Signaling, Grouping, and Offer/Answer (Sections 7, 9, 10)

- **Media Type (`Section 10.1`):** `application/v3c` (framed; RTP-only; clock rate `90000`).
  - **Required parameter:** `sprop-v3c-parameter-set` (base64 of `v3c_parameter_set()`).
  - **Key optional parameters:** `sprop-v3c-unit-header` (base64 of 4-byte header; mutually exclusive with individual `sprop-v3c-unit-type`, `sprop-v3c-vps-id`, `sprop-v3c-atlas-id`, `sprop-v3c-attr-idx`, `sprop-v3c-attr-part-idx`, `sprop-v3c-map-idx`, `sprop-v3c-aux-video-flag`), `sprop-v3c-tile-id`, `sprop-v3c-tile-id-pres` (`0` or `1`, default `0`), `sprop-v3c-atlas-data`, `sprop-v3c-common-atlas-data`, `sprop-v3c-sei`, `v3c-ptl-level-idc` (`0..255`), `v3c-ptl-tier-flag` (`0..1`), `v3c-ptl-codec-idc` (`0..127`), `v3c-ptl-toolset-idc` (`0..255`), `v3c-ptl-rec-idc` (`0..255`), and `sprop-max-don-diff` (`0..32767`, default `0`).
- **New SDP Attribute (`a=v3cfmtp`, Section 9.1 / 10.2):** Session- and media-level (`Mux Category: NORMAL`); carries semicolon-separated `parameter=value` pairs without a `fmt-token`. On conflicts, session-level `a=v3cfmtp` parameters take precedence over media-level attributes.
  - For atlas media lines (`m=application`, `a=rtpmap:<pt> v3c/90000`), atlas-level params (`sprop-v3c-atlas-data`, `sprop-v3c-common-atlas-data`, `sprop-v3c-sei`, `sprop-v3c-tile-id`, `sprop-v3c-tile-id-pres`) go in `a=fmtp`, while V3C-level params go in `a=v3cfmtp`.
  - For video media lines (`m=video`, `90000` Hz), all V3C params go in `a=v3cfmtp` (static for session).
- **SDP Grouping (`a=group:V3C <mid-tokens>`, Section 9.3 / 10.3):** Extends RFC 5888 (`Token: V3C`, `Mux Category: NORMAL`) to bind video and atlas `m=` lines into a single V3C representation; composable with `a=group:BUNDLE` (RFC 9143).
- **Offer/Answer (Section 9.4):** `v3c-ptl-tier-flag`, `v3c-ptl-codec-idc`, and `v3c-ptl-toolset-idc` MUST be symmetric; in unicast, `v3c-ptl-level-idc` may be lowered in the answer, whereas in multicast it is fixed and symmetric. `sprop-*` parameters are declarative and SHOULD be omitted in answers.

## 5. Congestion Control and Security (Sections 8, 11)

- **Congestion Control:** Unicast sessions MUST monitor packet loss per RFC 3550 Section 10 and adapt sub-stream bitrates or apply RTP Circuit Breakers (RFC 8083).
- **Security:** Apply confidentiality, integrity, and source authentication across **all** constituent V3C RTP streams, RTCP, and SDP (e.g., SRTP/SAVP/SAVPF, (D)TLS per BCP 195, or IPsec ESP/IKEv2). Payloads SHALL NOT carry executable content.

## 6. Implementation Checklist

- [ ] Enforce 90 kHz RTP clock, `M` bit on last access-unit packet, and discard packets with `F = 1`.
- [ ] Support Single NALU (`0..55`), AP (`NUT=56`, `>= 2` AUs), and FU (`NUT=57`, `S`/`E` mutual exclusion when unfragmented) without passing `NUT 56..63` to the V3C decoder.
- [ ] Enforce mutual exclusion between `sprop-v3c-unit-header` and the 7 unpacked `sprop-v3c-*` header fields.
- [ ] Parse and generate `a=v3cfmtp` (session + media level) and `a=group:V3C` alongside `a=group:BUNDLE`.
