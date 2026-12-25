# RFC 2387: The MIME Multipart/Related Content-Type (type, start, start-info)

- **Track / Cells**: Track C (`C421`-`C423`)
- **Batch**: `21513-b318` (`code-producer-seat`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Primary Source**: <https://www.rfc-editor.org/info/rfc2387/>
- **Companion Reference**: <https://datatracker.ietf.org/doc/draft-ietf-mhtml-rel-v2/00/>

## 1. Compound Object Model

RFC 2387 (E. Levinson, August 1998; obsoleting RFC 2112) defines the `multipart/related` MIME media type for packaging aggregate compound objects whose constituent body parts reference one another (such as MHTML documents with embedded images or SOAP-with-Attachments envelopes):

- **Root entity**: Every `multipart/related` aggregate designates a single **root** body part that the receiving application processes first; sibling parts are resolved on demand (commonly via `cid:` URLs matching each part's `Content-ID` header).
- **Recursive composition**: A `multipart/related` entity may contain nested `multipart/*` entities (including nested `multipart/related` objects), requiring user agents to preserve part-scope resolution rules.

## 2. Parameters: `type`, `start`, and `start-info`

1. **`type` (required)**: Specifies the MIME media type (type/subtype) of the compound object's root body part (quoted because `/` is a MIME `tspecial`, e.g., `type="text/html"`). This lets a MIME user agent dispatch to the right handler without scanning ahead to the root part. If the `type` parameter disagrees with the root body part's actual `Content-Type`, user-agent behavior is undefined.
2. **`start` (optional)**: Carries the `Content-ID` (`msg-id`, quoted because `<`, `>`, and `@` are `tspecials`) identifying the root body part. When `start` is omitted, the **first** body part in the `multipart/related` entity is the root.
3. **`start-info` (optional)**: Supplies additional application-specific metadata (either a literal string or a `Content-ID` pointing to another MIME entity) to assist the root handler.

## 3. Interaction with `Content-Disposition` and `cid:` References

- **Content-Disposition**: Individual body parts inside `multipart/related` may carry RFC 2183 `Content-Disposition` headers (`inline` or `attachment`) to guide presentation when parts are displayed or saved independently.
- **RFC 2111 `cid:` alignment**: RFC 2387 updated RFC 2112 examples so `cid:` URLs omit angle brackets (`<` and `>`) per RFC 2111 while `Content-ID` headers and `start` parameter values retain angle-bracketed `msg-id` syntax.

## 4. Relevance to Spec-Gen and Compound MIME Parsers

Compound-object MIME parsers and MHTML/SOAP validators should explicitly test:

- Mandatory `type` parameter presence and consistency check against the resolved root part's `Content-Type`.
- Defaulting the root to body part 0 when `start` is omitted vs. locating the matching `Content-ID` when `start` is supplied.
- Proper quoting/unescaping of `tspecials` (`/`, `<`, `>`, `@`) and angle-bracket stripping when matching `cid:` URLs to `Content-ID` headers.
