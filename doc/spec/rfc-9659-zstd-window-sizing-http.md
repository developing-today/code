# RFC 9659: Window Sizing for Zstandard Content Encoding

## Document Metadata

| Field                | Value                                                     |
| -------------------- | --------------------------------------------------------- |
| RFC Number           | RFC 9659                                                  |
| Title                | Window Sizing for Zstandard Content Encoding              |
| Category             | Informational                                             |
| Published            | September 2024                                            |
| Updates              | RFC 8878                                                  |
| Authors              | N. Jaju, Ed. (Google), W. F. Handte, Ed. (Meta Platforms) |
| Working Group / Area | HTTP (HTTPBIS) / Web and Internet Transport (WIT)         |
| Stream               | IETF                                                      |
| DOI                  | 10.17487/RFC9659                                          |
| Canonical URL        | https://www.rfc-editor.org/info/rfc9659/                  |

## 1. Overview and Scope

RFC 9659 updates RFC 8878 ("Zstandard Compression and the `application/zstd` Media Type") for HTTP contexts where the `zstd` content coding token is used.

In Zstandard (RFC 8878 Section 3.1.1.1.2), `Window_Size` specifies the maximum back-reference distance and therefore bounds the decompression buffer memory required by a decoder. Zstandard allows `Window_Size` from a minimum of `1 KB` up to `(1<<41) + 7*(1<<38)` bytes (`3.75 TB`). While RFC 8878 Section 3.1.1.1.2 only _recommended_ an `8 MB` limit, browsers and user agents enforce hard memory caps to prevent memory exhaustion, causing decoding failures when servers send frames with larger windows. RFC 9659 upgrades the `8 MB` HTTP `zstd` window limit from a recommendation to a mandatory requirement.

## 2. Normative Window Size Requirements (Section 3)

When using the `zstd` HTTP content coding:

- **Decoders**: MUST support a `Window_Size` of up to and including **8 MB**.
- **Encoders**: MUST NOT generate frames requiring a `Window_Size` larger than **8 MB**.

## 3. Security Considerations (Section 4)

- RFC 9659 introduces no new security considerations beyond RFC 8878.
- Decoders must still account for non-compliant or malicious peers sending oversized frames that exceed the `8 MB` limit and fail decoding cleanly when such invalid frames are received.

## 4. IANA Considerations (Section 5)

RFC 9659 updates the `zstd` entry in the `HTTP Content Coding Registry` (`Hypertext Transfer Protocol (HTTP) Parameters`):

| Field       | Updated Value                                                                                       |
| ----------- | --------------------------------------------------------------------------------------------------- |
| Name        | `zstd`                                                                                              |
| Description | A stream of bytes compressed using the Zstandard protocol with a Window_Size of not more than 8 MB. |
| Reference   | RFC 9659 and RFC 8878                                                                               |

## 5. Implementation Checklist

- Configure HTTP response compressors using `Content-Encoding: zstd` with a maximum `windowLog <= 23` (`8 MB`, `8,388,608` bytes).
- Configure HTTP `zstd` decoders to accept `Window_Size <= 8 MB` and return a clean decode error on frames requesting larger windows.
