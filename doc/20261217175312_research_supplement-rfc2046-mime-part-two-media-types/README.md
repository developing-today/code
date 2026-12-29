# RFC 2046: MIME Part Two -- Media Types

- **Track / Cells**: Track C (`C409`, `C410`, `C411`)
- **Batch**: `21513-b309`
- **Issue Refs**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**: https://www.rfc-editor.org/info/rfc2046/

## Specification Metadata

- **Published**: November 1996 (N. Freed, N. Borenstein), Standards Track
- **Role in MIME Series**: Defines the initial top-level media type taxonomy and the `multipart` encapsulation grammar built on top of RFC 2045's entity header framework.

## Initial Seven Top-Level Media Types (Sections 3-5)

RFC 2046 partitions media types into **five discrete types** (opaque to MIME processors) and **two composite types** (structured by MIME):

- **Discrete types**:
  1. `text`: Human-readable textual data (`text/plain; charset=us-ascii` default). In MIME `text`, every line break MUST be canonical `CRLF`, and bare `CR` or `LF` outside `CRLF` is forbidden. Unrecognized `text` subtypes with an unrecognized charset should fall back to `application/octet-stream`.
  2. `image`: Visual image formats (e.g., `image/jpeg`).
  3. `audio`: Audio payloads (initial subtype `audio/basic`).
  4. `video`: Moving image streams.
  5. `application`: Structured or arbitrary binary payloads; `application/octet-stream` represents arbitrary binary data with optional informational `TYPE` parameter.
- **Composite types**: 6. `message`: Encapsulated messages (e.g., `message/rfc822`). 7. `multipart`: Multiple independent or related body parts separated by boundary delimiters.

## Multipart Boundary Syntax and Subtypes (Section 5.1)

Every `multipart/*` `Content-Type` header **requires** a `boundary` parameter:

- **Delimiter lines**: Each body part begins with `--<boundary>` on its own line; the multipart body closes with `--<boundary>--` (trailing double-dash required).
- **Preceding `CRLF` ownership (Section 5.1.1)**: The `CRLF` immediately preceding `--<boundary>` belongs to the boundary delimiter itself, not the preceding body part. A body part that logically ends with a line break must therefore have two `CRLF` sequences before the next boundary line.
- **Preamble and epilogue**: Text before the first `--<boundary>` (preamble) and after the closing `--<boundary>--` (epilogue) is ignored by MIME-aware clients.
- **Nesting rule**: Nested multipart entities MUST use distinct boundary strings at every level and boundaries MUST NOT appear inside any encapsulated body part.

### Core RFC 2046 Multipart Subtypes

| Subtype                 | Semantics                                                                                       | Typical Usage                        |
| ----------------------- | ----------------------------------------------------------------------------------------------- | ------------------------------------ |
| `multipart/mixed`       | Independent parts presented sequentially                                                        | Email body plus file attachments     |
| `multipart/alternative` | Equivalent representations ordered from simplest to richest; client displays best-supported one | `text/plain` paired with `text/html` |
| `multipart/digest`      | Bundle of messages (default part type changes to `message/rfc822`)                              | Mailing list digests                 |
| `multipart/parallel`    | Parts intended to be displayed simultaneously where hardware permits                            | Synchronized media                   |

- **Composite types**: 6. `message`: Encapsulated messages (e.g., `message/rfc822`). 7. `multipart`: Multiple independent or related body parts separated by boundary delimiters.
  | Subtype | Semantics | Typical Usage |
  | --- | --- | --- |
  | `multipart/mixed` | Independent parts presented sequentially | Email body plus file attachments |
  | `multipart/digest` | Bundle of messages (default part type changes to `message/rfc822`) | Mailing list digests |
  | `multipart/parallel` | Parts intended to be displayed simultaneously where hardware permits | Synchronized media |
