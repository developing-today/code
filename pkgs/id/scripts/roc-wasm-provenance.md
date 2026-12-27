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
compiler version, SHA-256 of the resolved Roc command entrypoint, and SHA-256
of the exact bytes produced by `roc build`. The tool resolves the same
`ROC` override used by other builds; an explicit `--roc` can precede
the subcommand. If the resolved command is a launcher (including the
repository's Nix wrapper), its hash covers the launcher, not anything it
executes. To bind the underlying compiler bytes, use that binary directly
as `--roc` for **both** operations. For this repository's current Nix pin,
it is `.roc-wrapped` beside the resolved `roc` entrypoint. Give the actual
binary the same build environment and tools needed by the wrapper.
The checker rejects duplicate or unknown receipt fields, a mismatched pin,
and an unexpected artifact label before asking the compiler for its version.
It does not execute or validate the Wasm beyond checking its header and digest. Use a private
parent directory you control for the output bundle.

A receipt records this invocation and checks for drift; it is **not**
signed, does not authenticate the build host or compiler distribution,
and does not prove reproducibility or validate Wasm semantics. A later
optimizer or stripper changes the artifact and invalidates the hash.
Default install, post-processing, and runtime enforcement are follow-up
work; keep the output and its receipt together.
