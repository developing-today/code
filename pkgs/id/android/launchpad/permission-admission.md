# Private Android permission admission

The trusted native reader verifies the admission and its active binding.
Wait for the exact packaged player page to read its module completely
and for the trusted top-level receiver to be listening. On the UI thread,
call `PlayerActivity.admitPermissions(new PermissionAdmission.Request(
app, publisher, buildSha256, slug, nonce, owner))` from the private host.

Use the signed app identity for `app`, even when the local player slug
differs. The reader supplies a fresh 64-character lowercase hex nonce.
Keep it out of URLs, intents, logs and guest messages. The only transfer
is one private port to `https://appassets.androidplatform.net` with the
string `id.permissions/v1/` followed by that nonce.

`Owner.current(request)` checks the exact live binding. Implement
`Owner.onWithdrawal(request, cancel)` to deliver immediate cancellation
and return an unsubscribe action. Close the returned session on reader
teardown. Cancellation takes effect before UI cleanup. A new session
requires fresh admission after pause, navigation or withdrawal.

A valid request that expires in transit receives a denial for its own ID.
Other requests can still use that admission. A shared sheet closes at its
earliest deadline. Late callbacks cannot decide a replacement sheet.
The numeric keyboard leaves pasted limits available for validation.
Correct incomplete limits before approval, or deny without editing them.

Ordinary offline loads do not open a channel. The player hashes the actual
Wasm response as the WebView consumes it. A missing, partial, mismatched
or ambiguous response cannot authorize a dialog. This code adds no public
bridge, guest permission, wallet signer or automatic activation.
