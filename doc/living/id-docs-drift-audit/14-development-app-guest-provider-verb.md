# ID Docs Drift Audit — Development: App, Guest, Provider & Verb Guides (Slice 14)

- **Snapshot commit**: `201fb89c276ddcc94de54f8d4d69c98b00cf8ffa`
- **Generated (UTC)**: `2026-12-10T03:58:47Z`
- **Tracking**: Refs #20792, Refs #18437, Refs #20785
- **Producer verification**: `compiled_by_producer: false` (`statically_audited_only`)

> **Status update (`74fbded991`, 2026-12-28 UTC):** Re-audited statically against `74fbded991d9f227185cb30f2213c80dd912d461` (`compiled_by_producer: false`). Both prior drifts (`EXT-02`, `EXT-04`) have been resolved in the book docs: `pkgs/id/book/development/add-a-provider.md:40-41` no longer hardcodes revision 22 and defers to `../concepts/shells.md`, while `pkgs/id/contract/shell-contract.v1.json:4` has advanced to `"revision": 30` (up from `25` at `201fb89c27`); `pkgs/id/book/development/add-a-verb.md:7` now explicitly lists `id-tui-shell` (`crates/id-tui-shell/src/main.rs`) alongside `id-native-shell`, `id-bevy-presenter`, and `id-import-atproto`. `EXT-01` (`examples/roc-world/package.roc`, `apps/qotd/`), `EXT-03` (`provider_file_read_e2e.rs`), `EXT-05` (`id-cli/src/cli/`, `id-cli/src/commands/`), and `EXT-06` (`id-caps/src/cap_class.rs`) still hold.

## Coverage Statement

- **Audited docs**: `pkgs/id/book/development/app-development.md`, `pkgs/id/book/development/add-a-guest.md`, `pkgs/id/book/development/add-a-provider.md`, `pkgs/id/book/development/add-a-verb.md`
- **Total checkable behavioural/structural claims extracted**: 6
- **Verdicts**: `4` holds | `2` drifted | `0` unverifiable

## Claim Verification Matrix

| ID       | Doc `file:line`                                    | Claim summary                                                                                                                         | Code `file:line` (symbol)                                                              | Verdict     | Disposition / Notes                                                                      |
| -------- | -------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------- | ----------- | ---------------------------------------------------------------------------------------- |
| `EXT-01` | `pkgs/id/book/development/add-a-guest.md:50-53,75` | Shared Roc platform lives in `examples/roc-world/` with `package.roc`, and `apps/qotd/` is the smallest packaged split-layout example | `pkgs/id/examples/roc-world/package.roc; `pkgs/id/apps/qotd/` (both exist)`            | **holds**   | Exact match: both paths exist in the checkout.                                           |
| `EXT-02` | `pkgs/id/book/development/add-a-provider.md:40-41` | `contract/shell-contract.v1.json` is "currently version 1, revision 22"                                                               | `pkgs/id/contract/shell-contract.v1.json:4 (`"revision": 25`)`                         | **drifted** | **fix doc**: Contract is at **revision 25** (not 22).                                    |
| `EXT-03` | `pkgs/id/book/development/add-a-provider.md:92,96` | Reference provider test lives at `crates/id-native-shell/tests/provider_file_read_e2e.rs`                                             | `pkgs/id/crates/id-native-shell/tests/provider_file_read_e2e.rs (exists)`              | **holds**   | Exact match: integration test file exists at documented path.                            |
| `EXT-04` | `pkgs/id/book/development/add-a-verb.md:7`         | Refers to "The second binary, `id-native-shell`" with no mention of `id-tui-shell`                                                    | `pkgs/id/crates/id-tui-shell/src/main.rs (third workspace binary, hand-rolled parser)` | **drifted** | **fix doc**: `id-tui-shell` is a third workspace binary with its own hand-rolled parser. |
| `EXT-05` | `pkgs/id/book/development/add-a-verb.md:9,47`      | CLI parser lives in `crates/id-cli/src/cli/` and handlers in `crates/id-cli/src/commands/`                                            | `pkgs/id/crates/id-cli/src/cli/; `pkgs/id/crates/id-cli/src/commands/``                | **holds**   | Exact match on both directories.                                                         |
| `EXT-06` | `pkgs/id/book/development/app-development.md:181`  | Capability catalogue is extracted from `crates/id-caps/src/cap_class.rs`                                                              | `pkgs/id/crates/id-caps/src/cap_class.rs (exists)`                                     | **holds**   | Exact match.                                                                             |

## Re-runnable Verification Method

```bash
grep -n '"revision"' pkgs/id/contract/shell-contract.v1.json
test -f pkgs/id/examples/roc-world/package.roc && test -d pkgs/id/apps/qotd
test -f pkgs/id/crates/id-native-shell/tests/provider_file_read_e2e.rs
test -f pkgs/id/crates/id-tui-shell/src/main.rs
```

## Notes

- Completes 100% of `pkgs/id/book/development/` (9/9 chapters).
- Confirmed drifts: `add-a-provider.md:41` cites shell-contract revision 22 (actual = 25); `add-a-verb.md:7` omits `id-tui-shell` alongside `id-native-shell`.
