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

---

## 2026-12-12T13-57-15Z Update: implementation and verification state

The ID Web implementation is pushed on `oc-code-05/23716-download-security-impl` at `cc50d1f27b17`. Both editor download variants now use a directory-free sanitized name, an ASCII fallback, RFC 5987 attr-char percent encoding for UTF-8 names, and `X-Content-Type-Options: nosniff`. The handler tests cover raw/JSON responses, control characters, quotes, slash and backslash paths, Unicode, empty fallback, and a 128-case generated invariant.

Verification is pending: the failing-first Fleet handle `fp_05821e1246a0c1fed46161a04158ff31` remains queued without a run ID on its frozen test-only branch at `2a05c7e9788a`. No test result is claimed, and no green follow-up has been dispatched.

---

## 2026-12-12T14-13-31Z Update: review coverage and base synchronization

An independent read-only review noted that the documented ASCII retention oracle needed an explicit handler assertion. The raw-mode handler test now also covers a Windows-style path with an ordinary ASCII basename and extension. The implementation branch merged current `origin/main` at `19ea5fa5bc78` to resolve a documentation-index conflict, retaining both this record's index entry and the concurrent namespace-delegation record. PR #24029 is mergeable and remains draft at head `862e53a564d2`; its focused red-test handle is still queued, so verification remains pending.
