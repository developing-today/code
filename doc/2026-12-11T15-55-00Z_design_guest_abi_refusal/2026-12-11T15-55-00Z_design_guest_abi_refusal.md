# Classified guest ABI admission refusals (#22064)

The existing sandbox already admits an absent getter as legacy v1, requires
`() -> i32` when present, and rejects versions other than 1 before `plaza_init`.
The remaining prerequisite slice is a machine-readable refusal, not another
negotiation implementation.

Add `sandbox::AbiRefusal` with unsupported-version, malformed-getter and
getter-failed variants. Preserve the existing human-readable errors and the
`anyhow::Result` boundary: callers can downcast instead of parsing text. Keep
execution diagnostics as sources, not stable classification strings. This
follows `program_bundle::BundleError`'s typed refusal convention without
conflating signed manifest validation with runtime guest admission.

**Verified when:** a benign v2 getter and wrong-signature getters produce the
expected typed variants before init; valid v1 and legacy guests still run.
Oracle: the version/signature policy in `pkgs/id/examples/roc-world/ABI.md`.
Narrow command: `cd pkgs/id && cargo test -p id-worlds --lib --features sandbox-exec -- sandbox::tests::test_abi_negotiation_refusals_are_classified --exact`. The `sandbox` module is gated by `sandbox-exec` in `crates/id-worlds/src/lib.rs`; the exact test name is in `sandbox::tests`.
First commit adds the enum and regression tests before wiring the errors;
the tests compile but cannot downcast the existing string-only errors.

This slice itself delivered `sandbox::AbiRefusal` (`MalformedGetter`,
`GetterFailed`, `UnsupportedVersion`) and `test_abi_negotiation_refusals_are_classified`
as partial IDEA-0010 evidence without changing persisted formats or execution order.

**Subsequent implementation status (synced with `pkgs/id/examples/roc-world/ABI.md`):**
The follow-up guest/library profile pins have since landed in `crates/id-worlds`:
`sandbox::GuestProfileRefusal` (`IncompletePair`, `MalformedGetter`, `GetterFailed`,
`UnsupportedVersion`) enforces the optional paired startup getters
`plaza_compiler_dialect_version() -> i32` (`1` for `roc-v1`) and
`plaza_state_codec_version() -> i32` (`1` for `utf8-text-v1`), and
`program_bundle::GuestProfile` validates signed manifest profile pins at install time.
