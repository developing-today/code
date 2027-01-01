# `roc-gemini` — Standalone TLS Gemini (`gemini://`) Roc platform

Serves pure Roc apps natively over TLS 1.2/1.3 (`id-platform-gemini`) as `20 text/gemini` Gemtext with `10`/`11` input prompts and TOFU certificate pinning, plus `/compat/gemini/*` semantic HTML gateway.

## Test the demo app

```bash
nix develop ./pkgs/id --command roc test pkgs/id/examples/roc-gemini/demo.roc
```

## ABI contract

[`platform.roc`](platform.roc) sets `inputs_dir: "targets/"`. From the
repository root, run the build for the target you need. The Roc world
build scripts copy their outputs into each sibling platform’s local
`targets/` directory.

```bash
# WebAssembly host in targets/wasm32/host.wasm
nix develop ./pkgs/id --command bash pkgs/id/examples/roc-world/build-host.sh

# Native x86_64 Linux host and musl archives in targets/x64musl/
nix develop ./pkgs/id --command bash pkgs/id/examples/roc-world/build-native.sh
```

The Plaza guest ABI v1 host calls eight guest functions (`roc_init`,
`roc_update`, `roc_view`, `roc_layout`, `roc_records`, `roc_wants`,
`roc_snapshot`, `roc_restore`). Apps import shared Roc modules such as
`Ui`, `Screen` and `Line` from [`../roc-world/package.roc`](../roc-world/package.roc).

`targets.wasm32.exports` in [`platform.roc`](platform.roc) exports all 16 Plaza ABI v1 functions defined in [`../roc-world/ABI.md`](../roc-world/ABI.md): `plaza_abi_version`, the paired guest-profile getters (`plaza_compiler_dialect_version` -> `1` for `roc-v1`, `plaza_state_codec_version` -> `1` for `utf8-text-v1`), `plaza_alloc`, `plaza_free`, `plaza_init`, `plaza_update`, `plaza_view`, `plaza_layout`, `plaza_records`, `plaza_wants`, `plaza_snapshot`, `plaza_restore`, `plaza_out_len`, `plaza_error_ptr`, and `plaza_error_len`. Wasm32 builds from this platform are therefore admitted as profiled `roc-v1` / `utf8-text-v1` guests in `id-worlds::sandbox`.

## Nightly CI schedule

[`.github/workflows/id-docs.yml`](../../../../.github/workflows/id-docs.yml)
watches `pkgs/id/examples/roc-gemini/platform.roc` and `demo.roc` on `push` to `main`
and runs on the nightly `17 7 * * *` (`07:17 UTC`) schedule and `workflow_dispatch`
(`30 min` timeout on the `build` job). This schedule is inventoried in
[`doc/fleet-schedule-registry.md`](../../../../doc/fleet-schedule-registry.md)
under Surface 4.
