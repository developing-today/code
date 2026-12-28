# Repeatable native Roc builds

During #32433 testing the same Roc source produced different x64musl
artifacts with an empty and populated compiler cache. Under the pinned
nightly, --no-cache reproduced the cold build across both directories.
Even after fixing the compiler mode, Zig archives changed on restaging.
The archive headers name random scratch paths, and generated musl objects
can carry those paths in debug lines.

For #34390, stabilize the generated inputs before recording their digest.
Keep each ordered archive member, including both musl clone.o objects,
and leave operator-supplied MUSL_PIECES unchanged. Ensure the ID native
compile path always uses a fresh compiler cache or disables it. Retain
the world artifact cache and existing artifact identities. Never treat
matching stripped binaries as equality of the actual published bytes.

**Verified when** rebuilding the same native app under different compiler
cache histories and newly staged host inputs gives identical exact bytes,
and the worker still starts under the normal native execution policy.
Distinguish a repeated build with fixed toolchain, architecture and source
path from any stronger reproducibility claim.
