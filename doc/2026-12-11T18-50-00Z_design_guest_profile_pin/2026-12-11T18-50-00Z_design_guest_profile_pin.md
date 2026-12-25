# Pinned guest/library profile: dialect and state-codec validation (#22064)

IDEA-0010 pins a guest/library profile of ABI, compiler dialect, app
identity and state codec, with incompatible changes refused. The ABI leg
landed in #22491 (`sandbox::AbiRefusal`, typed admission at instantiate).
App identity already exists as the bundle manifest's D1 identity
(author, name, version, content hash), bound by both bundle signatures.
The missing legs are the named compiler dialect and state codec, and a
validation point that covers install, execution and replay together.

This slice names the profile in `program_bundle`:

- `GuestProfile { compiler_dialect, state_codec }`, with
  `GuestProfile::plaza_v1()` the one profile this build hosts:
  dialect `roc-v1` (Roc source compiled for the plaza platform) and
  state codec `utf8-text-v1` (snapshot bytes are UTF-8 text, per
  `pkgs/id/examples/roc-world/ABI.md`, which now records the pin).
- `BundleManifest` gains an optional signed `profile` field, following
  the `level` / `capability_release` precedent: absent states no
  profile and the bundle is a legacy bundle, admitted as before —
  the same legacy rule as a guest without the `plaza_abi_version`
  getter. A stated profile is checked in `check_manifest`, beside the
  ABI check, and a mismatch is refused as the new
  `BundleError::Profile` (stable check name `profile`) before any
  signature work is trusted.
- `export_with_profile` states a profile at export; `seal` runs the
  same `check_manifest`, so an unhosted profile is refused before
  signing, exactly as bad specs are today. Forks do not inherit the
  parent's profile statement (the `capability_release` rule): a fork
  states its own or is legacy.

Install, execution and replay coverage: a `ProgramBundle` can only be
held through `decode`, `export` or `fork`, and every one of those runs
`check_manifest`; `WorldService::install_bundle` sideloads only a
verified bundle, and replay restores snapshots of installed bundles.
The profile check at verify therefore gates all three, and the
sandbox's instantiate-time ABI admission (#22491) remains the
execution-time getter check. No persisted format or execution-order
change: the new field is optional and absent from every existing
bundle's signed bytes.

**Verified when:** a bundle stating the pinned profile round-trips
through export/decode/record-verify; a bundle stating a changed dialect
or a changed state codec is refused at the `profile` check, both at
export (before signing) and at decode of edited manifest bytes; a
bundle stating no profile still verifies as a legacy bundle.
Oracle: the profile pin recorded in
`pkgs/id/examples/roc-world/ABI.md` ("Guest/library profile").
Narrow command: `cd pkgs/id && cargo test -p id-worlds --lib -- program_bundle::tests` (the profile tests are
`test_profile_pin_admitted_and_foreign_profiles_refused` and
`test_legacy_bundle_without_profile_still_admitted` in
`program_bundle::tests`).

This is partial IDEA-0010 evidence only. At the time of this slice, the
guest-visible dialect/codec getter pair at instantiate (in the shape of
`plaza_abi_version`) and the counter install/execute/replay proof on the
pinned profile remained open.

> **Status update:** The guest-visible profile getter pair
> (`plaza_compiler_dialect_version() -> i32` for `roc-v1` and
> `plaza_state_codec_version() -> i32` for `utf8-text-v1`) has since
> landed in `pkgs/id/examples/roc-world/host/src/host.zig`,
> `pkgs/id/examples/roc-world/platform.roc`,
> `pkgs/id/examples/roc-world/ABI.md`, and
> `pkgs/id/crates/id-worlds/src/sandbox.rs`.
