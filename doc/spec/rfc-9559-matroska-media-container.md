# RFC 9559: Matroska Media Container Format Specification

## Metadata

- **RFC**: 9559
- **Title**: Matroska Media Container Format Specification
- **Published**: October 2024
- **Status**: Proposed Standard (IETF)
- **Authors**: S. Lhomme, M. Bunkus, D. Rice
- **Updates**: RFC 8794
- **DOI**: `10.17487/RFC9559`
- **Source**: https://www.rfc-editor.org/info/rfc9559/ (full text: https://www.rfc-editor.org/rfc/rfc9559.html)

## 1. Overview and EBML Updates (Section 4)

RFC 9559 specifies the Matroska audiovisual container format (versions 1 through 4; version 4 is current while versions 1-3 are unmaintained) built upon Extensible Binary Meta Language (EBML, RFC 8794). Matroska is a container envelope only and does not define media codecs.

### 1.1 Update to RFC 8794 (Section 4.2)

RFC 9559 updates RFC 8794 to make the 1-octet EBML Element ID `0x80` valid (used by `ChapterDisplay`, resolving RFC 8794 Errata #7189 and #7191). This expands the valid 1-octet Element ID range to `0x80`-`0xFE` (127 valid IDs, leaving only `0xFF` reserved).

### 1.2 Matroska EBML Constraints (Sections 4.3-4.4)

- `docType` MUST be `"matroska"`.
- `EBMLMaxIDLength` is `4`; `EBMLMaxSizeLength` is in the range `1..8`.
- The Root Element (`Segment`, `0x18538067`) and all eight Top-Level Elements MUST use 4-octet Element IDs.
- Writers MUST NOT emit Empty Elements for integer/date elements whose default value is non-zero or for float elements whose default value is not `0x0p+0`.

## 2. Top-Level Segment Structure (Sections 4.5, 5, 6)

Every Matroska `Segment` (`0x18538067`) organizes data under up to eight Top-Level Elements:

| Element       | Element ID   | Role and Key Constraints                                                                                                                                                                                           |
| :------------ | :----------- | :----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `SeekHead`    | `0x114D9B74` | Byte-offset index to other top-level elements (`maxOccurs = 2`)                                                                                                                                                    |
| `Info`        | `0x1549A966` | Only REQUIRED top-level element; sets `TimestampScale` (default `1000000` ns = 1 ms)                                                                                                                               |
| `Tracks`      | `0x1654AE6B` | Contains `TrackEntry` (`0xAE`) descriptors (`TrackType`: 1=video, 2=audio, 3=complex, 16=logo, 17=subtitle, 18=buttons, 32=control, 33=metadata); `LanguageBCP47` (RFC 5646) overrides legacy ISO 639-2 `Language` |
| `Chapters`    | `0x1043A770` | `EditionEntry` structures supporting Simple, Ordered, and Nested Chapters                                                                                                                                          |
| `Cluster`     | `0x1F43B675` | Media payload container with mandatory `Timestamp`, `SimpleBlock` (`0xA3`), and `BlockGroup` (`0xA0`); recommended max 5 seconds or 5 MB per cluster                                                               |
| `Cues`        | `0x1C53BB6B` | Temporal seek index mapping timestamps to Cluster offsets                                                                                                                                                          |
| `Attachments` | `0x1941A469` | Embedded assets such as cover art (JPEG/PNG) and fonts (RFC 8081); Readers MUST NOT execute attachments                                                                                                            |
| `Tags`        | `0x1254C367` | Hierarchical metadata (`TargetTypeValue` 10-70); Tag values take precedence over `TrackEntry\Name` and `ChapString`                                                                                                |

## 3. Blocks, Lacing, Timestamps, and Random Access (Sections 10-11)

- **Block vs. SimpleBlock**: Both carry a VINT `TrackNumber` (1-8 octets), a signed 16-bit timestamp offset in Track Ticks, flags, and frame payloads. `SimpleBlock` (`0xA3`) adds Keyframe (`KEY`) and Discardable (`DIS`) flags in its header, whereas `BlockGroup` (`0xA0`) wraps a `Block` with auxiliary elements such as `ReferenceBlock` and `BlockDuration`.
- **Lacing Modes**:
  - `00b`: No lacing (mandatory when a block contains a single frame).
  - `01b`: Xiph lacing.
  - `11b`: EBML lacing (signed VINT size deltas).
  - `10b`: Fixed-size lacing (all frames equal size).
- **Timestamp Domains**:
  - **Matroska Ticks**: Nanoseconds.
  - **Segment Ticks**: `value * TimestampScale` nanoseconds.
  - **Track Ticks**: `value * TrackTimestampScale * TimestampScale` nanoseconds.
  - Effective presentation timestamp (PTS) subtracts `CodecDelay` from the block timestamp.
- **Random Access Points (RAPs)**: Signaled by setting the `KEY` flag in `SimpleBlock` or omitting `ReferenceBlock` in `BlockGroup`. Intra-only non-RAP frames (such as in AV1 or VP9) MUST NOT set `KEY` and, in a `BlockGroup`, MUST include `ReferenceBlock = 0`.

## 4. Linked Segments, Streaming, Encryption, and IANA (Sections 14, 17, 23, 26, 27)

- **Segment Linking**:
  - **Hard Linking**: Chains segments via `NextUUID` and `PrevUUID`; when both are present, `NextUUID` takes precedence.
  - **Medium Linking**: Uses Ordered Chapters with `ChapterSegmentUUID` (supporting Linked-Duration and Linked-Edition playback).
- **Livestreaming**: Uses an unknown-size `Segment` (all-1s VINT size) or concatenated segments. Continuous live streams MUST omit `SeekHead`, `Cues`, `Chapters`, and `Attachments`.
- **Encryption Hooks**: `ContentEncryption` defines container-level schema hooks (supporting AES-CTR and AES-CBC) without defining key management. Writers MUST NOT use insecure algorithms (such as DES, 3DES, or Blowfish) for new files.
- **IANA Registries (Section 27)**: Establishes 17 Matroska IANA registries -- including "Matroska Element IDs" (1-octet: RFC Required; 2-octet: Specification Required; 3-octet and 4-octet: First Come First Served) -- and registers Matroska media types.
