# Research Supplement: RFC 7578 `multipart/form-data`

- **Batch**: `21513-b219` (`code-producer-seat`)
- **Track / Tasks**: Track C (`C289`, `C290`, `C291`)
- **References**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Sources**:
  - IETF RFC 7578, _Returning Values from Forms: multipart/form-data_, L. Masinter, Standards Track, July 2015 (obsoletes RFC 2388): https://www.rfc-editor.org/rfc/rfc7578

## 1. Part Structure and Allowed MIME Headers (C289)

RFC 7578 standardizes `multipart/form-data` (obsoleting RFC 2388) as a MIME multipart stream delimited by the `boundary` parameter. Each part represents a single form field value or uploaded file and has strict header rules:

| Header Field                 | Status in RFC 7578           | Notes                                                                                                     |
| :--------------------------- | :--------------------------- | :-------------------------------------------------------------------------------------------------------- |
| `Content-Disposition`        | Required per part            | Uses disposition type `form-data` with `name` (and optional `filename` for file uploads).                 |
| `Content-Type`               | Optional per part            | Defaults to `text/plain`; file uploads SHOULD carry an accurate media type or `application/octet-stream`. |
| `Content-Transfer-Encoding`  | **Deprecated** (Section 4.7) | Retained only in limited legacy circumstances; modern HTTP senders should not emit it.                    |
| Any other `Content-*` header | **Forbidden** (Section 4.8)  | MUST NOT be included and MUST be ignored by receivers.                                                    |

## 2. Multiple Files, Deprecation of `multipart/mixed`, and Ordering (C290)

- **No nested `multipart/mixed`**: RFC 2388 previously suggested transmitting multiple files for a single form field inside a nested `multipart/mixed` part. RFC 7578 Section 4.3 explicitly **deprecates** this practice; instead, each uploaded file is sent as its own top-level part sharing the same `name` parameter.
- **Order preservation and non-coalescing**: Section 5.2 specifies that form processors SHOULD transmit fields in their defined form order, intermediaries MUST NOT reorder parts, and parts sharing identical field names MUST NOT be coalesced.

## 3. Character Sets and Non-ASCII Field Names (C291)

- **Default charset and `_charset_`**: `text/plain` parts may carry a `charset` parameter, or a form may include a special `_charset_` field indicating the default character encoding for text parts lacking an explicit charset.
- **Non-ASCII field names**: Field names should stay ASCII where possible since they are internal identifiers rather than user-facing labels. When non-ASCII field names are unavoidable, Section 5.1 recommends UTF-8 uniformly rather than legacy RFC 2047 `encoded-word` (`=?charset?encoding?text?=`) sequences, although parsers may still encounter legacy RFC 2047 generators.

## 4. Implementation Checklist for Spec-Gen Tooling

- Emit one top-level part per uploaded file (even when sharing a `name`), never nested `multipart/mixed`.
- Omit `Content-Transfer-Encoding` and strip/ignore any part headers other than `Content-Disposition` and `Content-Type`.
- Preserve exact part ordering and represent duplicate field names as ordered sequences rather than overwriting map keys.
