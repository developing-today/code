# Opt-in Roc Wasm compiler receipt

Run this on a Fleet runner after preparing the app's platform host.
This does not change released app build scripts or install behavior.

From `pkgs/id`, with the pinned Roc executable on PATH:

```sh
work=$(mktemp -d)
bash examples/roc-world/build-host.sh &&
  python3 -B scripts/roc_wasm_provenance.py build \
    apps/asteroids/program/main.roc "$work/bundle" --wasm-memory 8454144 &&
  python3 -B scripts/roc_wasm_provenance.py check "$work/bundle"
```

`bundle` must not exist when the build begins. The output directory
contains `module.wasm` and a structured `provenance.json` with the
compiler version, SHA-256 of the resolved compiler file, and SHA-256
of the exact bytes produced by `roc build`. The tool resolves the same
`ROC` override used by other builds; an explicit `--roc` can precede
the subcommand. The checker reads the current compiler and artifact,
reports mismatches, and does not execute the Wasm.

A receipt records this invocation and checks for drift; it is **not**
signed, does not authenticate the build host or compiler distribution,
and does not prove reproducibility or validate Wasm semantics. A later
optimizer or stripper changes the artifact and invalidates the hash.
Default install, post-processing, and runtime enforcement are follow-up
work; keep the output and its receipt together.
