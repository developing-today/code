# Track C Supplement (C76-C78): HTTP Content-Disposition (RFC 6266) -- Attachments, filename* & Injection Safety

- **Status**: Additive research supplement (producer-complete, statically audited; awaiting review and merge)
- **Workstream**: `developing-today/code#21513` (parent `#18437`, epic `#20785`)
- **Track / Matrix Cells**: Track C (HTTP, APIs, Networking & Transport Protocols) -- `C76`, `C77`, `C78`
- **Created**: 2026-12-12T11:15:00Z

## 1. Scope & Motivation

When web applications serve user-uploaded files, generated reports, or binary
artifacts, the HTTP `Content-Disposition` response header (RFC 6266) tells
browsers whether to render the payload inside the browsing context (`inline`)
or prompt/save it to disk (`attachment`) under a suggested filename. Misusing
`inline` on untrusted HTML/SVG uploads or interpolating unsanitized filenames
into `Content-Disposition` enables stored XSS, header injection, and path
traversal on naive clients.

## 2. Syntax, Parameters & Internationalization (`C76`)

| Directive / Parameter      | RFC 6266 Semantics                                                                                           | Interoperability & Safety Rule                                                                                           |
| -------------------------- | ------------------------------------------------------------------------------------------------------------ | ------------------------------------------------------------------------------------------------------------------------ |
| **`inline`**               | Default presentation; browser attempts to display the payload in-page                                        | Never use for untrusted user uploads (especially HTML, SVG, XML, PDF) on the primary application origin                  |
| **`attachment`**           | Signals the user agent to save the payload locally rather than rendering it inline                           | Pair with `X-Content-Type-Options: nosniff` and an explicit `Content-Type`                                               |
| **`filename="ascii.pdf"`** | ASCII fallback filename parameter (quoted string)                                                            | Strip quotes, CR/LF control characters, and directory separators (`/`, `\`) before formatting                            |
| **`filename*=utf-8''...`** | RFC 5987 extended parameter for percent-encoded UTF-8 filenames (e.g., `filename*=utf-8''%e2%82%ac%20rates`) | Modern browsers prefer `filename*` over `filename`; emit both (`filename` first, `filename*` second) for legacy fallback |

Example RFC 6266 header:

```http
Content-Disposition: attachment; filename="EURO rates"; filename*=utf-8''%e2%82%ac%20rates
```

Primary references:

- IETF RFC 6266 -- Use of the Content-Disposition Header Field in the Hypertext Transfer Protocol (HTTP): https://www.rfc-editor.org/info/rfc6266/

## 3. Security & Parsing Pitfalls (`C77`)

- **Reflecting Unsanitized User Filenames**: Interpolating raw upload names
  containing `"` or `;` or CR/LF breaks header framing or injects extra
  parameters; RFC 6266 Section 4.3 explicitly warns recipients and servers not
  to trust raw filename values containing path components (`../`, `/`, `\`).
- **Missing ASCII Fallback When Sending `filename*`**: Older HTTP clients and
  CLI downloaders that do not implement RFC 5987 ignore `filename*`; emitting
  a sanitized ASCII `filename="..."` alongside `filename*=utf-8''...` ensures
  consistent behavior everywhere.
- **Assuming `Content-Disposition: attachment` Alone Prevents All XSS**: If a
  file is loaded via `<script src="...">` or `<iframe src="...">`, `attachment`
  alone does not replace `X-Content-Type-Options: nosniff` or dedicated
  sandbox/download origins.

## 4. Safe Download Guidelines for ID (`C78`)

1. **Default Every Untrusted Download Endpoint to `Content-Disposition:
attachment` + `X-Content-Type-Options: nosniff`**: Never serve user-supplied
   HTML or SVG `inline` on an authenticated origin.
2. **Sanitize Filenames Strictly Before Emitting Headers**: Reject or strip
   control bytes (`0x00`--`0x1F`, `0x7F`), quotes, semicolons, and path
   separators, and emit both ASCII `filename` and RFC 5987 `filename*` when
   non-ASCII characters appear.
3. **Never Trust Inbound `Content-Disposition` Filenames on Disk**: When
   downloading remote files in services or CLIs, extract only a validated
   basename and write into a dedicated staging directory.
   | Directive / Parameter | RFC 6266 Semantics | Interoperability & Safety Rule |
   | --- | --- | --- |
   | **`inline`** | Default presentation; browser attempts to display the payload in-page | Never use for untrusted user uploads (especially HTML, SVG, XML, PDF) on the primary application origin |
   | **`attachment`** | Signals the user agent to save the payload locally rather than rendering it inline | Pair with `X-Content-Type-Options: nosniff` and an explicit `Content-Type` |
   | **`filename="ascii.pdf"`** | ASCII fallback filename parameter (quoted string) | Strip quotes, CR/LF control characters, and directory separators (`/`, `\`) before formatting |
   attachment`+`X-Content-Type-Options: nosniff`**: Never serve user-supplied
