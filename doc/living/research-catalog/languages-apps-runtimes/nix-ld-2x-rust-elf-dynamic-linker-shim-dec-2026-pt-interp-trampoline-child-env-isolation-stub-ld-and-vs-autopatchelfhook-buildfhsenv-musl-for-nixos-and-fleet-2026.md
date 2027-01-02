# `nix-ld` 2.x (Rust ELF Dynamic Linker Shim, Dec 2026): `PT_INTERP` Trampoline, Child `LD_LIBRARY_PATH` Isolation, `stub-ld`, and Comparison vs. `autoPatchelfHook`, `buildFHSEnv`, and Static `musl` for NixOS & `fleet`

- **Research lane:** Lane 3 — Languages, Apps & Runtimes (`developing-today/code`, `Refs #20785`)
- **Snapshot date:** 2027-01-02 (covering `nix-ld` 2.x / Rust rewrite and issues through December 2026)
- **Primary repositories:** [nix-community/nix-ld](https://github.com/nix-community/nix-ld/blob/main/README.md), [nix-community/nix-ld-rs](https://github.com/nix-community/nix-ld-rs), [NixOS/nixpkgs `aliases.nix`](https://github.com/NixOS/nixpkgs/blob/master/pkgs/top-level/aliases.nix)
- **License & governance:** **MIT** license; maintained under `nix-community` (`@Mic92` / Jörg Thalheim); ~1,800 GitHub stars; active commits through December 2026 ([best-of-nix](https://github.com/tolkonepiu/best-of-nix)).

## 1. Executive Summary

Standard dynamically linked Linux ELF binaries hardcode their `PT_INTERP` path to FHS locations such as `/lib64/ld-linux-x86-64.so.2`. On NixOS, `glibc` lives in `/nix/store/<hash>-glibc-...` and `/lib64/ld-linux-x86-64.so.2` points to `stub-ld` by default (which prints an explanation and exits immediately), causing unpatched prebuilt binaries from third-party package managers (`npm`, `pip`, `uv`, VS Code Remote), integrity-checked games, and vendor auto-updaters to fail on launch ([conao3, Dec 2026](https://s.conao3.com/blog/2026/baa5a7), [Thalheim Blog](https://blog.thalheim.io/2022/12/31/nix-ld-a-clean-solution-for-issues-with-pre-compiled-executables-on-nixos/)).

**`nix-ld` 2.x**—originally written in C (`nolibc`) in 2020, rewritten in **Rust** as `nix-ld-rs`, and merged back into the canonical `nix-ld` package (`nix-ld-rs` became a throw alias in `nixpkgs` on 2025-10-27)—solves this at the ELF loader boundary without mutating binaries on disk ([nixpkgs `aliases.nix`](https://github.com/NixOS/nixpkgs/blob/master/pkgs/top-level/aliases.nix), [nix-ld README](https://github.com/nix-community/nix-ld/blob/main/README.md)). Its 2.x Rust architecture resolves the two largest historical failure modes of `nix-ld 1.x`: **fallback paths when build tools scrub the environment** (`env --ignore-environment`) and **trampoline restoration of `LD_LIBRARY_PATH` so child Nix processes are not poisoned by mismatched `glibc` libraries**.

## 2. Architecture & ELF Loader Mechanics

1. **Shim installation at FHS `PT_INTERP`:** Enabling `programs.nix-ld.enable = true` replaces NixOS's `stub-ld` at `/lib64/ld-linux-x86-64.so.2` (and arch equivalents) with the `nix-ld` binary ([NixOS Release Notes](https://nixos.org/manual/nixos/stable/release-notes), [nix-ld README](https://github.com/nix-community/nix-ld/blob/main/README.md)).
2. **Environment resolution & 2.0 system fallback:** `nix-ld` reads `NIX_LD`, `NIX_LD_{system}`, `NIX_LD_LIBRARY_PATH`, `NIX_LD_LIBRARY_PATH_{system}`, and `NIX_LD_LOG` (`error`, `warn`, `info`, `debug`, `trace`). Since **nix-ld 2.0**, if those variables are unset—such as under Bazel, Fuchsia, or non-shell SSH launchers that run `env --ignore-environment`—it falls back to `/run/current-system/sw/share/nix-ld/lib/ld.so` and `/run/current-system/sw/share/nix-ld/lib` ([nix-ld#17](https://github.com/nix-community/nix-ld/issues/17), [nix-ld README](https://github.com/nix-community/nix-ld/blob/main/README.md)).
3. **Why `NIX_LD_LIBRARY_PATH` exists instead of global `LD_LIBRARY_PATH`:** In ELF dynamic linking order (`RPATH` -> `LD_LIBRARY_PATH` -> `RUNPATH` -> `/etc/ld.so.cache` -> `/lib`), setting `LD_LIBRARY_PATH` globally overrides `DT_RUNPATH` in properly Nix-built binaries and causes `GLIBC_2.3x not found` crashes when a Nix derivation uses a different `glibc` store path ([r/NixOS ELF Order](https://www.reddit.com/r/NixOS/comments/1fozy15/the_nixway_of_running_nonnixified_binaries_on_nix/), [NixOS Discourse](https://discourse.nixos.org/t/nix-ld-leads-to-glibc-2-3x-not-found/54725)).
4. **2.x Entry-Point Trampoline (Non-Polluting Child Processes):** In `nix-ld 1.x`, rewriting `NIX_LD_LIBRARY_PATH` into `LD_LIBRARY_PATH` leaked into child processes (notably breaking `direnv`/`devenv` shells spawned by `vscode-server`'s `node-pty`) ([nix-ld#46](https://github.com/nix-community/nix-ld/issues/46)). In `nix-ld 2.x` (`x86_64-linux` and `aarch64-linux`), `ld.so` sees `LD_LIBRARY_PATH` populated with `/run/current-system/sw/share/nix-ld/lib` (or `NIX_LD_LIBRARY_PATH`), while a trampoline restores the original `LD_LIBRARY_PATH` before `main()` runs—so `getenv()` and child processes see the clean original environment ([nix-ld README](https://github.com/nix-community/nix-ld/blob/main/README.md), [nix-ld#46](https://github.com/nix-community/nix-ld/issues/46)).

## 3. Failure Modes & Active December 2026 Edge Cases

Tracked in [nix-community/nix-ld issues](https://github.com/nix-community/nix-ld/issues) and recent NixOS practitioner reports ([iampavel.dev, Dec 17, 2026](https://iampavel.dev/blog/nixos-vs-linux)):

- **Read-only environment string trampoline bug (`#264`, Dec 2026):** Restoring the default `LD_LIBRARY_PATH` in the trampoline can restore a read-only environment string, risking faults if user code mutates `environ` in place.
- **Closed standard file descriptors (`#263`, Dec 2026):** Opening the target loader when `stdin`/`stdout`/`stderr` (fds 0–2) were closed by the parent process can inadvertently occupy standard stream descriptors.
- **Non-`PT_INTERP` FHS assumptions:** `nix-ld` only solves ELF interpreter + shared-library lookup; binaries expecting hardcoded `/usr` trees, `setuid` bits (`#38` tracks disallowing `NIX_LD` on `setuid` binaries), or Nix-patched interpreters (`python3`) `dlopen`-ing unpatched C-extension wheels still require either a wrapper (`pythonld` setting `LD_LIBRARY_PATH=$NIX_LD_LIBRARY_PATH`) or `buildFHSEnv` ([nix-ld README](https://github.com/nix-community/nix-ld/blob/main/README.md), [iampavel.dev, Dec 2026](https://iampavel.dev/blog/nixos-vs-linux)).
- **32-bit, `binfmt`, and container gaps:** 32-bit apps on 64-bit hosts (`#28`), `boot.binfmt.emulatedSystems` cross-arch execution (`#48`), and minimal `nix2container` OCI images without `/run/current-system` (`#60`) remain edge cases requiring explicit configuration.

## 4. Comparison: `nix-ld` vs. `autoPatchelfHook`, `buildFHSEnv`, `nix-alien`, and Static `musl`

Synthesized from [conao3 (Dec 2026)](https://s.conao3.com/blog/2026/baa5a7), [jacopone/antigravity-nix](https://github.com/jacopone/antigravity-nix), and [l-lin](https://l-lin.github.io/nix/running-an-external-binary-on-NixOS):

| Strategy | Binary Modified? | Hermeticity / Reproducibility | Best Fit | Key Limitation |
| --- | --- | --- | --- | --- |
| **`nix-ld` 2.x** | No (ELF shim at `/lib64/ld-linux-*`) | Impure runtime fallback; Nix packages stay isolated | Dev machines, VS Code Remote, `npm`/`pip`/`uv`, integrity-checked games, large vendor IDEs | Does not provide `/usr` FHS tree; `dlopen` from Nix-built Python needs wrapper |
| **`autoPatchelfHook`** | Yes (rewrites `PT_INTERP` + `RPATH`) | High (explicit Nix store closure) | Packaged upstream binaries & flakes (set `dontStrip = true` for embedded Bun/Node) | Breaks self-verifying binaries and runtime auto-updaters |
| **`buildFHSEnv` (`bubblewrap`)** | No (mount namespace FHS) | High (declared FHS closure) | Complex vendor installers/apps expecting `/usr` or FHS paths | Inherits `no_new_privileges`; can break inner sandboxes expecting host paths |
| **`nix-alien` / `nix-alien-ld`** | No (auto-discovers libs via `nix-index`) | Low–Medium (ad-hoc wrapper) | One-off CLI binaries without writing a derivation | Slow `nix-index` database build; fragile on updates |
| **Static `musl` / `cargo-zigbuild`** | N/A (compiled static) | Highest (zero dynamic linker) | `developing-today/code` CLI/daemon releases (`id`, `fleet`, `launchpad`) | No `dlopen` for system GPU/NSS plugins; `musl` allocator perf trade-offs |

## 5. Concrete Relevance to `developing-today/code` (Nix, Rust, Zig, Roc, `fleet`)

1. **Keep `programs.nix-ld.enable = false` on production `fleet` servers & CI:** Production NixOS/Talos nodes and Cloudflare R2-cached Nix builds should ship either **pure Nix derivations** (`autoPatchelfHook` when wrapping upstream tools) or **static `musl` / pinned-`glibc` (`cargo-zigbuild`) binaries** so missing shared libraries fail loudly in CI rather than silently resolving against `/run/current-system/sw/share/nix-ld/lib`.
2. **Use `nix-ld` 2.x selectively on developer workstations & Roc/Android/game dev shells:** On local NixOS workstations, `nix-ld` 2.x's non-polluting trampoline eliminates `LD_LIBRARY_PATH` `glibc` breakage inside VS Code / `devenv` / `direnv` shells while letting unpatched Android SDK tools, prebuilt Roc/Zig compiler nightlies, and third-party game binaries run cleanly via per-shell `NIX_LD_LIBRARY_PATH`.
3. **Avoid `LD_LIBRARY_PATH` in `developing-today/code` flake `devShell`s:** Never export `LD_LIBRARY_PATH` globally in `flake.nix` devShells (which overrides `DT_RUNPATH` on Nix-built Rust/Zig/Roc binaries); prefer `NIX_LD_LIBRARY_PATH` for unpatched tools or explicit `makeWrapper` / `autoPatchelfHook` for packaged binaries.

## 6. Related Research Catalog Entries

- [glibc 2.43–2.44 and Dec 2026 Dynamic Linker Breakthroughs: `mfixup`, Chained Fixups, Direct Binding, and `ld.so`/`libc` Decoupling](./glibc-243-to-244-and-dec-2026-dynamic-linker-breakthroughs-mfixup-chained-fixups-direct-binding-and-ldso-libc-decoupling-for-id-fleet-and-nix-2026.md)
- [LIEF 1.0.0 (2026): ELF/PE/Mach-O/Android DEX/OAT, Rust Bindings, Runtime API, and vs. `patchelf`](./lief-100-2026-elf-pe-macho-android-dex-oat-rust-bindings-runtime-api-and-vs-patchelf-for-id-and-nix-2026.md)
- [ELF `DT_VERDEF` Symbol Versioning and `dlmopen` Plugin Isolation (2026)](./elf-dt-verdef-symbol-versioning-and-dlmopen-plugin-isolation-2026.md)
- [cargo-zigbuild 0.20–0.25: Rust Cross-Compilation, `glibc` Pinning, Zig 0.15–0.16, and macOS Universal2 (2026)](./cargo-zigbuild-020-to-025-rust-cross-compilation-glibc-pinning-zig-015-016-and-macos-universal2-2026.md)
- [Cosmopolitan Libc 5.0–5.1: APE, `tlscc`, and `cosmo_dlopen` Foreign ABI (2026)](./cosmopolitan-libc-50-51-ape-tlscc-and-cosmo-dlopen-foreign-abi-2026.md)
- [cargo-binstall 1.29–1.31 (Dec 2026): Post-Quantum Signing, GitHub Attestations, `glibc` 2.36 Probing, and vs. DotSlash/Mise/Nix R2](./cargo-binstall-129-to-131-dec-2026-post-quantum-signing-github-attestations-tuf-zip-hardening-glibc236-probing-and-vs-dotslash-mise-nix-r2-for-developing-today-code-2026.md)
