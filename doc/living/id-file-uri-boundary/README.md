# File locators are not ID addresses

Decision for the local-import portion of
[#27645](https://github.com/developing-today/code/issues/27645)
and the [RFC 8089 supplement](../../20261218015201_research_supplement-rfc8089-file-uri-scheme/README.md).
The V1 (`IdUriV1::parse` in `pkgs/id/crates/id-core/src/id_uri_parse.rs`)
and V2 (`IdUriV2::parse` in `pkgs/id/crates/id-core/src/id_uri_v2.rs`) ID
parsers interpret only the `id://` namespace, not paths on a local host.
Both reject `file:` and other non-`id://` schemes
(`UriParseError::InvalidSchemeOrMissingAuthority` in V1,
`IdUriV2Error::InvalidScheme` in V2). Leave `file:` interpretation out of
both parsers. An ID address is not filesystem permission even when an
authorized local adapter later finds corresponding data.

The `id-import-local` manifest builder (`local_intake_manifest` and
`normalize_relative_path` in `pkgs/id/crates/id-import-local/src/lib.rs`)
receives `&[LocalTextCompanion]` (`relative_path` and `bytes`) from an
already-selected caller. It converts `\` to `/`, rejects leading `/`
absolute paths, single-letter ASCII Windows drive prefixes (`[A-Za-z]:`),
`..` parent segments, and empty/dot-only paths with
`ManifestError::InvalidPath` (and duplicate normalized paths with
`ManifestError::DuplicatePath`), computes `ManifestEntry` metadata
(`byte_length`, `blake3_digest`, and exact-byte `duplicate_group`), and
does not open a file or resolve any URI. It is **not** a URI validator:
aside from rejecting single-letter ASCII drive prefixes like `C:...`, a
multi-letter colon-containing prefix such as `file:...` is treated as
literal relative path metadata, not interpreted as a file URI or accepted
as authority to open one.

If a user-facing importer later needs native file locators, use a separate
explicit entry point for a caller-approved local root. Decide local authority,
platform path semantics and access policy there; do not teach an ID resolver
or the metadata manifest to open local files. The current test evidence
covers scheme classification and relative-path intake, not a new URI
adapter or host sandbox.
