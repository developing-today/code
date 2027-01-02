# Vendored crates

## p2panda-sync 0.7.1

**Origin.** Vendored from `https://github.com/p2panda/p2panda`, rev `da80c05b95269926bf58121cf6a2d3dd5ca41dfc`, crate `p2panda-sync/`; its `p2panda-*` Cargo dependencies track `https://github.com/dezren39/p2panda`, rev `4a8a7ea4b6e0da187108fba9a0085e0f9679aded`, matching `pkgs/id/Cargo.toml`. License `MIT OR Apache-2.0` (`p2panda-sync/LICENSES/`).

**Why.** p2panda-sync depends on p2panda-store with its default features, and the default includes `sqlite`, which pulls in `sqlx`. The store is redb (explainers section 14), so the copy removes that default. Vendoring was chosen over a fork, so nothing is pushed or published.

**The substantive change** (one line, in `p2panda-sync/Cargo.toml`):

```diff
-p2panda-store = { workspace = true, default-features = true }
+p2panda-store = { git = "https://github.com/dezren39/p2panda", rev = "4a8a7ea4b6e0da187108fba9a0085e0f9679aded", default-features = false }
```

**Mechanical changes**, needed because this copy is outside the p2panda workspace:

- Every `workspace = true` is replaced by the root's value (`[workspace.dependencies]`). `p2panda-core` and `p2panda-stream` become the same git source and rev.
- `[lints] workspace = true` is removed, so the copy takes no lints from this crate.
- `[dev-dependencies]` is removed. Its tests use the SQLite test helpers and are not built here.
- `examples/` is removed. The examples construct `SqliteStore`.
- `LICENSES/` is added.

**Verify.** The copy matches upstream except the files above:

```sh
SRC=$(ls -d ~/.cargo/git/checkouts/p2panda-*/da80c05/p2panda-sync)
diff -rq "$SRC" pkgs/id/vendor/p2panda-sync   # Cargo.toml differs; examples/ and LICENSES/ differ
diff -u "$SRC/Cargo.toml" pkgs/id/vendor/p2panda-sync/Cargo.toml
git -C "$SRC/.." rev-parse HEAD                # da80c05b95269926bf58121cf6a2d3dd5ca41dfc
```

`sqlx` is absent from the build. `cargo tree -i sqlx` reports no match, and `store_traits`'s `test_the_lock_has_no_sqlite_with_logsync_wired` fails if an unexpected SQLite-family edge appears in `Cargo.lock`, if a shipped manifest declares a banned SQLite name, or if the `p2panda-store` line above loses `default-features = false`.

**Deliberate exception (decision record #20562, adjudicating #19709).** The facade package itself ships `rusqlite` (bundled) for the durable board receipt adapter in `src/boards/receipts.rs` (PR #19737): one SQLite file where each accepted board record and its first local receipt commit in a single transaction. That is a deliberate, direct dependency of this package — not the p2panda `sqlx` path this vendoring exists to keep out. The guard therefore allows `rusqlite`/`libsqlite3-sys` in the root manifest and in the facade's active graph, and continues to ban `sqlx` and `sqlite` everywhere and any SQLite name in `id-store`'s or `id-events`' shipped dependencies.

**Workspace exclusion.** All three vendored crates (`vendor/p2panda-sync`, `vendor/p2panda-encryption`, `vendor/kdl`) are listed in the root manifest's `[workspace] exclude`. Without that, Cargo treats path dependencies inside the workspace directory as members, and a member's feature graph joins the lock resolve: this crate's `test_utils` feature forwards to `p2panda-store/test_utils`, whose `sqlite` feature pulls the whole `sqlx` family into `Cargo.lock` even though no build here enables it. That is how `sqlx-sqlite` entered the lock at the #3447 workspace conversion (#4015); the exclusion plus a `cargo update -w` re-resolve removed it, with no version changes.

**To update.** Change the rev in the three places it appears (this file, the two git lines in `vendor/p2panda-sync/Cargo.toml`, and the git lines in `pkgs/id/Cargo.toml`). Then copy the crate again and reapply the changes above.

## p2panda-encryption 0.7.1 (DataScheme fork)

**Origin.** Vendored from `https://github.com/p2panda/p2panda`, rev `da80c05b95269926bf58121cf6a2d3dd5ca41dfc`, crate `p2panda-encryption/`; its `p2panda-core` Cargo dependency tracks `https://github.com/dezren39/p2panda`, rev `4a8a7ea4b6e0da187108fba9a0085e0f9679aded`, matching `pkgs/id/Cargo.toml`. License `MIT OR Apache-2.0` (`p2panda-encryption/LICENSES/`).

**Why.** The crate's `process_welcome` overwrites the joiner's membership with the welcome's copy, and that copy lacks the joiner, so the joiner is never welcomed and reads nothing. The fix, and `add_from_join` (the welcome carries no earlier secret, so the group needs an immediate update after each join), are in our fork and not upstream. Decision (owner): keep the fix in this repo. Source: the spike `doc/2026-10-11T03-44-33Z_design_groups_events_delegation/spikes/shared/s3-history/` (`logs/patch.diff`, `RESULTS.md`).

**The changes** (the S3 patch, applied by hand):

- `src/data_scheme/dcgka.rs`: `process_add` skips `DGM::add` for the joiner. `process_welcome` takes the add's `seq`, calls `DGM::from_welcome`, then `DGM::add` for the joiner itself. Both are needed; the test is `joiner_is_welcomed_and_reads_messages_after_the_add` in `src/data_scheme/tests.rs`.
- `src/data_scheme/group.rs`: new public `EncryptionGroup::add_from_join` (25 lines). It calls `Dcgka::add` with an empty bundle and runs the same local steps as `add`. No existing item changes visibility.
- `src/data_scheme/tests.rs`: the regression test above, which fails on the stock crate (the joiner's roster is `[0, 1, 2]`).
- `Cargo.toml`: every `workspace = true` is replaced by the root's value, since this copy is outside the p2panda workspace. `[lints] workspace = true` is removed. `p2panda-core` is the same git source and rev, with `default-features = false`, as upstream's workspace declares it. `[dev-dependencies]` is unchanged (none).
- `LICENSES/` is added.

**Scheme v1 (P4.4).** The encoding this fork ships is DataScheme scheme v1, named in the group's signed policy (`crates/id-events/src/groups/policy.rs`, `Scheme`). Three changes, all in the fork:

- `src/two_party/two_party.rs`: `#[serde(with = "serde_bytes")]` on `TwoPartyPlaintext.plaintext`. The stock layout is an array of integers, 146.5 bytes per epoch in the welcome. With it, 40.0 bytes per epoch.
- `src/two_party/x3dh.rs`: the same attribute on `X3dhCiphertext.ciphertext`. Together with the one above, the two fields are byte strings.
- `src/data_scheme/group_secret.rs`: `SecretBundleState` serializes its secrets sorted by (timestamp, ID), not in `HashMap` order. The bundle is encrypted inside the welcome, and sorting keeps its plaintext stable. The test is `bundle_bytes_do_not_depend_on_hash_map_order`.

v1 and the stock layout do not decode each other. The stock layout is not shipped, so a group whose policy names it is refused when a session starts (`pkgs/id/crates/id-groups/src/encryption/scheme.rs`, `negotiate`), and nothing is migrated. Source: `doc/2026-10-11T11-08-42Z_design_remaining_work/research-round2/scheme-serde/RESULTS.md`.

**Size.** `src/` differs from upstream in 6 files, 83 lines added and 4 removed. The S3 patch is 63 added and 2 removed in three files, and scheme v1 is the rest (20 added, 2 removed, in three files). `Cargo.toml` differs by 13 changed lines.

**Features.** `data_scheme` on, `test_utils` and `message_scheme` off. The `test_utils` tests in the fork use the crate's own `Network` and `TestDgm`, which the test cfg enables.

**Verify.**

```sh
C=$(ls -d ~/.cargo/git/checkouts/p2panda-*/da80c05)
diff -rq "$C/p2panda-encryption" pkgs/id/vendor/p2panda-encryption   # the files above differ, nothing else
git -C "$C/.." rev-parse HEAD                                         # da80c05b95269926bf58121cf6a2d3dd5ca41dfc
cd pkgs/id/vendor/p2panda-encryption && cargo test --lib data_scheme  # run standalone; delete the Cargo.lock it writes
```

**To update.** Change the rev in the three places it appears (this section, the `p2panda-encryption/Cargo.toml` git lines, and `pkgs/id/Cargo.toml`). Copy the crate again, then reapply the changes above and run the fork's test.

## kdl 6.7.1 (fork — universal, multiple annotations)

**Origin.** `https://github.com/kdl-org/kdl-rs`, the `kdl` crate v6.7.1, from the crates.io package (`kdl-6.7.1.crate`, sha256 `082ddf81b2acd76fe04412655d17befedfff1837db772f8e74c38050d25ed670`). License `Apache-2.0` (`kdl/LICENSE`, `kdl/NOTICE`).

**Why.** A fork, not a plain vendor copy: the KDL spec allows one type annotation, on node names and values only. ID needs annotations on every part (property keys and children blocks included — upstream Discussions kdl-org/kdl#344, #362, not adopted) and several per part. Fork base selected in #5753 §3; the design (annotation model, `kdlx` declaration, serde shape) is decided in `doc/2026-11-16_decision_id5753_kdl_fork_section5.md`. The full change list, the upstream-tracking procedure, and the known Packet A limits live in `kdl/FORK.md`.

**The changes, in brief** (details in `kdl/FORK.md`): `KdlNode`/`KdlEntry` `ty: Option<_>` becomes `annotations: Vec<_>`, plus new `key_annotations` (entries) and `children_annotations` (nodes) slots, with the upstream `ty()` accessors kept as first-annotation views; a `tys` annotation-run parser in `src/v2_parser.rs` wired into the node-name, value, entry-head, and children positions; a new `src/kdlx.rs` (declaration parse + lint); upstream tests updated only where they name the old AST fields; new tests in `kdl/tests/fork_extensions.rs` and `kdl/src/kdlx.rs`. Package name and version stay upstream's so future upstream releases diff cleanly.

**Workspace exclusion.** Listed in the root manifest's `[workspace] exclude`, like the other vendored crates; no id crate depends on it yet (the #5688 pipeline wiring is Packet B of #5753).

**Verify.**

```sh
cd pkgs/id/vendor/kdl && cargo test --all-features   # upstream suite + official KDL test cases + fork tests; delete the Cargo.lock it writes
```

**To update.** Download the new release's `.crate` from crates.io, diff it against `kdl/`, and reapply the fork changes per `kdl/FORK.md`.

## Fleet Schedule & CI References

Automated workspace verification and fleet delivery schedules covering `pkgs/id` and its vendored crates are tracked in the central schedule registry and GitHub Actions workflows:

- [Fleet Schedule Registry](../../../doc/fleet-schedule-registry.md) — canonical inventory of scheduled CI workflows and fleet automation cadences.
- [id-check.yml](../../../.github/workflows/id-check.yml) — scheduled daily at `41 8 * * *` (UTC) and `workflow_dispatch`.
- [fleet-delivery.yml](../../../.github/workflows/fleet-delivery.yml) — triggered on `push` to `main`, scheduled twice hourly at `7,37 * * * *` (UTC), `workflow_call`, and `workflow_dispatch`.
