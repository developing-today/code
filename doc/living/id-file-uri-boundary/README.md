# File locators are not ID addresses

Decision for the local-import portion of
[#27645](https://github.com/developing-today/code/issues/27645)
and the [RFC 8089 supplement](../../20261218015201_research_supplement-rfc8089-file-uri-scheme/README.md).
The V1 and V2 ID parsers interpret the `id://` namespace, not paths on a
local host. Leave `file:` interpretation out of both parsers. An ID address
is not filesystem permission even when an authorized local adapter later
finds corresponding data.

The `id-import-local` manifest builder receives bytes and a relative name
from an already-selected caller. It normalizes relative path strings,
rejects actual absolute paths and parent components, computes metadata,
and does not open a file or resolve any URI. It is **not** a URI validator:
a colon-containing string may be treated as literal path metadata, not
interpreted as a file URI or accepted as authority to open one.

If a user-facing importer later needs native file locators, use a separate
explicit entry point for a caller-approved local root. Decide local authority,
platform path semantics and access policy there; do not teach an ID resolver
or the metadata manifest to open local files. The current test evidence
covers scheme classification and relative-path intake, not a new URI
adapter or host sandbox.
