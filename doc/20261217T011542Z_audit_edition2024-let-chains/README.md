# Edition 2024 let-chain audit

Audit record for developing-today/code#26900. Rust 1.88 stabilised let
chains (`if let A = a && let B = b && cond { … }`) for Edition 2024
crates. This record lists where nested `if let` guard trees in the
repo's Rust workspaces could collapse into a chain, states the
drop-order rules a collapse has to respect, and checks that each
workspace's declared MSRV allows the syntax.

Refs #21513, #18437, #20785.

## 1. Request and plan

The issue asks for two things:

- documented drop-order invariants for Edition 2024 `if let` and let
  chains, and
- before/after refactor candidates, gated on MSRV >= 1.88.

Plan: survey every Rust workspace's edition and `rust-version`, scan for
nested guard trees that collapse without changing behaviour, record the
rules a reviewer checks before accepting a collapse, and fix any
workspace whose declared MSRV is lower than the syntax it already uses.
The refactors themselves stay as follow-up work per crate, because each
one is a review of control flow rather than a mechanical rewrite.

**Verified when:** every workspace below has an MSRV that admits the
let chains it contains (checked with clippy's `incompatible_msrv` lint
on fleet, the only workspace that was below 1.88), and the candidate
list comes from a script that anyone can re-run against the tree.

## 2. Workspaces, editions and MSRV

| Workspace                           | Edition | `rust-version` | Toolchain pin | Let chains in source |
| ----------------------------------- | ------- | -------------- | ------------- | -------------------- |
| `pkgs/id`                           | 2024    | 1.96           | 1.99.1        | yes                  |
| `pkgs/atlas-search`                 | 2024    | 1.96           | 1.99.1        | yes                  |
| `pkgs/fleet`                        | 2024    | 1.85 → 1.88    | 1.99.1        | yes                  |
| `pkgs/fleet/crates/fleet-ca-ssh`    | 2024    | 1.85           | (inherits)    | no                   |
| `pkgs/dht`                          | 2024    | none           | none          | no                   |
| several `pkgs/id/examples/*` crates | 2021    | none           | (inherits)    | not available        |

Finding: the fleet workspace declared `rust-version = "1.85"` while it
already used let chains, for example
`crates/fleet/src/gh/git_credential.rs` (around line 70) and
`crates/fleet-kv/src/cli.rs` (around line 1141). Let chains are a hard
error before 1.88, so a 1.85 toolchain could never build fleet. This
change raises the workspace floor to 1.88 and updates the three fleet
book pages that quoted 1.85. `fleet-ca-ssh` is its own workspace, uses
no let chains, and keeps 1.85.

Edition 2021 crates cannot use let chains at any toolchain version. They
are out of scope until they move to Edition 2024.

## 3. Drop-order invariants

A reviewer checks these before accepting any collapse.

1. **`if let` scrutinee temporaries in Edition 2024.** Temporaries
   created while evaluating an `if let` scrutinee drop before the
   `else` block runs (in Edition 2021 they lived until the end of the
   whole `if let … else …`). They still live through the then-block.
   So a lock guard taken as a temporary in the scrutinee is still held
   inside the then-block, but no longer inside `else`.
2. **Let-chain scrutinees live through the then-block.** In
   `if let A = a() && let B = b() { … }`, the temporaries of `a()` and
   `b()` are still alive in the body. This matches the nested form,
   where the outer `if let` temporaries are alive while the inner one
   runs. A collapse therefore does not shorten or extend any lifetime
   in the then-block.
3. **Collapse only when neither level has an `else`.** With an `else`
   on the outer level, the nested form runs that `else` only when the
   outer pattern fails, while a chained `else` also runs when an inner
   pattern fails. With an `else` on the inner level there is no chained
   equivalent at all. The scanner below excludes both shapes.
4. **Nothing may sit between the two levels.** A statement between the
   outer `if let` and the inner `if` (a log line, an assignment, an
   early `return`) runs whenever the outer pattern matches, so the
   nesting is load-bearing. Only trees whose outer body is exactly the
   inner `if` are candidates.
5. **Plain boolean conditions in the chain.** A non-`let` operand
   (`&& cond`) is an operand of a lazy boolean expression, which is its
   own temporary scope. If such a condition creates a guard (for
   example `map.lock().unwrap().contains(k)`), check in review that the
   body does not take the same lock again while relying on the guard
   being released. When unsure, bind the value with a `let` first.
6. **Guards already bound to a name are unaffected.** In
   `if let Ok(guard) = JWKS.lock() { if let Some(cache) = guard.as_ref() { … } }`
   the guard lives until the end of the outer body in both forms; a
   chain neither shortens nor extends it.

## 4. Candidates

Method: `scan.py` (logic summarised here so it can be re-run) walks
`git ls-files` for `pkgs/fleet`, `pkgs/id/crates`, `pkgs/id/src` and
`pkgs/atlas-search`, skipping vendored code. It reports an outer
`if let … {` line with no `else` before it whose only child is an `if`
block one indent deeper, where the inner block closes, the outer block
closes immediately after, and no `else` follows either. That is exactly
invariants 3 and 4. It is a text scan, so it can miss trees that rustfmt
laid out differently; it should not report a tree that fails those two
rules.

Results on main at the time of writing: **361** collapsible trees.

- **79** have an inner `if let` (a chain of two `let`s).
- **282** have an inner plain `if cond` (a `let` plus a condition).

By crate:

| Crate                               | Candidates |
| ----------------------------------- | ---------: |
| `pkgs/fleet/crates/fleet-queue`     |        133 |
| `pkgs/id/crates/id-worlds`          |         25 |
| `pkgs/fleet/crates/fleet`           |         24 |
| `pkgs/id` (root `src/`)             |         23 |
| `pkgs/id/crates/id-core`            |         16 |
| `pkgs/fleet/crates/fleet-cert`      |         13 |
| `pkgs/id/crates/id-store`           |         13 |
| `pkgs/fleet/crates/fleet-proxy`     |         11 |
| `pkgs/id/crates/id-caps`            |         11 |
| `pkgs/id/crates/id-sync`            |         11 |
| other crates (21 more, 1 to 9 each) |         81 |

The 79 two-`let` trees are the clearest wins and are listed in
Appendix A. Suggested order: fleet-queue (33 of the 79) first, then
fleet, then id-render, id-worlds, id-sync and id-cli.

### Before and after

A `let` plus a `let`, from `fleet-config/src/lib.rs`:

```rust
// Before
if let Ok(raw) = std::env::var("FLEET_SECRETS_DOOR_TIMEOUT_SECS") {
    if let Ok(secs) = raw.trim().parse::<u64>() {
        if secs > 0 {
            return secs;
        }
    }
}

// After
if let Ok(raw) = std::env::var("FLEET_SECRETS_DOOR_TIMEOUT_SECS")
    && let Ok(secs) = raw.trim().parse::<u64>()
    && secs > 0
{
    return secs;
}
```

A named guard, from `fleet-queue/src/turso_queue/actions_exec.rs`
(invariant 6 applies: the guard's lifetime is the same in both forms):

```rust
// Before
if let Ok(guard) = JWKS.lock() {
    if let Some(cache) = guard.as_ref() {
        if now - cache.fetched_unix < JWKS_TTL_S {
            return Ok(/* cached keys */);
        }
    }
}

// After
if let Ok(guard) = JWKS.lock()
    && let Some(cache) = guard.as_ref()
    && now - cache.fetched_unix < JWKS_TTL_S
{
    return Ok(/* cached keys */);
}
```

A `let` plus a condition, from `id-core/examples/version_notice_catalog.rs`:

```rust
// Before
if let [argument] = args.as_slice() {
    if argument == "--help" || argument == "-h" {
        println!("{HELP}");
        return Ok(());
    }
}

// After
if let [argument] = args.as_slice()
    && (argument == "--help" || argument == "-h")
{
    println!("{HELP}");
    return Ok(());
}
```

Clippy's `collapsible_if` lint suggests these rewrites once the crate's
MSRV is 1.88 or later. Running
`cargo clippy --fix -- -W clippy::collapsible_if` per crate and
reviewing the diff against the invariants above is the cheapest way to
do the follow-up.

### MSRV gating

Every candidate is in a workspace whose declared MSRV is now 1.88 or
later (fleet after this change, id and atlas-search at 1.96). None of
the candidates is in `fleet-ca-ssh` or in an Edition 2021 example crate.
Any new let chain in `fleet-ca-ssh` needs its `rust-version` raised to
1.88 in the same change.

## Appendix A: two-`let` candidates

Paths are relative to the repo root; line numbers are the outer
`if let` on main at the time of writing.

- `pkgs/fleet/crates/fleet-cert/src/cli_ocsp.rs:75`
- `pkgs/fleet/crates/fleet-cert/src/ocsp.rs:592`
- `pkgs/fleet/crates/fleet-config/src/lib.rs:2327`
- `pkgs/fleet/crates/fleet-dispatch-test/src/lib.rs:476`
- `pkgs/fleet/crates/fleet-proxy/src/serve.rs:371`
- `pkgs/fleet/crates/fleet-proxy/src/serve.rs:2719`
- `pkgs/fleet/crates/fleet-queue/src/client/commands_lifecycle.rs:140`
- `pkgs/fleet/crates/fleet-queue/src/client/commands_lifecycle.rs:2242`
- `pkgs/fleet/crates/fleet-queue/src/client/commands_query.rs:1368`
- `pkgs/fleet/crates/fleet-queue/src/client/fallback_stack.rs:1031`
- `pkgs/fleet/crates/fleet-queue/src/client/fallback_stack.rs:1032`
- `pkgs/fleet/crates/fleet-queue/src/client/fallback_stack.rs:1033`
- `pkgs/fleet/crates/fleet-queue/src/client/fallback_stack.rs:1034`
- `pkgs/fleet/crates/fleet-queue/src/client/fallback_stack.rs:1556`
- `pkgs/fleet/crates/fleet-queue/src/client/transport.rs:999`
- `pkgs/fleet/crates/fleet-queue/src/fallback.rs:679`
- `pkgs/fleet/crates/fleet-queue/src/fallback.rs:998`
- `pkgs/fleet/crates/fleet-queue/src/placement.rs:672`
- `pkgs/fleet/crates/fleet-queue/src/placement.rs:1235`
- `pkgs/fleet/crates/fleet-queue/src/placement.rs:2261`
- `pkgs/fleet/crates/fleet-queue/src/placement.rs:2689`
- `pkgs/fleet/crates/fleet-queue/src/placement.rs:2690`
- `pkgs/fleet/crates/fleet-queue/src/placement/store.rs:140`
- `pkgs/fleet/crates/fleet-queue/src/placement/store.rs:158`
- `pkgs/fleet/crates/fleet-queue/src/turso_queue/actions_exec.rs:697`
- `pkgs/fleet/crates/fleet-queue/src/turso_queue/claim.rs:53`
- `pkgs/fleet/crates/fleet-queue/src/turso_queue/claim.rs:81`
- `pkgs/fleet/crates/fleet-queue/src/turso_queue/claim.rs:458`
- `pkgs/fleet/crates/fleet-queue/src/turso_queue/lifecycle.rs:1109`
- `pkgs/fleet/crates/fleet-queue/src/turso_queue/lifecycle.rs:1157`
- `pkgs/fleet/crates/fleet-queue/src/turso_queue/lifecycle.rs:1654`
- `pkgs/fleet/crates/fleet-queue/src/turso_queue/lifecycle.rs:1667`
- `pkgs/fleet/crates/fleet-queue/src/turso_queue/lifecycle_park.rs:204`
- `pkgs/fleet/crates/fleet-queue/src/uds_http.rs:468`
- `pkgs/fleet/crates/fleet-queue/src/validate.rs:999`
- `pkgs/fleet/crates/fleet-queue/src/validate.rs:1035`
- `pkgs/fleet/crates/fleet-queue/src/validate.rs:1053`
- `pkgs/fleet/crates/fleet-queue/src/validate.rs:1690`
- `pkgs/fleet/crates/fleet-queue/src/work/context.rs:550`
- `pkgs/fleet/crates/fleet/src/actions.rs:855`
- `pkgs/fleet/crates/fleet/src/commander.rs:215`
- `pkgs/fleet/crates/fleet/src/gh.rs:579`
- `pkgs/fleet/crates/fleet/src/gh.rs:770`
- `pkgs/fleet/crates/fleet/src/gh.rs:793`
- `pkgs/fleet/crates/fleet/src/gh.rs:2241`
- `pkgs/fleet/crates/fleet/src/http.rs:77`
- `pkgs/fleet/crates/fleet/src/mcp.rs:571`
- `pkgs/id/crates/id-android-remote/src/android_jni.rs:97`
- `pkgs/id/crates/id-android-remote/src/android_jni.rs:354`
- `pkgs/id/crates/id-cli/src/commands/serve.rs:418`
- `pkgs/id/crates/id-cli/src/commands/serve/process.rs:94`
- `pkgs/id/crates/id-cli/src/publications.rs:263`
- `pkgs/id/crates/id-cli/src/repl/input.rs:773`
- `pkgs/id/crates/id-events/src/event_store/ingest.rs:1242`
- `pkgs/id/crates/id-native-shell/src/main.rs:387`
- `pkgs/id/crates/id-render/src/compose.rs:424`
- `pkgs/id/crates/id-render/src/lower.rs:252`
- `pkgs/id/crates/id-render/tests/compose.rs:64`
- `pkgs/id/crates/id-render/tests/lower.rs:110`
- `pkgs/id/crates/id-render/tests/lower_gui.rs:123`
- `pkgs/id/crates/id-render/tests/lower_native.rs:112`
- `pkgs/id/crates/id-store/src/admission.rs:1548`
- `pkgs/id/crates/id-store/src/note_checkpoints.rs:335`
- `pkgs/id/crates/id-sync/src/announcement.rs:161`
- `pkgs/id/crates/id-sync/src/bridge.rs:782`
- `pkgs/id/crates/id-sync/src/bridge.rs:857`
- `pkgs/id/crates/id-sync/src/bridge.rs:1364`
- `pkgs/id/crates/id-web/src/collab.rs:4931`
- `pkgs/id/crates/id-worlds/src/creator_dashboard.rs:294`
- `pkgs/id/crates/id-worlds/src/creator_dashboard.rs:301`
- `pkgs/id/crates/id-worlds/src/world/actor/execution.rs:162`
- `pkgs/id/crates/id-worlds/src/world_function_host.rs:991`
- `pkgs/id/src/currency/gateway_service.rs:1208`
- `pkgs/id/src/currency_poc/intent.rs:344`
- `pkgs/id/src/currency_poc/intent.rs:352`
- `pkgs/id/src/didit/eval.rs:589`
- `pkgs/id/src/foreign_libsql.rs:1837`
- `pkgs/id/src/foreign_libsql.rs:1838`
- `pkgs/id/src/hosted_binding.rs:1765`
