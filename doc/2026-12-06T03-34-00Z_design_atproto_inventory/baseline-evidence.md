# Failing-first baseline evidence

Lane oc-code-07, issue #20355. Baseline code + regression only: `ed84597ac845d96feb23efefc9e77c519f2f7c5f`.

- Portable run: `dezren39/fleet#47605273898`
- URL: https://github.com/dezren39/fleet/actions/runs/47605273898
- Command: `cargo test --manifest-path pkgs/id/Cargo.toml -p id-import-atproto --test live_file_inventory -- --nocapture`
- Remote Linux GitHub Actions runner, terminal failed; compiled and executed the regression.
- Failure at `tests/live_file_inventory.rs:128`: `assertion left == right failed: create`.
- Observed map contained signed snapshot `app.bsky.feed.post/rec1` and `rec2`; expected map additionally contained normalized accepted live create `app.bsky.feed.post/live-only`.
- `test result: FAILED. 0 passed; 1 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.01s`.

This is the intended stale-inventory failure, not a compile/fixture failure. The first dispatch (`47604848846`) failed checkout because an abbreviated SHA was treated as a branch; no test evidence is attributed to that run. An earlier coordinator-only handle `fp_953af31027ec4efe1a817e2a2e175be6` remained queued without a run ID, despite placement reporting idle eligible capacity; singular fallback dispatch was used rather than parking the implementation.
