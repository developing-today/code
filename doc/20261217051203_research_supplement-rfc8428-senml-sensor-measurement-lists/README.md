# RFC 8428: Sensor Measurement Lists (SenML) Data Model & Multi-Format Encodings

- **Programme**: Spec-gen producer programme (`#20785`)
- **Story / Cells**: `#21513` -- Track C (`C376`-`C378`), Batch `21513-b284`
- **Primary Source**: https://www.rfc-editor.org/info/rfc8428/
- **Secondary Source**: https://www.iana.org/assignments/senml

## 1. Overview & Pack/Record Structure

RFC 8428 (Standards Track, August 2018) specifies **Sensor Measurement Lists (SenML)**, a compact data model for representing simple sensor readings and device parameters on constrained IoT devices and networks. A SenML message is a **Pack** consisting of an ordered array of **Records**, where each record carries short-keyed fields. RFC 8428 defines interoperable serializations and registered media types across four wire formats: **JSON**, **CBOR**, **XML**, and **EXI** (plus a streaming form, **SenSML**, in Section 4.8, which uses an indefinite-length array in CBOR).

## 2. Base Fields vs. Regular Fields & CBOR Integer Labels

To avoid repeating long device identifiers, timestamps, or units across consecutive readings, **Base fields** apply cumulatively to the current record and subsequent records until overridden:

| Field         | JSON/XML Label | CBOR Label | Type / Semantics                                                     |
| ------------- | -------------- | ---------- | -------------------------------------------------------------------- |
| Base Version  | `bver`         | `-1`       | Integer; SenML specification version                                 |
| Base Name     | `bn`           | `-2`       | String; prepended to each record's `n`                               |
| Base Time     | `bt`           | `-3`       | Number; added to each record's `t`                                   |
| Base Unit     | `bu`           | `-4`       | String; default unit when `u` is absent                              |
| Base Value    | `bv`           | `-5`       | Number; added to numeric `v` values                                  |
| Base Sum      | `bs`           | `-6`       | Number; added to `s` sum values                                      |
| Name          | `n`            | `0`        | String; sensor name suffix                                           |
| Unit          | `u`            | `1`        | String; unit from IANA SenML Units registry                          |
| Value         | `v`            | `2`        | Numeric measurement value                                            |
| String Value  | `vs`           | `3`        | String measurement value                                             |
| Boolean Value | `vb`           | `4`        | Boolean measurement value                                            |
| Sum           | `s`            | `5`        | Integrated sum over time                                             |
| Time          | `t`            | `6`        | Relative or absolute measurement timestamp                           |
| Update Time   | `ut`           | `7`        | Maximum expected time before next update                             |
| Data Value    | `vd`           | `8`        | Binary payload (unpadded base64url in JSON/XML; byte string in CBOR) |

## 3. Resolution Rules, Value Constraints & Fragment Identifiers

- **Value presence & exclusivity**: In Section 4.2, a valid record typically carries at most one typed value field (`v`, `vs`, `vb`, or `vd`), while `v`/`vs`/`vb`/`vd` may be omitted when `s` (Sum) is present.
- **Data value encoding**: Binary `vd` payloads use unpadded URL-safe Base64 (`RFC 4648` Section 5) in JSON and XML, avoiding padding overhead.
- **Record fragment identifiers (Section 9)**: SenML defines 1-based record selection fragments such as `rec=3`, `rec=3-6`, `rec=19-*`, and comma-separated combinations (`rec=3-5,10,19-*`).
- **Extensible units**: Section 12.1 establishes the IANA SenML Units registry (later extended with secondary units in RFC 8798).

## 4. Operational & Spec-Gen Takeaways

- **Deterministic resolution**: Converting a SenML Pack into resolved records requires single-pass left-to-right propagation of active `bn`, `bt`, `bu`, `bv`, and `bs` state so streaming SenSML decoders and batch decoders yield identical resolved records.
- **Cross-format fidelity**: Schema generators targeting both JSON and CBOR must map string labels (`bn`, `bt`, `n`, `v`, `t`) 1-to-1 to their negative/non-negative CBOR integer labels (`-2`, `-3`, `0`, `2`, `6`) to preserve wire compactness.
