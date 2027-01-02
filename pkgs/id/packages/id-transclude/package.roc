## Pure-Roc content transposition & dynamic `@ref` engine.
## Uses BLAKE3 from `id-hash` to compute deterministic `template_sha` and
## `instantiation_sha` digests, with explicit `Template` vs `Pinned` edit modes
## and cycle detection.
package [Transclude] { hash: "../id-hash/package.roc" }
