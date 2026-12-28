# Jujutsu (`jj`) 0.35.0–0.48.0 (2025–2026): Operation-Log Concurrency, First-Class Conflicts, Google GA, SHA-256 Interop, and Multi-Agent Workspaces for `developing-today/code` & `id`

- **Catalog lane**: Decentralization & Protocols (`research-library-lane2`)
- **Batch**: `research-library-lane2-b152-v1`
- **Researched**: 2026-12-28
- **Tracking references**: `Refs #20785`
- **Status**: Living research catalog entry (2025–2026 verified baseline; current release: **`0.48.0`**, Dec 3, 2026)

## Executive Summary

Across its monthly release cadence from `0.35.0` (November 5, 2025) through **`0.48.0`** (December 3, 2026) ([jj-vcs/jj Releases](https://github.com/jj-vcs/jj/releases), [Jujutsu Changelog](https://docs.jj-vcs.dev/latest/changelog/)), **Jujutsu (`jj`)**—a Rust-based, Git-compatible decentralized version control system—crossed a major production milestone: at **JJ Con 2026** in Lisbon (October 2026), Emily Shaffer reported that `jj` had reached **General Availability (GA) for developers inside Google**, accompanied by open-source prototypes for a FUSE virtual filesystem (`jj-vcs/jj-vfs-poc`), an open-source commit cloud (`jj-vcs/jj-commit-cloud-poc`), and AI-contribution metadata tracking across rebases ([GitButler JJ Con 2026 Recap](https://blog.gitbutler.com/jj-con-2026-talks)).

For **`developing-today/code`** (multi-lane autonomous patch producers, `id`, `Fleet`, and `Launchpad`), `jj` is both a practical developer VCS and a local-first distributed-state blueprint:

1. **Operation log + views as a local-first CRDT-like concurrency model**: Every repository mutation appends to an immutable operation log (`jj op log`), and concurrent operations merge automatically at the view level—enabling deterministic `jj undo`, safe concurrent workspaces, and multi-agent integration workspaces without file-level index locks.
2. **First-class conflict objects eliminate halted rebases**: Unlike Git, `jj` represents merge conflicts algebraically inside commit trees rather than aborting rebases in an intermediate working-tree state. Downstream rebases continue cleanly, and conflicts can be resolved later (or by another agent/developer) while preserving stable **Change IDs** and predecessor links.
3. **Git 3.0 / SHA-256 readiness with one key caveat**: `jj 0.48.0` auto-detects remote SHA-1 vs. SHA-256 object formats on `jj git clone` (`#3813`) ahead of Git `2.98` (Dec 2026) and Git `3.0` (Apr 2027) ([LWN](https://lwn.net/Articles/1094575/)), but still rejects Git repositories using the `reftable` reference storage backend explicitly rather than corrupting `.jj`.

## 1. Architecture & Core Local-First Primitives

Jujutsu separates **repository state** into three orthogonal layers implemented in Rust (`jj-lib` and `jj-cli`, renamed from `jujutsu-lib`/`jujutsu`):

- **Working-copy-as-a-commit (`@`)**: Every working copy is automatically snapshotted as an ordinary commit (`jj util snapshot`, replacing the removed `jj debug snapshot`). There is no Git staging area (`index`) to desynchronize.
- **Stable Change IDs + Predecessor Graph**: While commit hashes change on every rewrite/rebase, each logical change retains a stable Change ID and predecessor chain (`jj evolog`), allowing review tools and multi-agent lanes to track a patch across rebases.
- **Algebraic First-Class Conflicts**: Tree-level conflicts are stored as structured conflict terms in the commit object itself. In `0.48.0`, file-vs-directory conflicts where one side's terms cancel out are simplified cleanly into either a file conflict (with conflict markers) or a directory with conflicted child paths ([jj-vcs/jj Releases](https://github.com/jj-vcs/jj/releases)).
- **Immutable Operation Log (`jj op log`)**: Every command writes an operation object referencing a repository view (heads, bookmarks, working-copy commits). Concurrent writes (e.g., two agents or a synced Dropbox/commit-cloud folder) create sibling operations whose views merge cleanly without lockfiles.

## 2. 2025–2026 Release Milestones (`0.35.0` → `0.48.0`)

Jujutsu ships on a predictable first-Wednesday monthly cadence ([mise versions](https://mise-versions.jdx.dev/tools/jujutsu), [Jujutsu Changelog](https://docs.jj-vcs.dev/latest/changelog/)):

| Release | Date | Key Capabilities & Breaking Changes | Primary Source |
| :--- | :--- | :--- | :--- |
| **`0.35.0` – `0.40.0`** | Nov 2025 – Apr 2026 | Steady stabilization of `jj-lib` / `jj-cli`, colocated Git interop, `gitoxide` (`gix`) migration milestones, and deprecation of `jj debug snapshot` (`0.39.0`) | [Jujutsu Changelog](https://docs.jj-vcs.dev/latest/changelog/) |
| **`0.46.0`** | Oct 7, 2026 | Expanded colocated workspace support; aligned with JJ Con 2026 Lisbon GA announcement (`jj-vfs-poc`, `jj-commit-cloud-poc`) | [Jujutsu Changelog](https://docs.jj-vcs.dev/latest/changelog/), [GitButler](https://blog.gitbutler.com/jj-con-2026-talks) |
| **`0.47.0` / `0.47.1`** | Nov 4, 2026 | Replaced boolean `git.sign-on-push` with revset-based `revsets.git-sign-on-push` (default `none()`, migrates `true` to `~signed() & mine()`); `0.47.1` fixed a Linux build dependency error | [SourceForge Mirror v0.47.1](https://sourceforge.net/projects/jujutsu-vcs.mirror/files/v0.47.1/) |
| **`0.48.0`** | Dec 3, 2026 | `jj bookmark set`/`move` now allow backwards/sideways moves with a warning (`--allow-backwards` deprecated `#8808`); `jj workspace add` bases new workspaces on `heads(::@ & immutable())`; `jj git clone` auto-detects remote SHA-1/SHA-256 (`#3813`); `git.confirm-before-push`; `jj git push` validates immutable commits (empty descriptions, missing author/committer, conflicts, `git.private-commits`); `jj interdiff` multi-revision revsets (`#8281`); `jj run --keep-changes`; colocated `--ignore-working-copy` / `--at-op` no longer mutate Git `HEAD`/refs; explicit error on unsupported Git `reftable` backend | [jj-vcs/jj Releases](https://github.com/jj-vcs/jj/releases), [Arch Linux `0.48.0-1`](https://archlinux.org/packages/extra/x86_64/jujutsu/) |

## 3. Design Trade-Offs, Failure Modes & Interop Traps

| Trade-Off / Failure Mode | Operational Impact | Mitigation |
| :--- | :--- | :--- |
| **Plain Git rebases strip `Change-Id` headers** | Updating a review from both `jj` and plain `git rebase`/`cherry-pick` can discard the Change-Id header ([GitButler JJ Con 2026](https://blog.gitbutler.com/jj-con-2026-talks)). | Standardize on `jj` for colocated rewrite workflows or enforce server-side Change-Id preservation. |
| **Unsupported Git `reftable` ref backend** | `jj 0.48.0` now fails fast when initializing or importing `HEAD` from a Git repo using `reftable` instead of leaving a broken `.jj` directory ([jj-vcs/jj Releases](https://github.com/jj-vcs/jj/releases)). | Keep colocated Git repos on the classic `files` ref backend until `jj` adds `reftable` support. |
| **Custom backends require custom `jj` builds** | Non-Git storage backends (e.g., cloud/object-store backends) currently require compiling a custom `jj` binary, leaving third-party community TUIs (`lazyjj`, `jj-fzf`) behind ([GitButler JJ Con 2026](https://blog.gitbutler.com/jj-con-2026-talks)). | Use the standard Git backend (`gix` + optional `git.subprocess = true`) when interoperating with GitHub, Radicle, or Nix flakes. |
| **Workspace add default shift in `0.48.0`** | `jj workspace add` now starts on `heads(::@ & immutable())` and fails if `@` is absent unless `revsets.workspace-add` is configured. | Set `revsets.workspace-add = "coalesce(heads(::present(@) & immutable()), trunk())"` in automation harnesses. |

## 4. Comparison: Jujutsu (`jj`) vs. Radicle, CRDTs (`Automerge`/`Loro`), and Git Patch-Series

- **vs. Radicle Heartwood (`1.10`)**: Radicle provides sovereign P2P Git replication, gossip seed nodes, and Collaborative Objects (COBs) for issues/patches, whereas `jj` is a local-first VCS engine and object/operation-log model that rides cleanly on top of a Git backend (including Radicle remotes).
- **vs. Document CRDTs (`Automerge 3.6`, `Loro 1.20`, `cr-sqlite`)**: Document CRDTs guarantee automatic convergence on fine-grained text/JSON/SQLite rows (note: `cr-sqlite` remained at `0.16.3` from Jan 2024 with minimal 2026 activity and ~2.5x insert overhead per [FAUN.dev](https://faun.dev/toolbox/cr-sqlite-vs-dqlite/)). `jj` instead applies CRDT-like lock-free merging to the **operation log / repository view** while preserving explicit, reviewable **first-class conflict objects** for source code—preventing silent semantic corruption in code merges.
- **Cross-Platform, Wasm & Android**: `jj` ships native musl/glibc Linux, macOS (`x86_64`/`arm64`), and Windows (`x86_64`/`arm64`) binaries (~10–12 MB compressed on [SourceForge](https://sourceforge.net/projects/jujutsu-vcs.mirror/files/v0.47.1/) and [conda-forge](https://anaconda.org/channels/conda-forge/packages/jujutsu/files)), with `jj-lib` embeddable in Rust developer tools. It is a native CLI/library rather than a browser/Wasm or Android UI crate, though `jj-commit-cloud-poc` points toward remote/thin-client workspace sync.

## 5. Concrete Relevance & Actionable Ideas for `developing-today/code`, `id`, and `Fleet`

1. **Multi-agent integration workspace pattern for `developing-today/code`**: `jj`'s combination of `jj workspace add` (one lightweight workspace per lane on top of `trunk()`), `--ignore-working-copy` / `--at-op` read-only snapshots, and first-class conflict objects directly solves the rebase-stall problem in multi-lane producer workflows—letting a merge-gate agent inspect cross-lane conflicts in an integration workspace without halting producer runs.
2. **Adopt `jj-lib`'s operation-log pattern for `id` workspace metadata**: For `id` and `Super` local-first state where silent CRDT auto-merge is dangerous (e.g., configuration schemas or code-like structured documents), pair an **append-only operation log** (for lock-free multi-device undo/sync) with **explicit first-class conflict records** instead of last-write-wins overwrites.
3. **Prepare for Git 3.0 / SHA-256 without adopting `reftable` prematurely**: Keep `developing-today/code` on the `files` ref backend so colocated `jj 0.48.0+` works cleanly, and leverage `jj 0.48.0`'s automatic SHA-1/SHA-256 remote detection (`#3813`) and `revsets.git-sign-on-push` for signed contributor pushes.

## Related Catalog Entries

- [Radicle Heartwood 1.2 to 1.10 (2025–2026): Sovereign P2P Git, COBs, IANA Port, and Garden](./radicle-heartwood-12-to-110-2025-2026-sovereign-p2p-git-cobs-iana-port-and-garden-2026.md)
- [Radicle 1.10 COBs & Seed Nodes vs. Drive Patch-Series for `developing-today/code` (Starter)](./radicle-110-cobs-and-seed-nodes-vs-drive-patch-series-for-code-starter.md)
- [Automerge 3.6, Repo 3.0 GA, Keyhive, Padme Zeroization, Keyline, Subduction, Hyper, Iroh 1.0, and Durable Objects (Dec 2026)](./automerge-36-repo-30-ga-keyhive-padme-zeroization-keyline-subduction-hyper-iroh-10-and-durable-objects-dec-2026.md)
- [Loro CRDT & Diamond Types (Late 2026 Refresh)](./loro-crdt-and-diamond-types-late-2026-refresh.md)
- [Fireproof: Local-First Encrypted Prolly Tree, Merkle Clock, CAR DB, and Cloudflare Sync vs. Automerge, Evolu, and Iroh](./fireproof-local-first-encrypted-prolly-tree-merkle-clock-car-db-and-cloudflare-sync-vs-automerge-evolu-and-iroh-2026.md)
- [Iroh 1.0 (June 2026): Wire & API Stability, QNT NAT Traversal, and Modular Protocols](./iroh-1-0-june-2026-wire-api-stability-qnt-nat-traversal-and-modular-protocols-2026.md)
