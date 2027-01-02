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

## Implemented bounds & source references

Verified against the Android Launchpad sources:

- **Control port & ticket validation ([`PermissionReader.java`](src/main/java/today/developing/id/launchpad/PermissionReader.java), [`PlayerActivity.java`](src/main/java/today/developing/id/launchpad/PlayerActivity.java)):** `PermissionReader.receive` enforces a `1024`-character packet cap, retires the port and session on `"cancel"` or any second packet, and requires an exact 5-key JSON object (`app`, `publisher`, `buildSha256`, `slug`, `nonce`) matching the native owner binding.
- **Admission request format ([`PermissionAdmission.java`](src/main/java/today/developing/id/launchpad/PermissionAdmission.java)):** `PermissionAdmission.Request` validates `app` (`[A-Za-z0-9._-]{1,128}` or `content/raw-blake3-256.<64-hex>`), `publisher` (`[A-Za-z0-9._-]{1,128}`), `build` (64-hex SHA-256 digest), `slug` (valid offline asset ID), and `nonce` (`[a-f0-9]{64}`), deriving the handoff protocol string `id.permissions/v1/<nonce>`.
- **Sheet wire limits ([`PermissionSheet.java`](src/main/java/today/developing/id/launchpad/PermissionSheet.java)):** `PROTOCOL = "id.permissions/v1"`, `MAX_WIRE = 262144` bytes (256 KiB), `1`–`32` asks per `requests` array, at most `256` rows per section, unsigned 128-bit canonical decimal currency amounts (`bitLength() <= 128`), `expires <= 8640000000000000` ms, and `rateLimit <= 9007199254740991`.
- **Dialog actions ([`PermissionDialog.java`](src/main/java/today/developing/id/launchpad/PermissionDialog.java)):** Offers five discrete actions (`deny`, `never`, `once`, `session`, `standing`) over a `WebMessagePort` pair scoped to `https://appassets.androidplatform.net`.

## Nightly Android verification

Unit tests (`PermissionAdmission*Test`, `PermissionReaderTest`, `PermissionSheet*Test`) run nightly via [`.github/workflows/id-launchpad-android-tests.yml`](../../../../.github/workflows/id-launchpad-android-tests.yml) (daily at `07:29 UTC` / `cron: "29 7 * * *"` and manual `workflow_dispatch`, `30 min` timeout, no `pull_request` trigger per [`.github/ci-policy.md`](../../../../.github/ci-policy.md)), indexed under Surface 4 of [`doc/fleet-schedule-registry.md`](../../../../doc/fleet-schedule-registry.md).

## Host ABI & Platform Contract

Android Launchpad permission sheets mediate capability grants for guest apps whose `roc_wants` declarations execute against the three living Roc host ABI contracts:

- **Plaza ABI v1 (`roc-world`):** 16 `plaza_*` exports + linear `memory` (`plaza_abi_version() -> 1`, paired profile getters `plaza_compiler_dialect_version() -> 1` for `roc-v1` and `plaza_state_codec_version() -> 1` for `utf8-text-v1`) and 8 `roc_*` guest callbacks (`roc_init`, `roc_update`, `roc_view`, `roc_layout`, `roc_records`, `roc_wants`, `roc_snapshot`, `roc_restore`), verified in [`ABI.md`](../../examples/roc-world/ABI.md), [`host.zig`](../../examples/roc-world/host/src/host.zig), and [`sandbox.rs`](../../crates/id-worlds/src/sandbox.rs).
- **Web Wasm ABI v1 (`roc-web-wasm`):** 14 `web_*` exports + linear `memory` (`web_abi_version() -> 1`) and the same 8 `roc_*` guest callbacks, verified in [`ABI.md`](../../examples/roc-web-wasm/ABI.md) and [`host.zig`](../../examples/roc-web-wasm/host/src/host.zig).
- **Native stdio (`roc-stdio`):** 3-callback native `x64musl` and `arm64musl` platform (`roc_init`, `roc_update`, `roc_view`) in [`platform.roc`](../../examples/roc-stdio/platform.roc), omitting `layout`, `records`, `wants`, `snapshot`, and `restore`.
- **Capability governance:** Runtime capability negotiation (`roc_wants`) is governed by [`WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md) and [`ABI.md#capability-protocol`](../../examples/roc-world/ABI.md#capability-protocol).
