# Research Supplement: RFC 9695 -- The 'haptics' Top-Level Media Type

- **Track / Cells**: Track E (`E892-E894`)
- **Batch**: `21513-b675` (`primary-producer-seat`)
- **References**: Refs #21513, Refs #18437, Refs #20785
- **Primary Source**: [RFC 9695: The 'haptics' Top-Level Media Type](https://www.rfc-editor.org/info/rfc9695/) (DOI: [10.17487/RFC9695](https://doi.org/10.17487/RFC9695))
- **Publication Metadata**: March 2025 | Proposed Standard (updated by RFC 9993) | MEDIAMAN WG (ART Area) | Authors: Y. K. Muthusamy, C. Ullrich

## 1. Executive Scope

RFC 9695 registers `haptics` in the IANA Top-Level Media Types registry under the criteria established by RFC 9694 (BCP 13). Touch and tactile media previously lacked a dedicated top-level type, forcing implementations to overload `application/*`, `audio/*`, or `video/*` containers. Standardizing `haptics` provides an interoperable MIME classification for tactile waveforms, descriptive effect timelines, and coded haptic bitstreams across mobile, XR, automotive, and multimedia streaming ecosystems.

## 2. Haptic Sub-Modalities and Container Alignment

RFC 9695 scopes the `haptics` top-level type across five primary tactile sub-modalities:

1. **Vibrotactile**: Tactile vibrations driven by linear resonant actuators (LRAs), eccentric rotating mass (ERM) motors, or voice coils.
2. **Kinesthetic (Force Feedback)**: Force, torque, and resistance cues rendered by robotic linkages, exoskeletons, or motorized controllers.
3. **Surface Friction**: Modulated surface texture and electrostatic/ultrasonic friction effects.
4. **Spatial Non-Contact**: Mid-air ultrasonic phased-array tactile stimulation.
5. **Thermal**: Controlled heating and cooling cues rendered via Peltier or resistive elements.

### ISOBMFF (ISO/IEC 14496-12) Alignment

Aligned with ISO/IEC 14496-12 (7th Edition, January 2022), RFC 9695 clarifies MIME dispatch rules when haptic tracks are multiplexed inside MP4 containers:

| Container Track Composition                  | Required Media Type |
| -------------------------------------------- | ------------------- |
| Haptics tracks only                          | `haptics/mp4`       |
| Video + audio + haptics (or video + haptics) | `video/mp4`         |
| Audio + haptics (no video)                   | `audio/mp4`         |

### Fallback and Parameter Extensibility

- Unrecognized subtypes under `haptics/*` SHOULD be treated as `application/octet-stream` so intermediaries and user agents do not misinterpret opaque binary payloads.
- Unrecognized parameter sub-values within comma-separated parameter lists SHOULD be ignored to preserve forward compatibility.

## 3. Initial Subtype Registrations (Section 4.3)

RFC 9695 establishes three foundational subtypes alongside references to existing ecosystem formats (Apple `ahap`, Android 11 OGG haptics, `ivs`, `hapt`, and IEEE 1918.1.1-2024):

- **`haptics/ivs`** (`.ivs`): XML-based, device-independent encoder input format defined in ISO/IEC JTC 1/SC 29/WG 2 N0072 for authoring and feeding haptic encoders.
- **`haptics/hjif`** (`.hjif`): JSON-based, human-readable Haptics JSON Interchange Format specified in ISO/IEC 23090-31 for representing temporal and spatial tactile effects.
- **`haptics/hmpg`** (`.hmpg`): Compact, streamable binary haptic coding format specified in ISO/IEC 23090-31 for bandwidth-constrained delivery and synchronized playback.

## 4. Security and Physical Safety Considerations (Section 3)

Unlike purely passive audiovisual media, haptic payloads directly drive physical actuators and frequently cross privilege boundaries:

1. **Parser and Driver Attack Surface**: Descriptive XML (`haptics/ivs`) and JSON (`haptics/hjif`) payloads are parsed in user space or kernel-adjacent haptic driver stacks. Malformed structures, entity expansion, or unchecked buffer lengths can trigger arbitrary code execution or driver crashes.
2. **Physical Injury Hazards**: Thermal actuators and kinesthetic (force-feedback) hardware can inflict burns or mechanical injury if untrusted haptic streams command excessive temperature, sustained duty cycles, or unsafe force/torque envelopes. Implementations MUST enforce hardware- and OS-level amplitude, frequency, thermal, and force clamping independent of media payload metadata.

## 5. Architecture Takeaways for Spec-Gen and Media Tooling

- **Content-Type Negotiation**: HTTP servers, CDNs, and asset pipelines serving `.ivs`, `.hjif`, or `.hmpg` assets should emit the exact `haptics/*` media types rather than `application/xml`, `application/json`, or `application/octet-stream`.
- **Validation Gates**: Any schema validator or ingest service accepting `haptics/ivs` or `haptics/hjif` should treat payloads as untrusted structured input (disabling XML external entities, bounding nesting depth) and enforce actuator safety envelope checks before rendering.
- **Registry Hygiene**: Track updates introduced by RFC 9993 when maintaining MIME tables and subtype registries.
