# Host ABI tests: refusal, metering and recovery

This is the startup and recovery slice of
[#27649](https://github.com/developing-today/code/issues/27649), alongside
the [checked-in sandbox implementation](../../../pkgs/id/crates/id-worlds/src/sandbox.rs).
Do not use a single “sandbox passed” result for these different claims.

| Boundary                             | Current local test witness                                                                                                                                                                                                                                                                                                                                                                                                                     | What remains separate                                                                                                                         |
| ------------------------------------ | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------- |
| Unknown or malformed ABI entry point | An absent `plaza_abi_version` export selects legacy v1; omitting both `plaza_compiler_dialect_version` and `plaza_state_codec_version` selects legacy profile admission (`validate_guest_profile`). Exporting only one profile getter (`GuestProfileRefusal::IncompletePair`), unsupported declared versions, malformed/non-function exports, or a trap or budget exhaustion when calling any startup getter are rejected before `plaza_init`. | Whether a larger component profile offers compatible imports or is authorized to use them.                                                    |
| Startup fuel                         | Wasm start, ABI version negotiation, paired guest-profile getter checks (`plaza_compiler_dialect_version`, `plaza_state_codec_version`), and `plaza_init` are accounted against one bounded startup budget without refills in the exercised core-Wasm runner.                                                                                                                                                                                  | A CPU/wall-time guarantee or a quota ledger measurement for a deployed shared host.                                                           |
| State restore                        | The checked-in conformance guests restore saved state with identical view and records under the tested configuration.                                                                                                                                                                                                                                                                                                                          | Recovery after an interrupted append, retaining the acknowledged journal head, or proving that no host side effect occurred before a failure. |

For a future rollback witness, hold module, seed and prior snapshot constant.
Inject a bounded failed step after a prior successful and acknowledged step.
Use the actual application boundary to check what the caller receives, whether
the durable cursor advanced, and whether a fresh restore returns the earlier
accepted view. Report traps, fuel exhaustion and capability refusals separately
without granting capability authority on the basis of a replay. Keep this
independent of the proposed component ABI (#22853).

This note does not change startup limits or define any ambient host imports.

## Canonical living specifications and verification

Verified against `7eb9e07792a168a286fb089ab5902a59f331d48d`: all six referenced startup symbols (`plaza_abi_version`, `plaza_compiler_dialect_version`, `plaza_state_codec_version`, `validate_guest_profile`, `GuestProfileRefusal::IncompletePair`, and `plaza_init`) are present in [`pkgs/id/crates/id-worlds/src/sandbox.rs`](../../../pkgs/id/crates/id-worlds/src/sandbox.rs).

- **Plaza guest ABI v1**: [`pkgs/id/examples/roc-world/ABI.md`](../../../pkgs/id/examples/roc-world/ABI.md)
- **Capability `wants` protocol**: [`pkgs/id/crates/id-caps/WANTS_PROTOCOL.md`](../../../pkgs/id/crates/id-caps/WANTS_PROTOCOL.md)
- **Schedule registry & nightly checks**: [`doc/fleet-schedule-registry.md`](../../fleet-schedule-registry.md) and [`.github/workflows/id-check.yml`](../../../.github/workflows/id-check.yml) (`41 8 * * *` UTC + `workflow_dispatch`)
