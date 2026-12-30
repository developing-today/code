# Research Supplement: IETF RFC 4978 -- The IMAP COMPRESS Extension

- **Batch / Track**: `21513-b460` / Track C (`C610-C612`)
- **Tracking Refs**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**:
  - A. Gulbrandsen, "The IMAP COMPRESS Extension", IETF RFC 4978 (Standards Track / Proposed Standard, LEMONADE WG, August 2007): https://www.rfc-editor.org/info/rfc4978/

## 1. Overview and Capability Advertisement

RFC 4978 defines the `COMPRESS` extension for IMAP4rev1 (augmenting the RFC 3501 grammar), enabling bidirectional stream compression over an IMAP connection. Servers advertise support via the `COMPRESS=DEFLATE` capability registered with IANA.

## 2. The `COMPRESS` Command

- **Arguments**: Name of compression mechanism (specifically `"DEFLATE"`).
- **Responses**: None (untagged).
- **Tagged Results**:
  - `OK`: Compression is enabled; the server compresses subsequent responses and expects the client to compress subsequent commands.
  - `NO`: Compression is already active via another transport layer (for example, `NO [COMPRESSIONACTIVE] DEFLATE active via TLS`).
  - `BAD`: Unknown command, invalid/unknown compression argument, or `COMPRESS` is already active on the IMAP layer.

## 3. Compression Efficiency Characteristics

RFC 4978 Section 4 (informative) highlights three workload classes across an IMAP stream:

1. **Client commands and IMAP protocol responses**: Highly repetitive; `zlib` even at its least CPU-intensive level typically compresses IMAP responses to 25-40% of their original size.
2. **Email headers**: Highly compressible and benefit from sharing the same sliding dictionary as protocol responses.
3. **Email body text**: Short ASCII/text bodies and repeated quoted lines across messages in the same thread compress substantially when read over the same stream dictionary.

## 4. Security and Specification Notes

- **Security considerations**: Inherits TLS compression security considerations (referencing RFC 3749); implementers must account for compression side-channel risks when combining application-layer compression with sensitive credentials or cross-origin secrets.
- **Scope**: This supplement is additive and documentation-only (`doc/`); no runtime protocol code or build targets are modified.
