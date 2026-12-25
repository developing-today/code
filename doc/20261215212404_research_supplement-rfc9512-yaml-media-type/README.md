# RFC 9512: YAML Media Type (`application/yaml` and `+yaml`)

- **Batch**: `21513-b223` (`code-producer-seat`, Track C `C295`-`C297`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Primary Sources**:
  - IETF RFC 9512 (February 2024), _YAML Media Type_ (`https://www.rfc-editor.org/info/rfc9512/`)
  - IANA Structured Syntax Suffix Registry (`https://www.iana.org/assignments/media-type-structured-suffix`)

## 1. Registration Overview

Prior to RFC 9512, YAML documents circulated over HTTP and APIs under ad-hoc, unregistered media types (`text/yaml`, `text/x-yaml`, `application/x-yaml`). RFC 9512 formally registers:

- **`application/yaml`** in the IANA Media Types registry (replacing ad-hoc unregistered names for new protocols and HTTP APIs).
- **`+yaml`** in the IANA Structured Syntax Suffixes registry (for domain-specific YAML formats such as OpenAPI or Kubernetes-style manifests).

## 2. Encoding, Parameters, and Transport

- **Character encoding**: `application/yaml` and `+yaml` payloads MUST be encoded in **UTF-8** for interoperability (requiring 8-bit transport when sent over MIME/HTTP).
- **No `charset` parameter**: No required or optional parameters are defined for `application/yaml`. Senders should not attach a `charset` parameter, and receivers should treat UTF-8 as canonical rather than relying on parameter negotiation.
- **JSON compatibility**: YAML 1.2 is a strict superset of JSON; however, applications that require strict JSON-compatible data models should restrict YAML features (such as non-string mapping keys, custom tags, or multiple documents in a single stream) to preserve round-trip interoperability.

## 3. Fragment Identifier Rules

RFC 9512 draws an explicit distinction between `application/yaml` and the `+yaml` structured syntax suffix:

- **`application/yaml`**: Defines fragment identifier behavior in RFC 9512 (targeting document nodes when applicable).
- **`+yaml` suffix**: Explicitly defines **no** generic fragment identification syntax; each specific `application/<subtype>+yaml` registration must define its own fragment semantics if needed.

## 4. Security and Parser Hardening

When consuming untrusted `application/yaml` over HTTP or webhooks:

1. **Disable arbitrary object instantiation**: Always use safe-loading modes (YAML Core/JSON schema) that reject language-specific constructor tags.
2. **Bound alias expansion**: Guard against "billion laughs" exponential entity expansion via YAML anchors (`&`) and aliases (`*`) by capping alias depth, total node count, and maximum nesting depth.
3. **Handle multi-document streams explicitly**: Reject or explicitly iterate `---`-delimited multi-document streams when an endpoint expects a single configuration object.
  - IETF RFC 9512 (February 2024), *YAML Media Type* (`https://www.rfc-editor.org/info/rfc9512/`)
