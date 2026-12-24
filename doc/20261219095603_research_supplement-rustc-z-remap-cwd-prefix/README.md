# Research Supplement: `rustc` `-Z remap-cwd-prefix` Compiler Flag

- **Batch**: `21513-b389` (Track I, cells `I514-I516`)
- **Primary Source**: The Rust Unstable Book, `remap_cwd_prefix` (tracking issue `#89434`): <https://doc.rust-lang.org/beta/unstable-book/compiler-flags/remap-cwd-prefix.html>

## 1. Purpose and Behavior

The unstable `-Z remap-cwd-prefix=<TO>` flag instructs `rustc` to rewrite absolute filesystem paths located under the compiler's current working directory, replacing the working-directory prefix with `<TO>` in compiler outputs (such as debuginfo, panic/location strings, and diagnostics).

Unlike `--remap-path-prefix=<FROM>=<TO>`, which requires callers or build systems to explicitly pass the current working directory path on the command line (and therefore embeds the host directory path into build flags/hashes), `-Z remap-cwd-prefix` determines the working directory inside `rustc` itself.

## 2. Reproducible Builds and Cache Hygiene

- **Hermetic / Reproducible Artifacts**: Replacing host-specific checkout paths (for example `/home/user/src/...` or `/build/...`) with a canonical relative or synthetic prefix prevents build-directory paths from leaking into compiled binaries and debug symbols.
- **Content-Addressed Caching**: Keeping host paths out of `RUSTFLAGS` avoids unnecessary cache invalidation across developers and CI runners building from different working directories (complementing Nix/Cargo build caching).

## 3. Verification Notes

This supplement is documentation-only (`compiled_by_producer: false`). Landing verification should confirm clean `git am --3way` application, ASCII hygiene, and that the Rust Unstable Book URL resolves.
