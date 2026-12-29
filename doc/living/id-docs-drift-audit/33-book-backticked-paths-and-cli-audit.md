# ID Docs Drift Audit — Slice 33: Backticked File Paths & CLI Subcommand Surface

- **Snapshot commit**: `5f5ee18475e1238597a786d404ac844640f93028`
- **Generated (UTC)**: `2026-12-19T12:41:00Z`
- **Tracking**: Refs #27633 (parent epic #27623), Refs #20785, Refs #20792
- **Producer verification**: `compiled_by_producer: false` (`statically_audited_only`)

> **Status update (2026-12-27 at `3a143261a7`)**: Re-audited against `main` since the `5f5ee18475` snapshot:
>
> - **`BP-01` & `BP-02` remediated**: `pkgs/id/book/plans/launchpad-platform.md:15` now references `pkgs/id-explorer/scripts/launchpad-publish.mjs`, and `pkgs/id/book/plans/index.md` no longer contains the stale `pkgs/id/crates/id-preservation` path.
> - **Scope & line shifts**: `pkgs/id/book/` now contains **145** `.md` files (up from 143), and `pub enum Command` in `pkgs/id/crates/id-cli/src/cli/mod.rs` is now at line **828** (shifted from line 802).

## Coverage Statement

- **Audited scope**: All **143** `.md` files under `pkgs/id/book/` scanned for backticked concrete repository paths under `pkgs/id/`, `crates/`, `contract/`, `hosted-worker/`, `android/`, `scripts/`, `book/`, `doc/` (excluding placeholders containing `<`, `>`, `*`, `{`, `}`, `...`), plus `id-cli` top-level `Command` enum check (`pkgs/id/crates/id-cli/src/cli/mod.rs:802`).
- **Missing concrete backticked path candidates**: `9` total (`2` genuine stale/wrong paths, `3` build artifacts, `4` deliberate historical/refactor citations).
- After Slices 31–33, all 3 bounded checklist items in #27633 are audited.

## Backticked Path Verification Matrix

| ID      | Doc `file:line`                                    | Backticked Path                                          | Status on Disk                                                                                                         | Verdict                | Disposition                                                      |
| ------- | -------------------------------------------------- | -------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------- | ---------------------- | ---------------------------------------------------------------- |
| `BP-01` | `pkgs/id/book/plans/launchpad-platform.md:15`      | `` `scripts/launchpad-publish.mjs` ``                    | Does not exist at repo root or `pkgs/id/scripts/`; actual path is **`pkgs/id-explorer/scripts/launchpad-publish.mjs`** | **drifted**            | Update path to `pkgs/id-explorer/scripts/launchpad-publish.mjs`. |
| `BP-02` | `pkgs/id/book/plans/index.md:29`                   | `` `pkgs/id/crates/id-preservation` ``                   | Does not exist; actual directory is **`pkgs/id/preservation/`**                                                        | **drifted**            | Update path to `pkgs/id/preservation/`.                          |
| `BP-03` | `pkgs/id/book/development/app-development.md:327`  | `` `pkgs/id/target/debug/id` ``                          | Unbuilt cargo output path                                                                                              | **holds (artifact)**   | Build output, expected absent in clean checkout.                 |
| `BP-04` | `pkgs/id/book/reference/app-witnesses.md:276`      | `` `pkgs/id/apps/qotd/stdio/qotd-stdio` ``               | Unbuilt app artifact ("after `bash .../build.sh`")                                                                     | **holds (artifact)**   | Expected absent until built.                                     |
| `BP-05` | `pkgs/id/book/reference/app-witnesses.md:277`      | `` `pkgs/id/apps/tic-tac-toe/stdio/tic-tac-toe-stdio` `` | Unbuilt app artifact ("after `bash .../build.sh`")                                                                     | **holds (artifact)**   | Expected absent until built.                                     |
| `BP-06` | `pkgs/id/book/design/foundations.md:54`            | `` `pkgs/id/src/web/markdown.rs` ``                      | Historical pre-split path cited in record summary                                                                      | **holds (historical)** | Deliberate historical reference; no edit needed.                 |
| `BP-07` | `pkgs/id/book/design/roadmap-and-issue-map.md:102` | `` `pkgs/id/src/web/markdown.rs` ``                      | Historical pre-split path in refactor-record row 321                                                                   | **holds (historical)** | Deliberate historical reference.                                 |
| `BP-08` | `pkgs/id/book/library/guests-and-shells.md:30`     | `` `pkgs/id/src/sandbox.rs` ``                           | Explicitly discussing legacy doc disagreement                                                                          | **holds (historical)** | Deliberate citation.                                             |
| `BP-09` | `pkgs/id/book/reference/worker-poc.md:17`          | `` `pkgs/id/src/sandbox.rs` ``                           | Historical PoC measurement context                                                                                     | **holds (historical)** | Deliberate citation.                                             |

## Top-Level CLI `Command` Enum Check

| ID       | Doc `file:line`                                | Claim                                                                                                                        | Code `file:line`                                                                                                                                                                                                                                                                                         | Verdict                 | Notes                                                                                                                                                                             |
| -------- | ---------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ----------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `CLI-01` | `pkgs/id/book/research/surface-coverage.md:11` | `176` canonical variants across `20` command enums (`39 top-level variants and nested command groups`, recounted 2026-12-03) | `pkgs/id/crates/id-cli/src/cli/mod.rs:802` (`pub enum Command`) has **19** direct top-level variants: `Graph`, `Serve`, `Publications`, `Tag`, `World`, `Join`, `Share`, `Gallery`, `Registry`, `ShellListing`, `MatchAudit`, `Walk`, `Host`, `Mcp`, `Delegate`, `Revoke`, `Nav`, `MigrateTags`, `Setup` | **needs clarification** | Doc mixes top-level variants with nested subcommand groups under "39 top-level variants and nested command groups"; `pub enum Command` itself holds 19 direct top-level variants. |

## Re-runnable Verification Method

- `ls pkgs/id-explorer/scripts/launchpad-publish.mjs`
- `test -d pkgs/id/preservation && echo OK`
- `python3 scripts/docs-check/check_books.py --book id --strict-no-baseline`
- `python3 -m unittest discover -s scripts/docs-check/tests -v`
