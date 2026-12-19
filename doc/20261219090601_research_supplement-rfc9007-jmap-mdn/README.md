# Research Supplement: RFC 9007 Handling Message Disposition Notification with JMAP

- **Batch**: `21513-b388` (Track C, cells `C514-C516`)
- **Primary Source**: RFC 9007, "Handling Message Disposition Notification with the JSON Meta Application Protocol (JMAP)," March 2021 (<https://www.rfc-editor.org/info/rfc9007/>)

## 1. Capability and Scope

RFC 9007 extends JMAP for Mail (RFC 8621) with Message Disposition Notification (MDN, RFC 8098) support under the capability URN `urn:ietf:params:jmap:mdn`. Requests invoking `MDN/send` MUST include both `urn:ietf:params:jmap:mdn` and `urn:ietf:params:jmap:mail` in the `using` property because sending an MDN relies on `Identity` objects and an implicit `Email/set` update.

## 2. Core Methods

### `MDN/send`

- **Arguments**: `accountId`, `identityId` (defines sender and default `finalRecipient`), `send` (map of client creation ID to `MDN` object), and `onSuccessUpdateEmail` (map of creation ID to `PatchObject` applied to the referenced `Email` upon send).
- **Idempotency Guard (`$mdnsent`)**: Clients MUST NOT call `MDN/send` for an email that already has the `$mdnsent` keyword. Servers MUST reject any `MDN/send` call whose `onSuccessUpdateEmail` does not set `$mdnsent`, and return the new `SetError` type `mdnAlreadySent` if `$mdnsent` is already set.
- **Server-Generated Fields**: The server generates `originalRecipient` and `originalMessageId` per RFC 8098, and typically derives `finalRecipient` from `identityId` unless a client-supplied value is explicitly permitted.
- **Error Semantics**: Reuses `notFound` (missing `forEmailId` or missing valid `Disposition-Notification-To`), `forbidden`, `forbiddenFrom`, `overQuota`, `tooLarge`, `rateLimit`, and `invalidProperties`, plus `mdnAlreadySent`.

### `MDN/parse`

- Parses existing MDN message blobs into structured `MDN` objects, returning `parsed`, `notFound`, and `notParsable` outcomes.

## 3. Relevance to `developing-today/code`

The `onSuccessUpdateEmail` atomic side-effect coupling and mandatory `$mdnsent` idempotency guard illustrate a clean JSON-RPC pattern for preventing duplicate user-visible notifications across flaky clients.

## 4. Verification Notes

This supplement is documentation-only (`compiled_by_producer: false`). Landing verification should confirm clean `git am --3way` application, ASCII hygiene, and that the RFC 9007 URL resolves.
