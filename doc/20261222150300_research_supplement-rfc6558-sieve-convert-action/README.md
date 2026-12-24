# Research Supplement: RFC 6558 -- Sieve Extension for Converting Messages before Delivery (`convert`)

- **Batch**: `21513-b541` (`code-producer-seat`)
- **Track / Cells**: Track C (`C718-C720`)
- **References**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Sources**:
  - IETF RFC 6558, _Sieve Extension for Converting Messages before Delivery_ (A. Melnikov, B. Leiba, K. Li, March 2012): <https://www.rfc-editor.org/info/rfc6558/>
  - IETF RFC 9122, _IANA Registry for Sieve Actions_: <https://www.rfc-editor.org/info/rfc9122/>

## 1. Purpose and Capability String

RFC 6558 bridges the IMAP `CONVERT` media-transformation model (RFC 5259) into the Sieve email filtering language (RFC 5228), enabling mail delivery agents to transcode MIME body parts (for example, `image/tiff` to downscaled `image/jpeg`) automatically before final mailbox delivery. Scripts opt in with:

```sieve
require ["convert"];
```

## 2. Syntax and Semantics of `convert`

The `convert` command takes three positional arguments:

1. `quoted-from-media-type` (string): Source MIME media type/subtype to match (e.g., `"image/tiff"`).
2. `quoted-to-media-type` (string): Target MIME media type/subtype (e.g., `"image/jpeg"`).
3. `transcoding-params` (string-list): Key-value conversion parameters defined by RFC 5259 / IANA Media Feature Tags (e.g., `["pix-x=320", "pix-y=240"]`).

Example (RFC 6558 Section 3.1):

```sieve
require ["convert"];
convert "image/tiff" "image/jpeg" ["pix-x=320", "pix-y=240"];
```

## 3. Interaction with Implicit Keep, Tests, and Multiple Actions

- **Does NOT cancel implicit keep**: Per RFC 6558 and the IANA Sieve Actions Registry (RFC 9122), `convert` modifies the in-flight message representation without canceling implicit keep.
- **Immediate visibility to subsequent tests and actions**: All tests and actions evaluated after a successful `convert` operate on the **altered** message (including updated MIME structure, content types, and sizes).
- **Usable as a test**: `convert` may also appear in a test context (`if convert ...`), evaluating to `true` when all matching body parts are converted successfully (or when no matching parts exist) and `false` if conversion fails, leaving the message unchanged on failure so scripts can branch cleanly.
- **IMAP Events compatibility**: Usable with Sieve in IMAP (`IMAPSieve`, RFC 6785) as recorded in RFC 9122.

## 4. Security and Operational Considerations

- Inherits all security considerations of RFC 5259 (IMAP `CONVERT`) and RFC 5228 (Sieve): transcoders process untrusted MIME attachments and must run with strict CPU, memory, and output-size bounds to prevent decompression or transcoding DoS.
- Because `convert` alters MIME body parts in place, it invalidates DKIM body hashes (`bh=`) and breaks S/MIME or OpenPGP signatures covering those parts; deploy `convert` only after authentication/signature verification has completed.

## 5. Primary References

- A. Melnikov, B. Leiba, K. Li, _Sieve Extension for Converting Messages before Delivery_, RFC 6558, March 2012: <https://www.rfc-editor.org/info/rfc6558/>
- A. Melnikov, _IANA Registry for Sieve Actions_, RFC 9122, June 2023: <https://www.rfc-editor.org/info/rfc9122/>
