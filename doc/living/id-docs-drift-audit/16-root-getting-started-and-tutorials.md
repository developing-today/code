# ID Docs Drift Audit — Slice 16: Root, Getting Started & Tutorials

- **Snapshot commit**: `201fb89c276ddcc94de54f8d4d69c98b00cf8ffa`
- **Generated (UTC)**: `2026-12-10T04:22:43Z`
- **Tracking**: Refs #20792, Refs #18437, Refs #20785
- **Producer verification**: `compiled_by_producer: false` (`statically_audited_only`)

## Coverage Statement

- **Audited docs**: `pkgs/id/book/index.md`, `pkgs/id/book/SUMMARY.md`, `pkgs/id/book/getting-started/installation.md`, `pkgs/id/book/getting-started/quickstart.md`, `pkgs/id/book/getting-started/shape.md`, `pkgs/id/book/tutorials/edit-together.md`, `pkgs/id/book/tutorials/join-a-world.md`, `pkgs/id/book/tutorials/organise-with-tags.md`, `pkgs/id/book/tutorials/share-a-file.md`
- **Total checkable behavioural/structural claims extracted**: 12
- **Verdicts**: `6` holds | `6` drifted | `0` unverifiable

## Claim Verification Matrix

| ID | Doc `file:line` | Claim summary | Code `file:line` (symbol) | Verdict | Disposition / Notes |
| --- | --- | --- | --- | --- | --- |
| `RGT-01` | `pkgs/id/book/SUMMARY.md:1-165` | All markdown chapter links in `SUMMARY.md` resolve to existing files in `pkgs/id/book/`, with no orphan chapters | `pkgs/id/book/ (128 unique `.md` links checked against directory tree)` | **holds** | Exact match: 128 unique `.md` links, 0 missing files, 0 orphan `.md` files. |
| `RGT-02` | `pkgs/id/book/index.md:33` | `pkgs/id/` is a Rust workspace of 28 packages — the root `id` crate plus 27 crates under `pkgs/id/crates/` | `pkgs/id/Cargo.toml:23-54 (`[workspace] members`)` | **drifted** | fix doc: workspace now has 31 packages (root `id` + 29 crates under `crates/` + `firmware`). |
| `RGT-03` | `pkgs/id/book/index.md:67` | Names `id` and a second binary `id-native-shell` without mentioning `id-tui-shell` | `pkgs/id/crates/id-native-shell/Cargo.toml:2; `pkgs/id/crates/id-tui-shell/Cargo.toml:2`` | **drifted** | fix doc: workspace also ships `id-tui-shell` (plus auxiliary binaries in `id-bevy-presenter` and `id-import-atproto`). |
| `RGT-04` | `pkgs/id/book/getting-started/installation.md:17` | The dev shell provides Rust `1.99.1` | `pkgs/id/rust-toolchain.toml:20 (`channel = "1.99.1"`); `pkgs/id/flake.nix:767`` | **holds** | Exact match: pinned toolchain channel is `1.99.1` (note `Cargo.toml:5` MSRV `rust-version = "1.96"`). |
| `RGT-05` | `pkgs/id/book/getting-started/installation.md:63,147` | Default Cargo features are `default = [world-state, sandbox-exec]`, and the serve lock file is `.iroh-serve.lock` | `pkgs/id/Cargo.toml:93 (`default`); `pkgs/id/crates/id-cli/src/cli/mod.rs:204`` | **holds** | Exact match on both default feature list and `.iroh-serve.lock` filename. |
| `RGT-06` | `pkgs/id/book/getting-started/quickstart.md:83` | `tag` has aliases `label` and `link`, and `tag set` has alias `add` | `pkgs/id/crates/id-cli/src/cli/mod.rs:1498; `pkgs/id/crates/id-cli/src/cli/tag.rs:25-26`` | **holds** | Exact match: `aliases = ["label", "link"]` on `Command::Tag` and `alias = "add"` on `TagCommand::Set`. |
| `RGT-07` | `pkgs/id/book/getting-started/shape.md:9,11` | `pkgs/id/` is a workspace of 28 packages with 22 default members (root plus 21 crates) | `pkgs/id/Cargo.toml:23-85 (`members`, `default-members`)` | **drifted** | fix doc: workspace has 31 packages (root + 30 listed members) and 24 `default-members`. |
| `RGT-08` | `pkgs/id/book/getting-started/shape.md:19` | `pkgs/id/src/` holds 37 modules of first-party code | `pkgs/id/src/lib.rs:209-318 (`pub mod` declarations)` | **drifted** | fix doc: `pkgs/id/src/lib.rs` currently declares 40 `pub mod` modules. |
| `RGT-09` | `pkgs/id/book/getting-started/shape.md:51-52` | The CLI has 40 top-level commands | `pkgs/id/crates/id-cli/src/cli/mod.rs:760 (`pub enum Command`)` | **drifted** | fix doc: `Command` enum currently has 44 top-level variants. |
| `RGT-10` | `pkgs/id/book/getting-started/shape.md:89` | `pkgs/id/contract/shell-contract.v1.json` is contract `id-shell`, version 1, revision 22 | `pkgs/id/contract/shell-contract.v1.json:2-4 (`"revision": 25`)` | **drifted** | fix doc: shell contract is now at revision 25 (drifted by 3 revisions). |
| `RGT-11` | `pkgs/id/book/getting-started/shape.md:70-71,147-148` | `id serve --web` defaults to `127.0.0.1:3000`; world host defaults to 256 open worlds, 1024 sessions, and 1000-event checkpoint interval | `pkgs/id/crates/id-cli/src/cli/mod.rs:442,508,604-611 (`ServeArgs`)` | **holds** | Exact match on bind `127.0.0.1`, port `3000`, `world_checkpoint_every = 1000`, `world_max_open = 256`, `world_max_sessions = 1024`. |
| `RGT-12` | `pkgs/id/book/tutorials/edit-together.md:66; `join-a-world.md:36,82`; `organise-with-tags.md:17,53`; `share-a-file.md:39,52`` | Tutorial CLI commands and feature defaults (`world-state`, `sandbox-exec`, `serve --world`, `tag set`/`del`, `get <NODE_ID>`) match shipped CLI | `pkgs/id/Cargo.toml:93; `pkgs/id/crates/id-cli/src/cli/mod.rs:561-568`; `tag.rs:26,53`` | **holds** | Exact match across all four tutorial chapters. |

## Re-runnable Verification Method

```bash
grep -n 'members\|default-members\|default =' pkgs/id/Cargo.toml
grep -c '^pub mod ' pkgs/id/src/lib.rs
grep -n '"revision"' pkgs/id/contract/shell-contract.v1.json
grep -n 'default_value = "3000"\|default_value = "127.0.0.1"\|world_max_open\|world_max_sessions' pkgs/id/crates/id-cli/src/cli/mod.rs
```

## Notes

- `SUMMARY.md` link integrity holds cleanly across all 128 chapters (0 missing, 0 orphans).
- Workspace size (`28` vs `31`), default members (`22` vs `24`), root module count (`37` vs `40`), CLI top-level count (`40` vs `44`), binary list (missing `id-tui-shell`), and shell contract revision (`22` vs `25`) have drifted in `index.md` and `getting-started/shape.md`.
