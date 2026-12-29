# Astral's Rust Python Toolchain (2025–2026): `ty` 1.0 GA Type Checker & LSP, `uv` 0.13.17, PEP 751 `pylock.toml` vs. `uv.lock`, and `PyO3`/Nix/CI Integration for `developing-today/code` (2026)

- **Catalog Lane**: Languages, Apps & Runtimes (`doc/living/research-catalog/languages-apps-runtimes/`)
- **Research Date**: 2026-12-27
- **Status**: Living Research Reference (`Refs #20785`)
- **Primary Targets**: `developing-today/code` Python helper scripts, benchmarking harnesses, `PyO3` 0.28–0.30 Rust/Python bindings, Nix + Cloudflare R2 CI pipelines
- **Related Catalog Reports**:
  - [`PyO3` 0.28–0.30.1: Windows `raw-dylib`, Free-Threaded Python 3.15 & `abi3` Soundness](./pyo3-028-to-0301-2026-windows-raw-dylib-linking-free-threaded-python-315-abi3-soundness-and-rustsec-fixes-2026.md)
  - [Nix, Lix & Cloudflare R2 Binary Cache (2026)](./nix-lix-and-cloudflare-r2-binary-cache-2026.md)
  - [`crane` 0.21–0.24.0: Nix Incremental Rust Builds & R2 Cache](./crane-021-to-0240-2025-2026-nix-incremental-rust-builds-builddepsonly-use-zstd-cross-toolchain-and-hakari-r2-cache-for-developing-today-code-2026.md)
  - [`sccache` 0.20–0.22 (Dec 2026): Proc-Macro Caching, ThinLTO & Cloudflare R2](./sccache-020-to-022-dec-2026-rust-proc-macro-caching-thinlto-git-worktrees-and-cloudflare-r2-nix-builds-2026.md)
  - [Layered Rust Supply-Chain CI: `cargo-deny` 0.22.3, `cargo-vet` & `cargo-auditable`](./layered-rust-supply-chain-ci-cargo-deny-0223-selective-cargo-vet-and-cargo-auditable-for-developing-today-code-2026.md)
  - [TypeScript 7 Native Go Compiler & 7.1 Beta API (2026)](./typescript-7-native-go-compiler-and-71-beta-api-2026.md)

## 1. Executive Summary & Architectural Decision Matrix

By December 2026, Astral's Rust-native Python toolchain completed its full vertical stack—pairing **`uv` `0.13.17`** (package/project/Python manager, Dec 17, 2026) and **Ruff** (linter/formatter) with **`ty` `1.0` GA** (Dec 1, 2026), an MIT-licensed, Rust-native Python type checker and full Language Server Protocol (LSP) engine. This mirrors the broader 2026 trend documented in our [TypeScript 7 native Go compiler report](./typescript-7-native-go-compiler-and-71-beta-api-2026.md): replacing slow interpreted developer tooling with compiled, incremental, cross-platform binaries.

For `developing-today/code`, Python is a secondary automation, data, and `PyO3` FFI language rather than a primary production runtime—meaning zero-friction reproducibility, fast CI gates, and clean Nix/R2 cache behavior matter far more than legacy `pip`/`poetry`/`mypy` ecosystem conventions.

| Dimension                                             | Astral `ty` 1.0 GA (Dec 2026)                                                                     | `Pyright` / `Pylance`                                 | `mypy`                                 | Meta `Pyrefly`                    |
| :---------------------------------------------------- | :------------------------------------------------------------------------------------------------ | :---------------------------------------------------- | :------------------------------------- | :-------------------------------- |
| **Implementation & License**                          | **Pure Rust, MIT** (CLI + full LSP + browser/Wasm capable)                                        | TypeScript/Node.js (Pyright MIT; Pylance proprietary) | Python / mypyc (MIT)                   | Rust (MIT)                        |
| **Cold Check Performance (Vendor Benchmarks)**        | **10x–60x faster** than `mypy`/`Pyright` (`home-assistant`: **2.19s** vs. `mypy` **45.66s**)      | Baseline (~10x–60x slower than `ty` uncached)         | Slowest (`45.66s` on `home-assistant`) | Fast cold checks                  |
| **Incremental LSP Recompute (PyTorch on M4, Vendor)** | **4.7ms**                                                                                         | **386ms** (80x slower than `ty`)                      | Not a primary LSP                      | **2.38s** (500x slower than `ty`) |
| **Type System Highlights**                            | First-class intersection types, advanced narrowing, reachability analysis, multi-file diagnostics | Mature PEP coverage, VS Code Pylance coupling         | Plugin ecosystem (Django/SQLAlchemy)   | Fast Rust checker                 |
| **Best Fit in `developing-today/code`**               | **Default CI type gate & editor LSP (`uv tool install ty`)**                                      | Fallback if a third-party stub assumes Pyright quirks | Avoid for new scripts                  | Watch; slower incremental LSP     |

**Bottom-Line Recommendation**:

1. Standardize all Python tooling, test harnesses, and `PyO3` build environments in `developing-today/code` on **`uv` (`>= 0.13.17`) + `ruff` + `ty` (`>= 1.0`)**.
2. Commit **`uv.lock`** as the authoritative source of truth for multi-member Python workspaces and `uv run` workflows; treat **PEP 751 `pylock.toml`** strictly as an **interoperability export / resolver-free install artifact** (`uv export` -> `uv pip sync pylock.toml`) rather than a drop-in replacement for `uv.lock`.

## 2. `ty` 1.0 GA (Dec 1, 2026): Rust Type Checking & Incremental LSP Architecture

After entering public beta on December 16, 2025, Astral shipped **`ty` 1.0 GA on December 1, 2026** (with rapid post-1.0 fixes through Dec 17, 2026; [Astral `ty` Blog](https://astral.sh/blog/ty), [`astral-sh/ty` CHANGELOG](https://github.com/astral-sh/ty/blob/main/CHANGELOG.md), [pydevtools Review](https://pydevtools.com/blog/ty-beta/)).

- **Incremental Salsa-Style Recomputation**: Rather than re-analyzing full modules on every keystroke, `ty` tracks fine-grained dependencies so editing a load-bearing file in PyTorch recomputes diagnostics in **4.7ms** on Apple M4 (vendor-reported benchmark vs. 386ms for Pyright and 2.38s for Pyrefly).
- **Soundness & Ergonomics**: First-class intersection types, sophisticated reachability analysis, and multi-file diagnostic spans explain _why_ an inferred type narrowed or failed instead of emitting opaque single-line errors.
- **Open-Source LSP & Wasm Portability**: Unlike Microsoft's proprietary Pylance extension, `ty`'s full LSP (Go to Definition, Symbol Rename, Auto-Complete, diagnostics) is **MIT-licensed** and works identically across VS Code, Cursor, Neovim, and Emacs—and compiles to WebAssembly for browser playgrounds.
- **Note on Benchmarks**: The 10x–60x cold speedup, 2.19s `home-assistant` check, and 4.7ms PyTorch LSP latency are **Astral-published vendor benchmarks**; teams should verify cold/warm CI timings on their own `PyO3` `.pyi` stub trees before removing legacy checks.

## 3. `uv` `0.11` -> `0.13.17` (2026) & PEP 751 `pylock.toml` vs. `uv.lock`

### 3.1 `uv` `0.13.17` (Dec 17, 2026) Maturation

Through 2026 (`0.11.0` in Mar 2026, `0.12.0` in Jul 2026, `0.13.0` in Oct 2026, and **`0.13.17` on Dec 17, 2026**; [`astral-sh/uv` Releases](https://github.com/astral-sh/uv/releases), [`0.12.x` Changelog](https://github.com/astral-sh/uv/blob/main/changelogs/0.12.x.md)), `uv` focused heavily on correctness, security, and cross-platform reproducibility:

- **18 Prebuilt Release Targets**: Ships checksummed tarballs/zips (`sha256.sum` + `dist-manifest.json`) across macOS (`aarch64`/`x86_64`), Windows (`aarch64`/`x86_64`/`i686`), and Linux GNU + musl (`x86_64`, `aarch64`, `riscv64gc`, `ppc64le`, `s390x`, `armv7`, `arm`).
- **Large-Workspace & CI Hygiene**:
  - Streaming JSON output for `uv workspace metadata` (`#20990`, `--quiet` clean JSON `#20991`) prevents OOM spikes in monorepo tooling.
  - `--no-locked` and `--no-frozen` flags (`#21408`) allow single-invocation overrides when `UV_LOCKED=1` or `UV_FROZEN=1` is globally enforced in CI/dev shells.
  - Conflict-simplification speedups (`#21399`) and single-task buffered artifact hashing in `uv publish` (`#21389`).
  - Cross-platform resolution for Linux `s390x`, `ppc64le`, and `loongarch64` (`#21313`).

### 3.2 PEP 751 (`pylock.toml`) vs. `uv.lock`: Exact Technical Boundary

Accepted on March 31, 2025 ([`astral-sh/uv#12584`](https://github.com/astral-sh/uv/issues/12584), [PEP 751 Review](https://medium.com/techtofreedom/pep-751-review-the-new-standard-for-python-dependency-management-0ce704364801)), **PEP 751 (`pylock.toml`)** standardizes a resolver-free TOML lockfile carrying cryptographic hashes, upload timestamps, origin URLs, and extended PEP 508 `extras`/`dependency-groups` markers.

However, Astral explicitly documented **why `pylock.toml` does NOT replace `uv.lock`**:

- **Fixed Markers vs. Full Dependency Graph**: `pylock.toml` attaches a static marker expression to each package entry rather than recording the full directed dependency graph. Consequently, arbitrary graph entrypoints (such as `uv run -p <member>` installing a specific workspace member's transitive subset) and reliable incremental lock updates cannot be expressed solely in `pylock.toml`.
- **Practical Workflow**: Keep **`uv.lock`** committed in Git for day-to-day `uv sync`/`uv run` and Renovate updates; export **`pylock.toml`** (`uv export --format pylock.toml`) only when handing off a resolver-free, standards-compliant install manifest to non-`uv` installers, containers, or third-party scanners (`uv pip sync pylock.toml` / `uv pip install -r pylock.toml`).

## 4. `PyO3`, Nix & Cloudflare R2 CI Implications

- **Hermetic Nix Dev Shells vs. `uv`-Managed Pythons**: On NixOS and Nix-managed CI runners, `uv`'s default `python-build-standalone` downloads dynamically linked CPython binaries that can conflict with Nix's non-FHS dynamic linker unless patched or explicitly disabled (`UV_PYTHON_DOWNLOADS=never` + `--python $(which python3)`). Inside `developing-today/code` Nix flakes, pin CPython via Nixpkgs and use `uv` strictly for fast, locked virtualenv/wheel resolution (`UV_FROZEN=1`).
- **`PyO3` 0.28–0.30.1 Free-Threaded Testing**: Pair `uv` (for rapid isolated venv creation across Python 3.13/3.14/3.15t) with `ty check` on generated `.pyi` type stubs so ABI/signature drift between Rust `#[pyfunction]` exports and Python callers fails in milliseconds in CI.
- **Supply-Chain Parity**: Pair `uv.lock` cryptographic hashes + `UV_FROZEN=1` with our [layered Rust supply-chain CI (`cargo-deny` + `cargo-vet`)](./layered-rust-supply-chain-ci-cargo-deny-0223-selective-cargo-vet-and-cargo-auditable-for-developing-today-code-2026.md) so Python helper dependencies never become an unverified backdoor in CI runners.

## 5. Concrete Adoption Checklist for `developing-today/code`

1. **Standardize Python CI on `uv >= 0.13.17` + `ruff` + `ty >= 1.0`**: Replace any ad-hoc `pip install` or `mypy` steps in helper scripts and `PyO3` test suites with `UV_FROZEN=1 uv sync` and `ty check .`.
2. **Enforce Nix-First Python Discovery in Flakes**: Set `UV_PYTHON_DOWNLOADS=never` in Nix devShells so `uv` uses the hermetic Nix-provided interpreter rather than fetching unpatched standalone tarballs.
3. **Keep `uv.lock` Canonical & Export `pylock.toml` Only at External Boundaries**: Commit `uv.lock` in Git; generate PEP 751 `pylock.toml` via `uv export` only when an external container or non-`uv` consumer needs a standardized resolver-free lockfile.

## 6. Primary References

- [Astral Blog: `ty` — An Extremely Fast Python Type Checker and Language Server (Updated for `ty` 1.0 GA, Dec 1, 2026)](https://astral.sh/blog/ty) — `ty` 1.0 GA release date, MIT license, 10x–60x uncached speedup, and 4.7ms PyTorch M4 LSP benchmark vs. Pyright (386ms) and Pyrefly (2.38s).
- [`astral-sh/ty` CHANGELOG (Dec 17, 2026)](https://github.com/astral-sh/ty/blob/main/CHANGELOG.md) — Post-1.0 GA LSP responsiveness and diagnostic fixes.
- [pydevtools: `ty` Python Type Checker Overview](https://pydevtools.com/blog/ty-beta/) — `home-assistant` 2.19s vs. `mypy` 45.66s benchmark and LSP editor integration.
- [`astral-sh/uv` Releases (`v0.13.17`, Dec 17, 2026)](https://github.com/astral-sh/uv/releases) & [`0.12.x` Changelog](https://github.com/astral-sh/uv/blob/main/changelogs/0.12.x.md) — 18 prebuilt platforms, `dist-manifest.json`, `--no-locked`/`--no-frozen` (`#21408`), streaming `uv workspace metadata` (`#20990`), and cross-platform resolution (`#21313`).
- [`astral-sh/uv#12584`: Add Support for PEP 751 Lockfiles](https://github.com/astral-sh/uv/issues/12584) & [PEP 751 Review](https://medium.com/techtofreedom/pep-751-review-the-new-standard-for-python-dependency-management-0ce704364801) — Exact technical trade-offs between PEP 751 `pylock.toml` (fixed markers, resolver-free export/install) and `uv.lock` (full workspace dependency graph).
