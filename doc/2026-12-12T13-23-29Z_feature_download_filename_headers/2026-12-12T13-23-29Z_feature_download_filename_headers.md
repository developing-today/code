# ID Web editor download filename headers — first slice

- Issue: [#23716](https://github.com/developing-today/code/issues/23716)
- Lane: `oc-code-05`
- Status: initial implementation plan

## Request and intent

The issue asks every file-download surface to set safe attachment headers, sanitize untrusted filenames, preserve non-ASCII names with RFC 5987 `filename*`, and test each surface. This record scopes the first independently verifiable slice to the two editor-download variants served by `POST /api/download` (`raw` and `json`) in `pkgs/id/crates/id-web`.

## Design

Build the `Content-Disposition` value from a sanitized basename, not by URL-encoding the original name into a quoted `filename` parameter. Remove path components using either slash convention, strip controls and quote characters, and provide a non-empty ASCII fallback. Preserve the sanitized UTF-8 basename in `filename*` using RFC 5987 percent encoding when non-ASCII characters remain. Both response variants remain `attachment` downloads and add `X-Content-Type-Options: nosniff`; their existing content types and bodies do not change.

The response is assembled through one helper so the raw and JSON variants cannot drift. This slice does not claim coverage for stored-blob, app-bundle, PM-stack, or other download endpoints; those remain follow-up scope under #23716.

## Verification

The oracle is the HTTP response produced by the actual `download_handler`: for raw and JSON names containing controls, quotes, both path separator forms, and non-ASCII text, assert `attachment`, an ASCII-only safe `filename`, the correctly encoded UTF-8 `filename*` when applicable, and `nosniff`. For ordinary ASCII names, assert the existing basename/extension is retained. Run the focused `id-web` test remotely through Fleet.

## Decisions

- Keep this slice inside ID Web rather than introducing a cross-package shared dependency; the remaining surfaces will be audited independently.
- Use a sanitized basename for both header parameters, so a path supplied as a display name cannot reappear in either parameter.
- Treat an empty sanitized basename as the stable fallback `download`.
