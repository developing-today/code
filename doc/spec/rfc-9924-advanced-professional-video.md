# RFC 9924: Advanced Professional Video (APV)

- **RFC:** [RFC 9924](https://www.rfc-editor.org/info/rfc9924/)
- **DOI:** `10.17487/RFC9924`
- **Status:** Informational (Independent Submission Stream; not an Internet Standard)
- **Published:** February 2026
- **Authors:** Y. Lim, M. Park, M. Budagavi, R. Joshi, K. Choi (Samsung Electronics)
- **Tracking:** `Refs #21513`, `Refs #18437`, `Refs #20785`

## 1. Purpose and Design Goals

Advanced Professional Video (APV) is an intra-frame-only professional video coding format engineered for visually lossless high-bitrate recording, editing, and multi-generation post-production workflows at 2K, 4K, and 8K resolutions up to multiple Gbps.

Key architectural constraints:

- **Intra-frame-only coding:** No inter-frame motion compensation or temporal prediction; every frame is independently decodable for random access and non-linear editing.
- **No pixel-domain intra prediction:** Eliminates spatial pixel prediction dependencies; uses transform-domain DC prediction only.
- **Multi-generation resilience:** Maintains perceptual fidelity across repeated decode/re-encode cycles typical of color grading and VFX pipelines.
- **High-throughput parallelism:** Independent rectangular tiles and lightweight variable-length coding enable low-latency software and hardware implementations.

## 2. Raw Bitstream and Access Unit Framing

Per Section 5.3 and Appendix A, a raw APV bitstream prefixes each Access Unit (AU) with a 32-bit unsigned size field `au_size` (`u(32)`):

- `au_size == 0` is prohibited.
- `au_size == 0xFFFFFFFF` is reserved.

Each Access Unit begins with a 4-byte ASCII signature `'aPv1'` (`0x61507631`), followed by one or more Primitive Bitstream Units (PBUs). Each PBU consists of:

- `pbu_size` (`u(32)`): byte length of the PBU payload including its header.
- `pbu_header` (4 bytes):
  - `pbu_type` (`u(8)`)
  - `group_id` (`u(16)`)
  - `reserved_zero_8bits` (`u(8)`)

### PBU Types (Table 3)

| `pbu_type` | Description                  | Notes                                            |
| ---------- | ---------------------------- | ------------------------------------------------ |
| `1`        | Primary frame                | Main video picture payload                       |
| `2`        | Non-primary frame            | Auxiliary/secondary video picture                |
| `25`       | Preview frame                | Low-resolution preview frame                     |
| `26`       | Depth frame                  | Depth map component                              |
| `27`       | Alpha frame                  | Alpha/transparency plane                         |
| `65`       | Access Unit info (`au_info`) | If present, MUST be the first PBU in the AU      |
| `66`       | Metadata                     | Carries structured metadata payloads (Section 8) |
| `67`       | Filler                       | Padding bytes (`0xFF`)                           |

## 3. Color Formats, Bit Depths, and Block Geometry

Per Section 4.2 and Table 2:

| `chroma_format_idc` | Sampling               | Components | `SubWidthC` | `SubHeightC` |
| ------------------- | ---------------------- | ---------- | ----------- | ------------ |
| `0`                 | `4:0:0` (monochrome)   | 1          | 1           | 1            |
| `2`                 | `4:2:2`                | 3          | 2           | 1            |
| `3`                 | `4:4:4`                | 3          | 1           | 1            |
| `4`                 | `4:4:4:4` (with alpha) | 4          | 1           | 1            |

- **Bit depth:** `bit_depth_minus8` in `2..8` (10-bit to 16-bit samples).
- **QP bit-depth offset:** `QpBdOffset = bit_depth_minus8 * 6`.
- **Macroblock and transform sizes:** `MbWidth = 16`, `MbHeight = 16`, `TrSize = 8`.

## 4. Tiling, Transform, Quantization, and Entropy Coding

### 4.1 Independent Rectangular Tiling (Section 4.3)

- Pictures are partitioned into independent rectangular tiles processed in raster-scan order.
- Minimum tile dimensions: `tile_width_in_mbs >= 16`, `tile_height_in_mbs >= 8`.
- Maximum tile grid limits: `TileCols <= 20`, `TileRows <= 20`.
- Tile independence enables parallel multi-core encoding and decoding without cross-tile state sharing.

### 4.2 Transform and Quantization (Sections 5.3.8, 6.3)

- **Transform:** 8x8 integer DCT-like 2D transform defined by the integer `transMatrix` (Figure 25).
- **Scaling table:** `levelScale[0..5] = {40, 45, 51, 57, 64, 71}`.
- **Quantization matrix:** Default flat `q_matrix` value is `16` across all 8x8 frequency positions.
- **Tile QP:** `Qp[i] = tile_qp[i] - QpBdOffset`, yielding an effective range of `-QpBdOffset..51`.

### 4.3 Variable-Length Entropy Coding (Section 7.1)

APV uses a lightweight adaptive variable-length code `h(v)` parameterized by `kParam` derived from recent decoded syntax values:

- `abs_dc_coeff_diff`: `kParam = clip(0, 5, PrevDcDiff >> 1)`
- `coeff_zero_run`: `kParam = clip(0, 2, PrevRun >> 2)`
- `abs_ac_coeff_minus1`: `kParam = clip(0, 4, PrevLevel >> 2)`

## 5. Metadata Payloads (Section 8)

Metadata PBUs (`pbu_type == 66`) encapsulate typed metadata payloads:

- `4`: ITU-T T.35 user data registered by country/provider code.
- `5`: Mastering Display Colour Volume (MDCV) -- CIE 1931 chromaticity coordinates plus 24.8 fixed-point max luminance and 18.14 fixed-point min luminance.
- `6`: Content Light Level (CLL) -- `max_cll` and `max_fall` per CTA-861.3.
- `10`: Filler metadata.
- `170`: User-defined metadata identified by a 128-bit UUID per RFC 9562.

Decoders MUST safely ignore unrecognized metadata payload types without aborting frame decoding.

## 6. Profiles, Levels, and Bands (Section 9)

### 6.1 Profiles (Section 9.3)

| Profile Name | `profile_idc` | Sampling  | Bit Depth |
| ------------ | ------------- | --------- | --------- |
| `422-10`     | `33`          | `4:2:2`   | 10-bit    |
| `422-12`     | `44`          | `4:2:2`   | 12-bit    |
| `444-10`     | `55`          | `4:4:4`   | 10-bit    |
| `444-12`     | `66`          | `4:4:4`   | 12-bit    |
| `4444-10`    | `77`          | `4:4:4:4` | 10-bit    |
| `4444-12`    | `88`          | `4:4:4:4` | 12-bit    |
| `400-10`     | `99`          | `4:0:0`   | 10-bit    |

### 6.2 Levels and Bands (Section 9.4, Table 4)

- `level_idc = 30 * level`, spanning Level `1` through Level `7.1` (e.g., 4K60 maps to Level `4.1`, 8K60 to Level `5.1`, 8K120 to Level `6`).
- `band_idc` ranges from `0` to `3`, scaling maximum bitrate ceilings up to `171,172 Mbit/s` at Level `7.1` Band `3`.

## 7. Security, IANA, and Ecosystem Context

- **Security Considerations (Section 10):**
  - Predictable bitstream headers (`'aPv1'`), filler bytes (`0xFF`), and constant framing structures may leak metadata or provide known plaintext when encrypted without proper AEAD/randomization.
  - Implementations MUST guard against integer overflow in `frame_width * frame_height` and buffer size calculations before allocating frame buffers.
  - Decoders MUST enforce bounds on `au_size`, `pbu_size`, tile counts, and bit-reader offsets to prevent memory overruns, and MUST ignore unrecognized metadata types.
- **IANA Considerations (Section 11):** RFC 9924 specifies no IANA actions.
- **Reference Ecosystem (Appendix B):** Implemented in ASWF OpenAPV, Android 16 (AOSP), and FFmpeg.
