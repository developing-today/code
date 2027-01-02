# Add a client capability provider

A client provider is a capability whose effect runs in the shell connected to
the world. The guest ABI is a separate boundary: a guest asks for a capability
through its `wants` document, while the shell speaks the shell contract to the
host. The guest does not load or call a shell plugin directly.

For a client provider to run, the host must know the provider's static manifest,
the world's ceiling and grant must allow it, the requesting participant must
have the required scope, the originating shell session must have offered it,
and that shell must have a local grant and executor. These checks are
independent. A registry entry or conformance result does not grant access to a
world or device.

## Current Rust seams

| Surface                                      | Current interface                                                                                                                                                                                    | Status                                                                                                                                                                                                                        |
| -------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Manifest and registry                        | `id_caps::world_caps::{ProviderManifest, ProviderRegistry, PROVIDER_REGISTRY, CLIENT_CATALOG_ENTRIES}`                                                                                               | Public Rust crate surface in this workspace. The production registry is assembled from static host (`PRODUCTION_CATALOG_ENTRIES`) and client (`CLIENT_CATALOG_ENTRIES`: `client.file.read`, `client.notify`) catalog entries. |
| Shell executor                               | `id_native_shell::{ClientProviderExecutor, ProviderAdapter, LocalBounds, FileReadExecutor, NotifyExecutor, LocalAuditEntry, CLIENT_FILE_READ_PROVIDER, CLIENT_NOTIFY_PROVIDER, notify_needs_resync}` | Public Rust crate surface in this workspace. `ClientProviderExecutor` is the shell's local execution seam.                                                                                                                    |
| Host broker                                  | `id-worlds/src/world/provider_broker.rs`                                                                                                                                                             | Crate-internal implementation. It is not an SDK entry point.                                                                                                                                                                  |
| Cross-language SDK or external plugin loader | None                                                                                                                                                                                                 | Not shipped. The static manifest registry does not dynamically load third-party providers.                                                                                                                                    |

These are Rust source interfaces, not a promise of a separately versioned or
cross-language SDK. A shell may register an in-process executor with
`ProviderAdapter`; that does not add a manifest to the host registry. A new
provider needs a manifest in the statically assembled catalog as well as a
client executor.

Client manifests use the `client.` namespace, set `side` to `Client`, and set
`default_ceiling` to `Excluded`. The manifest records the stable name, version,
kind, argument schema, result and argument bounds, required scope, disclosure
class, and default-ceiling policy. The registry is used by the host to validate
and authorize requests. Adding a manifest alone never makes the provider
available to a world.

## Shell-contract exchange

The machine-readable contract is
[`contract/shell-contract.v1.json`](../../contract/shell-contract.v1.json),
with its [current revision documented in the shell overview](../concepts/shells.md). Provider frames are ephemeral session
messages, not journaled events:

1. After joining, the shell may send `provider_offer` with
   `providers: string[]`. The offer replaces that session's previous offer.
   The native shell advertises only providers that have both a local grant for
   that world and a registered executor; with no local grants it sends no
   offer.
2. A guest capability request passes the host registry, ceiling, grant, scope,
   argument and originating-session checks. If allowed, the host sends
   `provider_request` only to that requesting session. The frame carries the
   host-minted hex `nonce`, provider name, object `args`, and `deadline_ms`, the
   reply budget in milliseconds. The nonce is a correlation value, not a
   credential; the pending request is also bound to the session.
3. The shell answers with `provider_reply`: the same `nonce` and either
   `ok: true` plus `result_hex`, or `ok: false` plus a stable `error` code.
   Exactly one well-formed reply from the bound session can complete the
   request. The host returns success as the guest's normal capability result
   with `value: {provider, result_hex}`; provider-specific result bytes are
   that provider's format. `ProviderManifest` has no output-schema field, so
   do not describe the hex payload as a protocol-level typed value. A client
   refusal becomes the guest's normal result event with `ok: false`,
   `error: "cap_denied"` and a sanitized stable `reason` code.

If the offering session disconnects, the host completes its pending requests
with `provider_disconnected`; it does not route them to another client. An
expired request becomes `provider_timeout`. A malformed reply becomes
`malformed_reply`, and a result above the manifest or protocol byte bound is
refused as `result_too_large`. Replies from a different session and unknown or
replayed nonces are ignored; a replay cannot complete the request twice.
World-side ceiling and grant refusals happen before a request frame reaches
the shell. Locally, an absent grant, revoked grant, unavailable executor,
expired deadline, exhausted rate or in-flight bound, and provider-specific
validation each fail closed with stable refusal codes. Revocation takes effect
for the next request.

The host broker is deliberately not an extension API. Do not call or expose
its internal types from an application. Two client providers are shipped in
`id_caps::world_caps::client` and `id_native_shell::providers`:

- **`client.file.read`** (`CLIENT_FILE_READ_MANIFEST`, 32 KiB response cap
  `MAX_CLIENT_FILE_READ_BYTES`): `ProviderAdapter::grant_file_read` makes the
  local grant explicit, binds it to a user-selected root via
  `FileReadExecutor`, applies `LocalBounds`, and requires acknowledgment that
  returned file bytes become durable world data. Do not bypass that disclosure
  with a raw executor registration for real file access.
- **`client.notify`** (`CLIENT_NOTIFY_MANIFEST`, optional `head`
  `UnsignedInteger` argument, 1,024-byte response cap
  `MAX_CLIENT_NOTIFY_RESPONSE_BYTES`): `ProviderAdapter::grant_notify` registers
  `NotifyExecutor` for re-sync hints carrying no world text or content; shells
  use `notify_needs_resync(local_head, hint_head)` to decide whether to re-sync.

## Walk through the local fixture

The focused integration fixture uses a temporary file tree and starts an
in-process world host and shell session. It needs no hosted account, live key,
or hardware action. From `pkgs/id`, enter the development shell and run:

```sh
nix develop --command cargo test -p id-native-shell --test provider_file_read_e2e
```

The test source is the executable walkthrough:
[`provider_file_read_e2e.rs`](../../crates/id-native-shell/tests/provider_file_read_e2e.rs).
It uses the current `ClientProviderExecutor`, `ProviderAdapter`, `LocalBounds`,
and `run_session_with_providers` interfaces. The test-only `FixtureExecutor`
returns fixed bytes and has no filesystem, network, device or hosted-world
effects. The focused test `fake_local_provider_needs_both_world_gates_and_a_local_grant`
first grants it locally and opens the world ceiling and grant, then proves the
ceiling and local revocation fail closed. The surrounding cases also exercise
the shipped file-read executor against a temporary root. The assertions
establish these outcomes:

| Case                                                                                    | Expected result                                                           |
| --------------------------------------------------------------------------------------- | ------------------------------------------------------------------------- |
| Local opt-in, world ceiling, and world grant all allow the provider                     | The request succeeds and returns the bytes from the fixture file.         |
| World ceiling excludes the provider, even when the local shell and world grant allow it | The host returns `outside_ceiling`; the local adapter records no request. |
| No shell opt-in, or a different session's offer                                         | The request fails as unavailable; offers do not cross sessions.           |
| Shell revokes its grant after a successful request                                      | The next request fails with `provider_revoked`.                           |
| World revokes its grant                                                                 | The next request is refused at the host before reaching the shell.        |

The command runs all cases in one bounded local fixture, including traversal,
oversized-result, and disclosure refusals. A passing transcript proves only
the assertions in this fixture; it is not a claim that every shell or provider
is conformant. The independent registry oracle is
[`provider_registry_exit_proof.rs`](../../tests/provider_registry_exit_proof.rs),
which checks that registration stays static and client providers remain
excluded from default ceilings.

## Add a provider safely

1. Add a manifest to the declared client catalog with a `client.` name,
   `side: Client`, an argument schema, explicit bounds and
   `default_ceiling: Excluded`. Keep sensitive providers out of default
   ceilings.
2. Add a shell executor implementing `ClientProviderExecutor`. Validate the
   request again locally, bound work and results, and return stable refusal
   codes without putting secret arguments or result data in audit entries.
3. Add an explicit, per-world local grant path. Compose local limits with the
   manifest and host limits by taking the stricter bound; make revocation
   immediate. Disclose any returned data that becomes durable world state.
4. Add or extend an owned-world integration fixture that proves both allowed
   and refused paths at the host and client gates. Keep the test data local and
   deterministic, and state the command and the individual assertions.
5. Update the machine contract, shell conformance declaration, this guide, and
   their navigation when the wire contract or supported author surface changes.

## Canonical living specifications and CI

- **Wants and capability protocol:** [`WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md) is the normative specification for guest capability `wants` declarations, manifest bounds, and default ceilings.
- **Plaza Host ABI v1:** [`ABI.md`](../../examples/roc-world/ABI.md) defines the Roc guest/host ABI boundary separated from the shell contract described above (`16` `plaza_*` exports plus linear `memory`, `plaza_abi_version() -> 1`, and paired startup profile getters `plaza_compiler_dialect_version() -> 1` (`roc-v1`) and `plaza_state_codec_version() -> 1` (`utf8-text-v1`)).
- **Web Wasm & native stdio ABIs:** [`roc-web-wasm/ABI.md`](../../examples/roc-web-wasm/ABI.md) defines the browser Wasm ABI v1 (`14` `web_*` exports plus linear `memory`, `web_abi_version() -> 1`, with `12` required exports and `2` optional diagnostic exports `web_error_ptr`/`web_error_len`), and [`roc-stdio/platform.roc`](../../examples/roc-stdio/platform.roc) defines the native `x64musl` and `arm64musl` 3-callback stdio platform (`roc_init`, `roc_update`, `roc_view`).
- **CI & schedule registry:** [`doc/fleet-schedule-registry.md`](../../../../doc/fleet-schedule-registry.md) tracks the scheduled check inventory, including [`.github/workflows/id-check.yml`](../../../../.github/workflows/id-check.yml) (daily at `41 8 * * *` UTC plus `workflow_dispatch`, `5`–`60` minute per-job timeouts) and [`.github/workflows/id-roc-game.yml`](../../../../.github/workflows/id-roc-game.yml) (daily at `17 7 * * *` UTC plus `workflow_dispatch`).
- **Patch-series exchange:** [`doc/living/patch-series-exchange.md`](../../../../doc/living/patch-series-exchange.md) governs how doc and code patch series are produced, audited, and exchanged.
