# RFC 8142: GeoJSON Text Sequences

Refs #21513, #18437, #20785

## Primary Sources

- [RFC 8142: GeoJSON Text Sequences](https://www.rfc-editor.org/info/rfc8142/)
- [RFC 7464: JavaScript Object Notation (JSON) Text Sequences](https://www.rfc-editor.org/rfc/rfc7464)

## Motivation

Standard GeoJSON (`RFC 7946`) packages large geographic datasets into a single `FeatureCollection` JSON object whose `features` array can contain tens of thousands or millions of features with large coordinate arrays. Parsing or streaming a single giant JSON document requires buffering or specialized streaming parsers and prevents incremental record recovery.

## Format Specification

RFC 8142 (April 2017) specializes RFC 7464 JSON Text Sequences for GeoJSON:

- A **GeoJSON text sequence** consists of zero or more individual GeoJSON (`RFC 7946`) texts.
- Each GeoJSON text is encoded in **UTF-8** (`RFC 3629`).
- Each element is **preceded by one ASCII Record Separator (`RS`, `0x1E`)** character (`RFC 20`) and **followed by one ASCII Line Feed (`LF`, `0x0A`)** character.

## Operational & Interoperability Properties

- **Streaming & incremental processing**: Producers can emit GeoJSON features one record at a time without knowing total feature counts up front, and consumers can process records incrementally with bounded memory.
- **Fault isolation**: Because RFC 8142 builds directly on RFC 7464 framing, parsers can detect truncated or malformed GeoJSON records and resynchronize at the next `RS` (`0x1E`) delimiter instead of aborting the entire geographic feed.
- **Security**: Inherits RFC 7464 and JSON security considerations -- provides no cryptographic integrity protection and requires parsers to handle untrusted or malformed streams safely.
