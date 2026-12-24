# RFC 2397: The `data` URL Scheme (Syntax, Media Type Defaults, and Base64 Encoding)

- **Batch**: `21513-b320` (`code-producer-seat`)
- **Track / Cells**: Track C (`C424`-`C426`)
- **Primary Source**: https://www.rfc-editor.org/info/rfc2397/ (L. Masinter, Standards Track, August 1998)
- **Tracking**: `Refs #21513`, `Refs #18437`, `Refs #20785`

## 1. Purpose and Syntax

RFC 2397 defines the `data:` URL scheme to embed small data items directly inline ("immediate addressing") as if they were externally referenced resources:

```abnf
dataurl   := "data:" [ mediatype ] [ ";base64" ] "," data
mediatype := [ type "/" subtype ] *( ";" parameter )
data      := *urlchar
parameter := attribute "=" value
```

- The comma `,` delimiter is mandatory even when `data` is empty.
- The `data:` scheme has **no relative URL forms** and carries no authority component.

## 2. Media Type Defaults and Parameters

- **Default media type**: When `<mediatype>` is omitted entirely (for example, `data:,Hello%20World`), it defaults to `text/plain;charset=US-ASCII`.
- **Shorthand charset**: `type "/" subtype` (`text/plain`) may be omitted while still supplying parameters such as `;charset=UTF-8` (for example, `data:;charset=UTF-8,Hello`).
- **Parameter escaping**: Unlike RFC 2045 MIME headers where parameter values can use quoted strings, double quotes are not valid `urlchar` tokens; RFC 2397 advises URL percent-encoding (`%xx`) for parameter values containing RFC 2045 `tspecial` characters.
- **Disambiguating `;base64`**: The optional `;base64` indicator is distinguished from media-type parameters because it has no `=value` suffix and appears immediately before the `,` delimiter.

## 3. Payload Encoding Modes

| Mode                 | Representation                                                                                | Notes                                                                            |
| -------------------- | --------------------------------------------------------------------------------------------- | -------------------------------------------------------------------------------- |
| Default (non-base64) | Raw ASCII `urlchar` octets + `%xx` hex percent-encoding for octets outside the safe URL range | Best for short ASCII/UTF-8 text payloads                                         |
| `;base64`            | Standard Base64 alphabet (with `+` and `/` as characters 62 and 63, not URL-safe Base64)      | Best for small binary payloads (~33% size overhead before transport compression) |

## 4. Length Limits and Practical Scope

RFC 2397 explicitly scopes `data:` URLs to short values because embedding contexts may enforce attribute or URI length limits (the RFC cites historical HTML/SGML limits such as `LITLEN` = 1024 and `ATTSPLEN`/`TAGLEN` = 2100).

## 5. Verification Checklist (Static Audit)

- Confirm `data:[<mediatype>][;base64],<data>` grammar, mandatory comma, and absence of relative URL forms.
- Confirm omitted `<mediatype>` defaults to `text/plain;charset=US-ASCII` and shorthand parameter-only form omits `text/plain`.
- Confirm `;base64` is distinguished by lacking `=value` and uses standard Base64 (`+` and `/`).
