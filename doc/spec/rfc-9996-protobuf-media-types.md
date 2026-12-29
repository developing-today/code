# RFC 9996: Media Types for Protocol Buffers

- **Document:** [RFC 9996](https://www.rfc-editor.org/info/rfc9996/)
- **DOI:** `10.17487/RFC9996`
- **Status:** Informational (IETF Stream)
- **Date:** July 2026
- **Working Group / Area:** Dispatch (DISPATCH) / Applications and Real-Time Area (ART)
- **Authors:** M. Kucherawy, Ed., W. Kumari (Google), R. Sloan (Google)
- **Relationships:** Registers IANA Media Types per RFC 6838 and RFC 6839

## 1. Purpose and Scope

RFC 9996 registers two official IANA media types for serialized Protocol Buffers ("Protobuf") payloads -- `application/protobuf` for the binary wire format and `application/protobuf+json` for the ProtoJSON wire format -- and deprecates historical unregistered `x-` aliases. These media types apply strictly to serialized object instances, never to `.proto` IDL schema definitions (which use appropriate text media types).

## 2. Registered Media Types (Section 7)

| Media Type                  | Required Parameters                           | Optional Parameters                                      | Deprecated Aliases                                    | Change Controller |
| --------------------------- | --------------------------------------------- | -------------------------------------------------------- | ----------------------------------------------------- | ----------------- |
| `application/protobuf`      | None                                          | `encoding` (default `"binary"`), `version` (default `1`) | `application/x-protobuf`, `application/x-protobuffer` | IETF              |
| `application/protobuf+json` | `charset` (MUST be `utf-8`, case-insensitive) | `encoding` (default `"json"`), `version` (default `1`)   | `application/x-protobuf+json`                         | IETF              |

- **Intended usage:** `COMMON` for both registrations.
- **Encoding considerations:** `binary` for `application/protobuf` (base64 per RFC 4648 recommended over non-binary transports); identical to `application/json` (RFC 8259 Section 11) for `application/protobuf+json`.

## 3. Encoding and Versioning Rules (Sections 4 and 5)

1. **`encoding` Parameter Validation:** Valid values are `"binary"` and `"json"`. Any other value MUST be treated as an error. Supplying `encoding=json` with `application/protobuf` or `encoding=binary` with `application/protobuf+json` MUST be treated as an error.
2. **Wire Format vs. IDL Schema Editions:** Protobuf IDL editions (`Proto2`, `Proto3`, `Edition2023`, `Edition2024`, and future editions) evolve the schema language independently of the wire format; serialized objects remain wire-compatible across editions, though implicit semantic differences exist (for example, `Proto2` treats unknown enum values as invalid whereas `Proto3` retains them).
3. **`version` Parameter:** Identifies the wire encoding specification version (default `1`; unversioned encodings are treated as version `1`), not the IDL edition. Clients MUST reject payloads carrying an unsupported `version` number.

## 4. Security Considerations (Section 6)

- **No Executable Code or Built-In Security:** Serialized Protobuf payloads carry no directly executable code and provide no confidentiality, integrity, privacy, or compression. Applications requiring transport security should layer TLS 1.3 (RFC 8446) or equivalent protections.
- **Resource Exhaustion:** Parsers must guard against malformed binary payloads crafted to trigger excessive memory allocation.
- **String and Bytes Validation:** Because UTF-8 validation on `string` fields is optional depending on Protobuf edition features, receivers should perform explicit well-formedness checks and rely on maintained Unicode/internationalization libraries (RFC 8264, RFC 9839).
- **Web Sniffing and CORB Defenses:** To prevent browsers from misinterpreting Protobuf payloads as active content (such as JavaScript), servers should follow RFC 9205 anti-sniffing guidance and consider base64-encoding binary responses on the Web. JSON serializations MUST use `application/protobuf+json` with `charset=utf-8` so the `+json` structured syntax suffix (RFC 6839) enables Cross-Origin Read Blocking (CORB) and avoids encoding confusion attacks.
- **`google.protobuf.Any` Type URLs:** Although `Any` embeds a schema reference URI, widely deployed Protobuf implementations do not automatically dereference it.
