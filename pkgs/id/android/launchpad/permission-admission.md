# Private Android permission admission

The trusted native reader verifies the admission and its active binding.
For the paired host, provide one dedicated private control channel.
Give the top-level host its end as `display.admissionPort`. On the UI
thread call `PlayerActivity.bindPermissionReader(port, app, publisher,
buildSha256, slug, owner)` with the native end after the exact packaged
player page loads. Use the independently verified release for all four
identity fields. The owner checks the exact live binding at handoff and
for the lifetime of the dialog. Close the returned reader on the UI
thread on teardown, including when the app has made no requests.

The first eligible ask sends one ticket. The native receiver matches
all four fields and passes the fresh nonce to `admitPermissions`.
An invalid ticket, second packet, cancellation, navigation or pause
retires that control port. The dialog uses a separate private port.
Hosts with their own authenticated ticket transport can still call
`PlayerActivity.admitPermissions(new PermissionAdmission.Request(
app, publisher, buildSha256, slug, nonce, owner))` directly instead.

Use the signed app identity for `app`, even when the local player slug
differs. The reader supplies a fresh 64-character lowercase hex nonce.
Keep it out of URLs, intents, logs and guest messages. The dialog handoff
transfers one private port to `https://appassets.androidplatform.net` with the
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
