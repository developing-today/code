# RFC 2183: MIME Content-Disposition Header Field and File Metadata Parameters

- **Track / Cells**: Track C (`C418`-`C420`)
- **Batch**: `21513-b316` (`code-producer-seat`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Primary Source**: <https://www.rfc-editor.org/info/rfc2183/>
- **Companion Reference**: <https://datatracker.ietf.org/doc/html/draft-harding-ediint-filename-preservation-03>

## 1. Grammar and Disposition Types

RFC 2183 (R. Troost, S. Dorner, K. Moore, August 1997; updating RFC 1806) defines the optional `Content-Disposition` MIME header field for communicating how a Mail User Agent (MUA) should present a message body or multipart subpart:

- **Syntax**: `Content-Disposition: disposition-type *(";" disposition-parm)`, where `disposition-type` is case-insensitive (`inline`, `attachment`, or an IANA-registered `extension-token`).
- **`inline` (Section 2.1)**: Indicates the body part is intended to be displayed automatically upon viewing the message, if the MUA can render its media type.
- **`attachment` (Section 2.2)**: Indicates the body part is separate from the main body and its presentation should not proceed without explicit user action (such as saving to disk or opening explicitly).
- **Unrecognized types and parameters (Section 2.8)**: An MUA MUST treat an unrecognized `disposition-type` as `attachment` and MUST ignore unrecognized `disposition-parm` parameters.

## 2. File Transfer Parameters and Encoding Rules

RFC 2183 defines five standard parameters (distinct from HTTP's RFC 6266 profile, which omits the date and size parameters):

1. **`filename` (Section 2.3)**: Suggests a filename if the user chooses to store the body part externally. Values containing only non-`tspecials` ASCII characters may be unquoted `token`s; values containing `tspecials` must be `quoted-string`s. Non-ASCII or long parameter values use the RFC 2231 parameter encoding mechanism.
2. **`creation-date` (Section 2.4)**: Quoted RFC 822/5322 date-time indicating when the file was created.
3. **`modification-date` (Section 2.5)**: Quoted date-time indicating when the file was last modified.
4. **`read-date` (Section 2.6)**: Quoted date-time indicating when the file was last read.
5. **`size` (Section 2.7)**: Approximate file size in octets (decimal digits), useful for pre-allocating storage or checking available space before saving.

## 3. Multipart Nesting and Security Considerations

- **Multipart interaction (Section 2.9)**: `Content-Disposition` may appear on a `multipart` container itself. If a multipart carries `attachment`, presentation of the entire multipart waits for explicit user action; once opened, individual subpart dispositions govern how each subpart is presented. `Content-Disposition` is also permitted on the main message body (Section 2.10).
- **Filesystem safety (Section 5)**: Receiving MUAs MUST NOT blindly trust sender-supplied `filename` values -- they must strip directory traversal path components, respect target filesystem character/length limits, and avoid silently overwriting existing files.

## 4. Relevance to Spec-Gen and MIME Parser Testing

MIME parser and serializer specifications should enforce:

- Case-insensitive matching on `inline` / `attachment`, fallback of unknown disposition types to `attachment`, and silent ignoring of unknown parameters.
- Strict separation between MIME RFC 2183 metadata (`creation-date`, `modification-date`, `read-date`, `size`, nested multipart handling) and HTTP RFC 6266 download headers.
- Path-sanitization and no-clobber invariants when materializing `filename` parameters.
