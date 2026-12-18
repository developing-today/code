# HTTP media boundaries in ID Web

This is the HTTP route slice of [#27646](https://github.com/developing-today/code/issues/27646). The routes do not use one shared MIME or filename policy.

| Surface | What it uses |
| --- | --- |
| Image upload | The multipart field supplies a declared type and optional name. The route checks its image allowlist, normalizes the supplied name, enforces the 10 MiB file limit separately from multipart overhead, and checks that the bytes match the declared image type. Those checks do not promise a complete image decode. |
| Editor export | `POST /api/download` accepts an editor document. `raw` converts the current buffer to the named file format and selects a response type from the name. `json` serializes the editor document as JSON and uses a `.pm.json` suffix. Both currently build an attachment with a percent-encoded quoted `filename` parameter, not a separate `filename*` parameter. |
| Original bytes | The editor handler's own documentation directs original-blob reads to `GET /blob/{hash}`. It is not a request to convert a current editor buffer. |

Source: [route tests and registration](../../../pkgs/id/crates/id-web/src/routes.rs) and [upload/export handlers](../../../pkgs/id/crates/id-web/src/routes/file_handlers.rs).

Keep byte correctness and filename compatibility separate. The editor browser byte witness in [#27568](https://github.com/developing-today/code/pull/27568) covers the saved blob, current native download, and editor JSON; it does not establish how generic HTTP clients display non-ASCII attachment names. Before changing that header, test an ordinary ASCII name and a non-ASCII name through each affected HTTP export format and check that the body is unchanged. Neither multipart upload evidence nor editor export evidence establishes a policy for `data:` URLs in other renderers or importers.
