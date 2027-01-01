# External shell conformance fixture

This directory is a copyable, offline example for an external shell author.
It contains a strict manifest, relative JSONL sessions, and an expected-case
index. The included artifact digest is a schema-valid fixture value; replace it
with the BLAKE3 digest of the published shell artifact before making a release
claim. The fixture passes the protocol checker but is not release evidence.

## Run the public checker

Build or fetch the pinned `id` CLI once, then disconnect from the network. With
the `id` executable on `PATH`, run this command from this directory:

```sh
id world contract --check-suite ./suite.json --json > ./report.json
```

The manifest uses paths relative to itself, so the example can be copied as a
directory. The command reads only the manifest, the embedded contract, and the
listed sessions. Its report records the exact contract, manifest, checker
source, session, and workflow-evidence digests. Workflow behavior checks are
listed as `unverified` in the report until their independent runtime tests run.
A strict-profile PASS means that the declared
frames and workflow frame set agree with the embedded wire contract. It does
not inspect or execute the artifact and does not prove rendering, an online
connection, disconnect recovery, or a complete user workflow.

The runner and embedded contract pins are recorded in `runner.lock.json` and
`suite.json`. This kit has no third-party runtime dependencies. To update the
checked-in example after a contract or checker change, run the following from
the repository root with Python 3, `b3sum` and the `id` CLI built from that
checkout:

```sh
python3 scripts/id/sync-public-shell-fixture.py --id /absolute/path/to/id --write
python3 scripts/id/sync-public-shell-fixture.py --id /absolute/path/to/id --check
```

The helper runs the normal strict checker before rewriting the suite,
runner lock, listing or cited report. It verifies the checker source digest
and the embedded contract against the checkout. Review the resulting
compatibility change; a regenerated example is not a release certification.
`id` has no runtime network dependency for this command after the executable
and fixture files are present. The workflow evidence format is defined by
[`../../workflow-evidence.v1.schema.json`](../../workflow-evidence.v1.schema.json).

## Independent behavior evidence

`workflow-evidence.json` states expected outcomes independently of the
checker report. Its references point to executable runtime tests in the repo.
Those tests, not this transcript fixture, are the oracle for behavior:

| Behavior                       | Independent evidence                                                                                                                                                                                                                                                                                                                                                                                       |
| ------------------------------ | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Join, read, and act            | `sessions/join-read-act.jsonl`; `pkgs/id/crates/id-worlds/src/shell_contract/tests.rs::the_shipped_suite_passes_on_its_recorded_sessions`                                                                                                                                                                                                                                                                  |
| Disconnect and offline         | `pkgs/id/crates/id-worlds/src/world_session/tests.rs::idle_joined_session_releases_its_permit_and_presence`; the HTTP `DELETE /id/session/{id}` handler is in `pkgs/id/crates/id-web/src/world_ws.rs`. The fixture makes no offline-support claim.                                                                                                                                                         |
| History identity and reconnect | `pkgs/id/crates/id-worlds/src/world_session/tests.rs::resume_tests::retained_resume_token_is_a_catch_up_patch_with_full_view_parity` and `pkgs/id/crates/id-worlds/src/world_session/tests.rs::resume_tests::unknown_resume_tokens_fall_back_to_a_full_view`                                                                                                                                               |
| Stale state                    | `pkgs/id/crates/id-worlds/src/world_session/contract_tests.rs::agent_profile_session_gets_scoped_diffs_and_stale_inputs_are_rejected`                                                                                                                                                                                                                                                                      |
| Unsupported-feature handoff    | `pkgs/id/crates/id-android-remote/tests/live_session.rs::translated_drag_and_tap_reach_the_live_host` verifies an unsupported event returns a typed refusal while the session continues; `pkgs/id/crates/id-android-remote/src/lib.rs::host_input_refusal_is_a_nonfatal_update_before_the_next_view` and `pkgs/id/crates/id-android-remote/src/android_jni.rs` verify it is surfaced as a nonfatal notice. |

These references identify existing tests, not results from this fixture. The
exact commands to run them are recorded in the repository test target and CI
workflow. A simulator or transcript is not hardware-release evidence.

## Negative fixtures

The CLI unit test `pkgs/id/crates/id-cli/src/commands/world.rs::the_public_shell_external_fixture_and_negative_cases_match_the_oracle`
loads `suite.json` as an external manifest and checks the declared cases in
`negative-cases.json`: an overclaim, a missing recording, a malformed frame,
an incompatible contract pin, and broken frame continuity must each fail.
The golden manifest passes. These checks cover the checker; they do not turn
the independent behavior references above into observed runtime results.

Current checked-in `suite.json` pin (`id-shell-conformance-suite`, `version = 1`): `contract.version = 1`, `contract.revision = 30`, covering 3 shells (`external-example-join-read-act`, `external-example-reconnect`, and `external-example-stale-state-and-handoff`).

## Fleet Schedule & CI References

- [Fleet Schedule Registry](../../../../../doc/fleet-schedule-registry.md) — authoritative inventory of scheduled CI workflows and cron cadences (`95` scheduled workflows across `188` workflow files on `main`).
- [ID CI Check Workflow](../../../../../.github/workflows/id-check.yml) — repository CI workflow covering `pkgs/id` checks (daily cron `41 8 * * *` / `08:41 UTC` plus `workflow_dispatch`, job timeouts `5`–`60` min).
- [Patch Series Exchange Contract](../../../../../doc/living/patch-series-exchange.md) — flat `r3` Drive patch-series publication and verification protocol.

## Plaza, Web Wasm, and Stdio ABI Cross-References

External shells speak the wire contract checked by `id world contract --check-suite`, while the underlying hosted guest modules execute on the world host under the pinned platform ABI contracts:

- **Plaza Wasm ABI (`roc-world`):** [`examples/roc-world/ABI.md`](../../../examples/roc-world/ABI.md) specifies exported linear `memory` and the 16 `plaza_*` host/guest symbols implemented across [`examples/roc-world/host/src/host.zig`](../../../examples/roc-world/host/src/host.zig), [`examples/roc-world/platform.roc`](../../../examples/roc-world/platform.roc), and [`crates/id-worlds/src/sandbox.rs`](../../../crates/id-worlds/src/sandbox.rs).
- **Web Wasm ABI (`roc-web-wasm`):** [`examples/roc-web-wasm/ABI.md`](../../../examples/roc-web-wasm/ABI.md) specifies exported linear `memory` and the 14 `web_*` exports implemented across [`examples/roc-web-wasm/host/src/host.zig`](../../../examples/roc-web-wasm/host/src/host.zig) and [`examples/roc-web-wasm/platform.roc`](../../../examples/roc-web-wasm/platform.roc).
- **Stdio platform (`roc-stdio`):** [`examples/roc-stdio/platform.roc`](../../../examples/roc-stdio/platform.roc) exposes the 3 pure guest entrypoints (`roc_init`, `roc_update`, `roc_view`).
