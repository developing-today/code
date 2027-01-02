# Track E (E931-E933): RTP Payload Format for JPEG 2000 Sub-Codestream Latency (RFC 9828)

- **Batch**: `21513-b704` (`offset-producer-seat`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Primary Source**: [RFC 9828](https://www.rfc-editor.org/info/rfc9828/) -- _RTP Payload Format for JPEG 2000 Streaming with Sub-Codestream Latency_ (Proposed Standard, August 2025, IETF AVTCORE WG; P.-A. Lemieux, Ed., D. Taubman; DOI `10.17487/RFC9828`)

## 1. Media Type and Framing Architecture (E931)

RFC 9828 registers media type `video/jpeg2000-scl` (RTP-only framing over RFC 3550, 90 kHz timestamp clock rate) to stream JPEG 2000 codestreams (including Part 1, Part 2, and Part 15 High-Throughput JPEG 2000) with **sub-codestream latency** -- emitting the first RTP packet before the entire image is encoded, without relying on post-hoc `PLM`/`PLT` pointer marker segments (unlike RFC 5371).

| Parameter / Header Field    | Width / Value        | Normative Rule                                                                                                       |
| --------------------------- | -------------------- | -------------------------------------------------------------------------------------------------------------------- |
| Media Type                  | `video/jpeg2000-scl` | Optional SDP params: `pixel`, `sample`, `width`, `height`, `signal`, `caps`, `cache` (default `false`)               |
| RTP `marker` (`M`)          | 1 bit                | `1` if payload contains an `EOC` marker; `0` otherwise                                                               |
| Extended Sequence Number    | 24 bits              | `ESEQ * 65536 + RTP_seq` (`ESEQ` is 8-bit high-order field)                                                          |
| `PTSTAMP`                   | 12 bits              | `(timestamp + TOFF) mod 4096` when `P=1` (`TOFF` delta <= `4095` ticks / ~45 ms); `0` when `P=0`                     |
| `MH` (Main Header Presence) | 2 bits               | `0` Body; `1` Main (more Main follow); `2` Main (Body follows); `3` single Main                                      |
| `TP` (Image Type)           | 3 bits               | `0` prog; `1-4` interlaced fields; `5-6` PsF segments; `7` extension (senders MUST NOT send; receivers MUST discard) |

### Packetization Invariants

- Each RTP packet is either a **Main Packet** (`MH in {1,2,3}`, containing at least one byte of the Extended Header `SOC..first SOD`) or a **Body Packet** (`MH = 0`, MUST NOT contain Extended Header bytes).
- A single RTP payload **MUST NOT** span bytes from more than one JPEG 2000 codestream; optional inter-codestream padding bytes MUST be set to `0` by senders and ignored by receivers.
- For PsF streams (`signal=psf`), both segments carry the same RTP timestamp; for interlaced frames (`tff`/`bff`), Field 2 is offset by half the instantaneous frame period.

## 2. Sub-Codestream Resync, Scalability Filtering, and Colorspace (E932)

1. **Resynchronization Points (`ORDH`, `ORDB`, `POS`, `PID`)**:
   - `ORDH` (3 bits in Main Packet): `4` (`PCRL`) and `6` (`PRCL`) enable sub-codestream latency; `ORDH` and `ORDB` **MUST** be `0` if the codestream has more than one tile.
   - When `ORDB = 1` in a Body Packet, `POS` (12 bits) gives the byte offset to the precinct resync point and `PID` (20 bits) encodes `c + s * num_components` (`PID < 2^24`); the payload **MUST NOT** contain bytes from more than one precinct. When `ORDB = 0`, `POS` and `PID` **MUST** be `0`.
2. **Header-Only Scalability Filtering (`RES`, `QUAL`)**:
   - `QUAL` (3 bits): `0` contributes to all layers; otherwise contributes only to quality layer `>= QUAL`, allowing receivers or middleboxes to drop `QUAL > N`.
   - `RES` (3 bits): `0` contributes to all resolution levels; otherwise contributes only to resolution level `(NL + RES - 7)` and above. Discarding packets with `RES > N` reduces decodable resolution by a factor of `2^(7 - N)` without parsing the codestream.
3. **Explicit Colorspace Signaling (`S`, `RANGE`, `PRIMS`, `TRANS`, `MAT`)**:
   - When `S = 1`, ITU-T H.273 code points specify colorimetry and components MUST map to `Y`, `YA`, `RGB`, `RGBA`, `YCbCr`, or `YCbCrA` (with unsigned opacity `A`). When `S = 0`, `PRIMS`, `TRANS`, `MAT`, and `RANGE` **MUST** be `0`.
   - Forward compatibility: senders MUST set `XTRAC = 0` and unassigned bits to `0`; receivers MUST accept non-zero `XTRAC` and ignore `XTRAB` and unassigned bits.

## 3. Code-Block Caching and Security (E933)

- **Code-Block Caching (`C = 1`)**: Permitted only when SDP `cache=true`, and requires `R = 1` (Main Header Reuse across the SSRC). Senders may transmit empty code-blocks (zero code-bytes or HTJ2K Part 15 Magsgn prefix `0xFF80..0xFF8F`) for static regions.
- **Receiver Cache Rule**: On an empty code-block, the receiver **MUST** substitute a cached code-block matching `(spatial coordinates, resolution level, component, sub-band, TP)`; on a non-empty code-block, the receiver **MUST** update the cache entry.
- **Security & Resource Bounds**: Because JPEG 2000 allows dimensions up to `2^32 - 1`, decoders SHOULD bound memory allocation against `width`/`height` and fail gracefully; transport security relies on SRTP / RTP profiles (RFC 3711, RFC 7201).

## 4. Verification Checklist

- [ ] Verify `MH` state transitions (`3` or `1+ -> 2` followed by `0*`) and zero-byte inter-codestream padding handling.
- [ ] Verify `ORDH`/`ORDB` forced to `0` on multi-tile codestreams and `POS`/`PID` zeroed whenever `ORDB = 0`.
- [ ] Verify `RES`/`QUAL` packet dropping yields expected reduced resolution/quality without codestream inspection.
- [ ] Verify `C = 1` enforces `R = 1` and `cache=true`, and matches cache entries on all 5 tuple keys including `TP`.

## Fleet Schedule & CI Cross-References

- Canonical schedule inventory: [`doc/fleet-schedule-registry.md`](../../../fleet-schedule-registry.md)
- Patch-series exchange contract: [`doc/living/patch-series-exchange.md`](../../patch-series-exchange.md)
- Scheduled drift census (`drift census`): [`.github/workflows/drift-census.yml`](../../../../.github/workflows/drift-census.yml) (`17 8 * * *` UTC, `workflow_dispatch`)
- Scheduled docs build (`code book docs`): [`.github/workflows/code-book-docs.yml`](../../../../.github/workflows/code-book-docs.yml) (`push` to `main` on scoped paths, `17 7 * * *` UTC, `workflow_dispatch`)
