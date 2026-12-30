# `zon2nix` & `zig2nix`: Reproducible Offline Nix Builds for Zig `build.zig.zon`

- **Status:** `Starter Draft — Pending Dedicated Research Run (r1)`
- **Category:** `software-tool`
- **Lane:** `lane-3 (languages-apps-runtimes)`
- **Tracking Issue(s):** `#20785`
- **Related Entries:** [`zig-async-io-allocators-build-zon-package-graph.md`](../topics-concepts/zig-async-io-allocators-build-zon-package-graph.md), [`roc.md`](roc.md)
- **Last Updated:** `2026-12-21`
- **Next Refresh:** `2027-03-21`

## 1. Overview

Zig's content-addressed `build.zig.zon` package manager fetches dependencies over the network into `ZIG_GLOBAL_CACHE_DIR` by default, which conflicts with Nix's network-isolated build sandbox. Tooling such as **`zon2nix`** and **`zig2nix`** translates `build.zig.zon` manifests into Nix fixed-output derivations (`fetchurl`/`linkFarm`) passed to `zig build --system <pkg-dir>` for 100% hermetic, cacheable builds ([Zig Build System Docs](https://ziglang.org/documentation/master/build.html)).

## 2. Architecture / Mechanics (Starter Summary)

- **Workflow**: Parse `build.zig.zon` URLs and hashes → generate a Nix lockfile (`build.zig.zon.nix`) → assemble a read-only package directory matching Zig's `p/<hash>` layout → invoke `zig build --system "$pkgDir" --prefix "$out"` with `ZIG_GLOBAL_CACHE_DIR="$TMPDIR/zig-cache"`.
- **Pending deep research**: Handling nested transitive `build.zig.zon` files, lazy dependencies, nixpkgs `zig.hook` native support vs. `zig2nix` flake overlays, and caching Roc's Zig rewrite in Cloudflare R2.

## 3. Related Entities & Relevance to `developing-today/code`

- Pairs directly with [`zig-async-io-allocators-build-zon-package-graph.md`](../topics-concepts/zig-async-io-allocators-build-zon-package-graph.md) for hermetic Nix CI builds of Zig and Roc toolchains.

## 4. Primary Citations & Links

- [Zig Build System Documentation — ziglang.org](https://ziglang.org/documentation/master/build.html)
- [Zig Build System Guide — ziglang.org](https://ziglang.org/learn/build-system/)
