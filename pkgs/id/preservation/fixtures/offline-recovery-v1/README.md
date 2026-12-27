# calc-basic offline recovery fixture v1

This is a small, synthetic recovery fixture for the shipped `calc-basic` Roc app. The app source and Roc-world platform/host source are copied under `source/`; `save/calc-basic.snapshot.json` is an authored synthetic snapshot with no user data. The manifest separates checked-in byte artifacts from tool/runtime identifiers that are not packaged. One copied Zig source file omits a single trailing blank line to keep the fixture diff clean; its original Git blob ID and SHA-256 are recorded so exact source bytes remain identifiable. The verifier performs no network access and does not treat a content ID as file bytes.

## Rights

The included application/platform source and fixture instructions come from this repository and carry the repository's `MIT OR Apache-2.0` grant. Both license texts are included under `licenses/`. The synthetic save was authored for this fixture, contains only the example values shown below, and is included under the same grant. No third-party assets, credentials, publisher account, private user data, or network authority are needed by the fixture data.

The Roc compiler and host executable are build/runtime tools, not bundled artifacts. The manifest records the local compiler observation, the repository's pinned Roc version, the `id-worlds`/Wasmtime source identity, and a build-from-source fallback. It does not claim that this checkout's system `roc` matches the pin or that a clean host can build without a pre-populated Nix/Cargo store. At capture, the system Roc was `nightly-2026-10-06-c34079d`, while the app's guard requires `nightly-2026-10-04-130536d`; the normal app build therefore refuses this system compiler. `wasm-opt` and `wasm-tools` were not present on the capture PATH. No guest binary or two-profile execution is claimed by this fixture-only slice.

## Recorded recovery example

The snapshot is the `calc-basic` model after the trace `0.1 + 0.2`, `m+`: `ans=0.3`, `mem=0.3`, one tape entry, and two steps. After restoring it, input `ans * 3` should produce `0.9`; independent example `(1 + 2) * 3` should produce `9`. These are fixture examples from the app's documented exact-decimal contract, not an executed host recovery result.

## Build and launch instructions

With a complete repository checkout containing this fixture and the pinned toolchain/dependency closure locally available:

1. Enter the ID Nix development shell (`nix develop ./pkgs/id`) so the Rust/Roc/Wasm tools match the checked-in pins.
2. From `pkgs/id/preservation/fixtures/offline-recovery-v1/source/pkgs/id/apps/calc-basic`, run `roc test core/main.roc`, then `bash program/build.sh`. The build guard checks `source/pkgs/id/nix/roc-version`; the build emits the import-free `program/calc-basic.wasm`.
3. Stage `app.toml` and the built module as `<apps-dir>/calc-basic/app.toml` and `<apps-dir>/calc-basic/program/calc-basic.wasm`. Build the ID host from the checked-in workspace, then run `id --data-dir <scratch>/data serve --ephemeral --no-relay --no-gossip --no-mdns --bind 127.0.0.1 --apps-dir <apps-dir> --html-port 0` and open the reported HTML port at `/native/calc-basic`.

Those commands describe the captured build/launch path only. This slice validates the manifest and its referenced bytes; it does not execute those steps, populate the generated Wasm, prove a host profile, or claim end-to-end offline recovery.

## Schedule Registry

Nightly CI validates this fixture via
[`.github/workflows/id-check.yml`](../../../../../.github/workflows/id-check.yml)
(**Surface 4**, `41 8 * * *` / daily `08:41 UTC` + `workflow_dispatch`,
`10 min` timeout on the preservation-fixture job, `#17379`), running
`python3 -I pkgs/id/scripts/test-preservation-fixture.py -v` and
`python3 -I pkgs/id/scripts/preservation-fixture.py verify pkgs/id/preservation/fixtures/offline-recovery-v1`.
Tracked in [`doc/fleet-schedule-registry.md`](../../../../../doc/fleet-schedule-registry.md);
update the registry whenever the schedule or verification coverage changes.
