# ID Docs-vs-Code Drift Audit: Slice 45 (`id-bridge-irc`, `id-client`, and `id-grants` crate module docs)

- **Story:** `developing-today/code#20792` (Refs `#18437`, Epic `#20785`)
- **Batch:** `20792-b14` (Series 3)
- **Base SHA:** `5ad5452046ca8044118de13b6a097f211e52209a`
- **Audited crates:**
  - `pkgs/id/crates/id-bridge-irc/` (`Cargo.toml`, `src/lib.rs`, `src/bridge.rs`, `src/line.rs`)
  - `pkgs/id/crates/id-client/` (`Cargo.toml`, `src/lib.rs`, `src/*.rs`)
  - `pkgs/id/crates/id-grants/` (`Cargo.toml`, `src/lib.rs`, `src/persist.rs`, `src/publication.rs`)
- **Summary:** 9 claims checked -- 9 holds, 0 drifted, 0 unverifiable.

## Claim Table

| # | Source doc | Claimed behavior / surface | Code / artifact evidence at base SHA | Verdict |
|---|---|---|---|---|
| 1 | `id-bridge-irc/src/lib.rs` | Exports `line` (RFC 1459 / IRCv3 framing and case folding) and `bridge` (decision core); opens no connection and writes no store | Exact match: `pub mod bridge; pub mod line;`; `Cargo.toml` depends only on `id-caps`, `serde`, `sha2`, `toml` (no network/storage crates) | HOLDS |
| 2 | `id-bridge-irc/src/line.rs` & `bridge.rs` | Exposes `Line`, `LineError`, `parse`, `fold`, `escape_tag_value`, `BridgeDeclaration`, `BRIDGE_HOLDER`, and bounded quotas | All documented symbols exist in `src/line.rs` and `src/bridge.rs` | HOLDS |
| 3 | `id-client/Cargo.toml` & `src/lib.rs` | Client-only facade depending only on client-safe leaves (`id-core`, `id-caps`, `id-config`, `id-store`, `id-events`, `id-groups`, `id-sync`, `id-directory`); never depends on `id-worlds`, `id-web`, `id-cli`, `id-native-shell`, or `id-hw-shell` | Verified in `Cargo.toml` `[dependencies]`: all 8 leaves present, zero forbidden server/shell crates; guarded by `tests/android_dependency_boundary.rs` | HOLDS |
| 4 | `id-client/src/lib.rs` | Exports 4 modules (`enrollment`, `journal`, `session`, `supervisor`) with top-level re-exports (`SecretBuffer`, `StoragePosture`, `WrappingKeyLevel`, `ClientJournal`, `JournalRoute`, `RoutedSyncReport`, `SyncReport`, `SyncState`, `ClientIdentity`, `SessionError`, `TestWorld`, `JournalMode`, `JournalPlan`, `JournalUpdate`) | Exact match in `pkgs/id/crates/id-client/src/lib.rs` | HOLDS |
| 5 | `id-client/src/session.rs` & `supervisor.rs` | Transport-free 32-byte challenge/response (`CHALLENGE_LEN`, `ClientIdentity`, `TestWorld`) and foreground journal scheduler (`JournalMode`, `JournalPlan`, `JournalUpdate`) | All symbols exist in `src/session.rs` and `src/supervisor.rs` | HOLDS |
| 6 | `id-grants/Cargo.toml` & `src/lib.rs` | Pure selective-sharing grants model (`#5799`, `#5802`, `#14790`) with no I/O | Verified: `[dependencies]` contains only `serde = { version = "1", features = ["derive"] }` | HOLDS |
| 7 | `id-grants/src/lib.rs` | Existence privacy: `Decision::Deny` carries no payload | Verified: `Decision::Deny` is a unit variant in `src/lib.rs` | HOLDS |
| 8 | `id-grants/src/lib.rs` & `src/persist.rs` | `persist` module (`#14790` slice 2b) provides `SNAPSHOT_FORMAT`, `GrantSetSnapshot`, `LoadError` for versioned serialization without performing I/O | Verified in `src/lib.rs` (`## Additional modules`) and `src/persist.rs` | HOLDS |
| 9 | `id-grants/src/lib.rs` & `src/publication.rs` | `publication` module (`#5802`, `#14781`) provides `ShareId`, `DiscoveryMode`, `ClassLevel`, `PublishRequest`, `PublishError`, `PublicationRecord`, `UNPUBLISH_NOTICE`, `UNLISTED_LABEL` | Verified in `src/lib.rs` and `src/publication.rs` | HOLDS |

## Drifts to Follow Up

None. All 9 checked claims across `id-bridge-irc`, `id-client`, and `id-grants` hold against `HEAD` at `5ad5452046ca8044118de13b6a097f211e52209a`.
