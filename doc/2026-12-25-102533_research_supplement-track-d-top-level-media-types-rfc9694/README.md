# Research Supplement: Track D (Cells D892-D894) - Guidelines for Top-Level Media Types (RFC 9694)

- Batch: `21513-b674` (`offset-producer-seat`)
- Issue references: Refs #21513, Refs #18437, Refs #20785
- Primary source: [RFC 9694: Guidelines for the Definition of New Top-Level Media Types](https://www.rfc-editor.org/info/rfc9694/) (March 2025, Best Current Practice / BCP 13, updates RFC 6838, MEDIAMAN WG, M.J. Duerst)
- Producer status: producer-complete (`compiled_by_producer: false`); awaiting landing verification

## 1. Cell D892 - Registration Criteria and IANA Registry Initialization

RFC 9694 (BCP 13) updates RFC 6838 Section 4.2.7 by establishing explicit criteria for defining new top-level media types (the token to the left of `/` in a media type) and initializing IANA's formal "Top-Level Media Types" registry.

Mandatory criteria (Sections 2.1 and 4.1):

- Standards Action required: every new top-level media type MUST be defined in a Standards Track RFC (RFC 8126 Section 4.9), with an IANA Considerations section requesting addition to the Top-Level Media Types registry.
- Clear inclusion/exclusion boundaries: the defining RFC MUST clearly state what does and does not belong under the new top-level type so expert reviewers can evaluate future subtype registrations.
- Security considerations: the RFC MUST clearly document security considerations applying to all or a significant subset of subtypes (noting also in Section 1.1 that a media type may be attacker-controlled).
- Minimum subtype requirement: at least one subtype MUST be described (except demonstration-only types like `example/example`), and in practice multiple related subtypes with expected future growth should justify a new top-level type rather than placing formats under `application/*`.
- Initial registry state (Section 4.2, Table 1): `application`, `audio`, `example`, `font` (RFC 8081), `haptics` (RFC 9695), `image`, `message`, `model` (RFC 2077), `multipart`, `text` (CRLF newline requirement), and `video`.

## 2. Cell D893 - Negative Criteria and Non-Standard Local Patterns

RFC 9694 Section 2.3 and Section 3 codify explicit anti-patterns that MUST NOT be used to justify a new top-level media type:

- No pointer into another registry: a top-level type must not wrap another identifier space (such as `oid/nnnnn`) to create duplicate registrations.
- No protocol-element or type-system mapping: a top-level type MUST NOT be defined to map file extensions, URI schemes, RDF/ontologies, or programming-language type systems onto media types. When such metadata is needed, use a single registered type/subtype with an explicit parameter (for example, `application/octet-string; filename=foo.dcat` or `application/scheme-handler; scheme=http` instead of Linux's local `x-scheme-handler/http`).
- No aliases and no `X-` prefix: new top-level types SHOULD NOT alias widely used existing types, and `X-` prefixed top-level types cannot be registered and SHOULD NOT be used (aligned with RFC 6648).
- Local-only conventions vs. interchange: system-specific desktop pseudo-types such as `inode/directory` or `x-scheme-handler/*` are strictly local and must be replaced with properly registered `application/*` or `multipart/*` types if standardized or exchanged.

## 3. Cell D894 - Mapping to `developing-today/code` (`pkgs/id`)

For `pkgs/id` content typing, blob dispatch, and URI/media-type registries (Refs #21513, #18437):

- Subtype-first extensibility: `pkgs/id` document, world, and artifact payloads should register structured subtypes under `application/*` (or existing top-level types like `text/*`, `image/*`, `model/*`) with explicit parameters rather than inventing custom unregistered top-level prefixes or `x-*` types.
- Parameterized metadata instead of pseudo-types: following RFC 9694 Section 2.3, local filesystem/URI dispatch hints (directory listings, `id:` scheme handlers, extension mappings) should be represented via parameters on registered types rather than non-standard top-level tokens like `inode/*` or `x-scheme-handler/*`.
- Untrusted media-type dispatch discipline: Section 1.1's warning that media types can be attacker-controlled reinforces `pkgs/id`'s admission-gate rule to validate canonical content structure rather than trusting declared top-level types for execution or rendering dispatch.
- Registry hygiene: keeping an explicit inclusion/exclusion rubric and security profile for any custom `pkgs/id` subtype family mirrors BCP 13's governance model and avoids duplicate alias proliferation.

## 4. Verification Notes

This is a docs-only research supplement (`compiled_by_producer: false`). Landing verification should confirm clean patch replay on `main`, Markdown formatting, strict ASCII encoding, and source URL resolution for [RFC 9694](https://www.rfc-editor.org/info/rfc9694/).
