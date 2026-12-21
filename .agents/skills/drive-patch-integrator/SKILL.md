---
name: drive-patch-integrator
description: Integrator workflow for auditing, deduplicating, testing, merging, and archiving Google Drive patch series for developing-today/code, including formula-safe tracking Sheet updates and Epic #20785 maintenance. Use when processing Drive published/ patch batches, running scripts/drive_patch_tools.py, or syncing the Drive Patch Inventory Sheet.
---

# Drive Patch Integrator

Complements the producer-side `gdrive-patch-pr-series` skill.

## Canonical IDs

- `published/`: `1TnBd3TDVcdh_J0qW9lKs1Ge3ZwaJKPgX`
- `published/landed/`: `1y76qyhTzQhU_SbAQu5JiK9ynIIojqJu3`
- `published/superseded/`: `17MjwOPQMoosxtanzQZAdjxp7ZOEqmAVm`
- `claims/`: `1rmidf1XpXF5CurWs083QxFfWWL93gjFm`
- Inventory Sheet: `1Nt3NcbIgpsjPsOHOC1UAJJxxB-4P8PrC045BAddBIHE`

## 1. Exact `gdrive` CLI Flags

- List all entries (auto-paginated): `gdrive readonly ls <FOLDER_ID> --max 0 --json`
- Download binary (`.patch`, `MANIFEST.json`, `SHA256SUMS`): `gdrive readonly download <FILE_ID> -o <OUT_PATH>`
- Export Google Docs fallback (`HTTP 403 fileNotDownloadable`): use `--format md` for markdown docs, or `--format txt` for plain-text `SHA256SUMS` / `MANIFEST.json` files
- Upload stop/rotation beacon to `claims/`: `gdrive mutate upload <FILE> --parent 1rmidf1XpXF5CurWs083QxFfWWL93gjFm --mime-type text/markdown --json`
- Never modify `.patch` bytes in `published/`.

## 2. Audit, Dedupe & Batch

Use `scripts/drive_patch_tools.py` (unit tests: `python3 -m unittest scripts/test_drive_patch_tools.py -v`):

- `audit-patch <folder>` — checks UTF-8 BOM, hunk counts, Rust 2024 `gen` keyword, clippy deny list, `MANIFEST.json`/`SHA256SUMS`.
- `dedupe --repo-root . <folder>` — checks normalized slugs, `doc/` directories, and canonical source URLs (including indented bullet lists under `- **Primary Sources**:`). Verify partial-slug hits manually when a TS file shares a stem with a Rust test (e.g., `hosted-worker/src/admission-gate.ts` vs `id-core/tests/admission_gate.rs`).
- Batch chronologically (`b001` → `bNNN`) and group by stack (Python, `hosted-worker` TS, Rust crate tests, Android Java, Roc, `#21513` research docs).

## 3. Stack-Specific Verification (Never Merge Unverified Code)

- **Rust (`pkgs/id` or `pkgs/fleet`, pinned `1.99.1`)**: Always run from `Cwd: pkgs/id` or `Cwd: pkgs/fleet` with `CARGO_INCREMENTAL=0`, strictly **one Cargo process at a time**. Enforce `running N > 0` and `0 failed`. If a test/compile fails in an untouched file, verify `git diff origin/main -- <file>` is empty before blaming a patch, note baseline drift in the tracking issue, and run targeted tests for every touched module. After `pkgs/id` test/module changes, run `.github/scripts/check-rust-module-reach.sh . pkgs/id`. If a crypto/key fixture fails parsing, check the crate's own unit test fixture (e.g., Ed25519 `"01".repeat(32)` rather than `"02".repeat(32)`).
- **`pkgs/id/hosted-worker` (Node 22 TS)**: `cd pkgs/id/hosted-worker && npm test`.
- **Android Java (`pkgs/id/android/`, `minSdk = 26`)**:
  - Avoid Java 9+ / API 30+ APIs (`Set.of`, `Map.of`, `List.of`) because `build.gradle.kts` sets `minSdk = 26` with no core library desugaring. Use `Collections.unmodifiableSet(new HashSet<>(Arrays.asList(...)))` or `Collections.unmodifiableMap(...)`.
  - Compile pure classes with `javac --release 17 -encoding UTF-8 -cp /opt/android-sdk/platforms/android-35/android.jar:/usr/share/gradle-8.8/lib/junit-4.13.2.jar:/usr/share/gradle-8.8/lib/hamcrest-core-1.3.jar` (matching `JavaVersion.VERSION_17` in `build.gradle.kts`; `--release 8` rejects records, switch rules, and pattern-matching `instanceof`), while still statically rejecting `Set.of`/`Map.of`/`List.of`. Run JUnit4 tests via `org.junit.runner.JUnitCore`, and run `main()`-based fixtures such as `NdefUriDecoderFixtureTest` via `bash pkgs/id/android/check-android-shell.sh`. Split `androidx.*`, `com.google.*`, `R.*`, Kotlin/JNI, and `org.json`-stub-dependent classes onto a CI-gated Draft PR when Gradle caches are absent offline.
- **Roc (`*.roc`) / Go `1.27.4` (`pkgs/mcpx`)**: If the required compiler is absent locally, open a PR clearly marked CI-gated — do not merge unverified code.
- **Research supplements (`doc/*_research_supplement-*/`)**: Run `python3 scripts/research_workflow.py check --repo-root .` (`"ok": true`), `python3 scripts/docs-check/check_books.py --book id --strict-no-baseline` (`0 errors`), and `python3 -m unittest discover -s scripts/docs-check/tests -v`.
- Always quote bash heredoc delimiters (`cat <<'PY' > ...`) so markdown backticks are never evaluated by bash.

## 4. Commit, Merge & Archive

- On shallow clones, fetch named branches with explicit refspecs (`git fetch origin +refs/heads/<branch>:refs/remotes/origin/<branch>`). Avoid `git merge origin/main` across shallow histories (`refusing to merge unrelated histories`); branch fresh off `origin/main` and replay or check out only the scoped files/patches.
- Conventional Commit subject `<= 89` chars with valid `.conform.yaml` scope (e.g. `id`, `repo`, `mcpx`, `rust`, `web`, `e2e`, `graph`, `inventory` — **never** `research` or `fleet`), `-s` DCO sign-off.
- Merge via REST: `gh api -X PUT repos/developing-today/code/pulls/<N>/merge -f merge_method=merge` (never squash).
- Clean up remote branch with `check=False` (merged head branches auto-delete).
- Archive folders using `scripts/drive_patch_tools.py archive --disposition-json <file>` (dry-run by default; pass `--execute` only after verifying `git merge-base --is-ancestor`).

## 5. Formula-Safe Sheet Sync & Epic `#20785`

1. Read live formulas: `gsheets readonly read <SHEET_ID> "<range>" --value-render-option FORMULA --json`.
2. Wrap each sheet's raw 2D row array into `{"<Sheet Name>": [[...], ...]}` (do **not** convert to an A1 cell-key dict, which causes `KeyError` in `check_sheet_ops_against_formulas`), then validate: `python3 scripts/drive_patch_tools.py check-sheet-ops --formulas-json <grid.json> --ops-json <ops.json> --json`.
3. Use `"op": "append"` on `'Actionable Inventory'!A1:L1` to grow rows past existing grid limits.
4. Execute `gsheets mutate batch <SHEET_ID> -f <ops.json> --json`.
5. Read back values **and** formulas and assert zero `#REF!`, `#ERROR!`, `#VALUE!`, `#NAME?`, `#DIV/0!`, or `#N/A`.
6. Never close `#18437` or `#20785`; when updating `#20785`, preserve `## Astra 2026-12 backlog sweep — Focus Waves` verbatim.
