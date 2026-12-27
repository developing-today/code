# Authorized Roc build evidence (#32439)

The [internal build gate](../src/roc-build.mjs) accepts an exact Roc entry
file graph ID. It has no public Worker route, compiler command, archive binding
or signing credentials. The existing trusted catalog build scripts can run
arbitrary shell commands and must never be used for submitted apps.

## Before compiling

The service authenticates the publisher and selects the app and visibility
scope. The scope is an immutable graph reference to the authorization
context. The service pins the compiler SHA-256, isolated runner image/profile
SHA-256, runner's raw Ed25519 verification key, platform and host file IDs,
budget, and per-library approved SHA-256 values. A developer cannot supply
service configuration.

Call `prepareRocBuild(source, service)`. For every exact ID, the trusted
`authorizedFile` adapter must check visibility, upload and binding authority,
revocation and dependency policy for this scope. It must enforce the supplied
byte bound during retrieval. It returns an affirmative decision, expiry in
Unix milliseconds, evidence graph ID, graph file and bytes, direct dependency
IDs and the privileged library slot or explicit null. Never infer permission
from a matching hash. Resolve mutable aliases before this step.

The gate checks the complete authorized input set, deduplicates shared edges
and binds all paths, edges, evidence IDs and digests into the recipe. Only
regular Roc files under apps or packages, the two pinned platform inputs
and individually pinned shared Roc World modules are eligible. The trusted
service maps each allowed `examples/roc-world/` package file or uppercase
module path to its exact graph ID in `worldModules`. No other platform or
examples directory is eligible. The entry form check rejects obvious non-source
input. Only a successful isolated compiler run can establish Roc validity.
The recipe contains the exact argument vector. A fresh isolated filesystem
must contain only the verified input files, pinned toolchain and bounded
scratch space. An undeclared import must fail, including an attempt to load
a different platform. An isolated supervisor must verify the compiler and
enforce network and host isolation, wall time, peak memory, cumulative work
and total output bounds independently of the guest. A successful supervisor
signs the UTF-8 bytes returned by `buildStatement` with a dedicated key
outside the compiler's reach. This supervisor is still required.

## Admission and replay

`admitRocBuild(source, service)` repeats authorization before a cache lookup.
On an authorized miss it returns the error `isolated-build-required`. After a
build, supply the canonical record string, lowercase hex signature and exact
Wasm bytes as its third argument. Store graph packs in a private R2 bucket
outside all public blob handlers. Each immutable pack contains the inputs,
result and signed build record. The SHA-256 recipe key separates publishers,
authorization contexts, builder trust roots, policy and exact source bytes.
An atomic create preserves the first artifact. A differing later result is
reported for reproducibility investigation. Re-reading verifies every file,
the signature, the recipe and the result before issuing a short-lived
admission. The status provider must approve the exact result and build ID.

The returned `bytes`, `record` and `signature` feed `runIsolated`. The initial
profile requests no effects. The runtime still checks admission, pins,
revocation, ABI and resource use. The admission's build digest identifies
the signed evidence descriptor in the pack. Historical packs stay private
when names move. Publication, named versions, demo replays and source views
remain separate, gated work.

Run `node --test test/roc-build.test.mjs test/isolation.test.mjs` from
`pkgs/id-explorer` on Fleet or repository CI. Test-only signatures on fixed
ABI vectors verify the handoff to the real sandbox. These tests provide no
evidence of compiler isolation or public publication.
