# Record: #14043 S5 deployment-gate recheck — current-main toplevel build

- **Date:** 2026-12-11
- **Issue:** [#14043](https://github.com/developing-today/code/issues/14043)
- **Design of record:** [`2026-11-24_design_pm14043_answer_writeback.md`](2026-11-24_design_pm14043_answer_writeback.md) §§6–7
- **Lane:** code-f (OpenChamber scheduled Fleet lane)
- **Purpose:** recheck the code-side prerequisite to deploying S3+S4 and running the S5 live proof. This is a read-only build; no activation, service restart, broker request, extension, or phone tap was performed.

## Command and source

At `origin/main` SHA `24f14a6f99f4` (2026-12-11 09:03Z), evaluate and build the current amd system toplevel from an isolated worktree:

```bash
nix eval --raw .#nixosConfigurations.amd.config.system.build.toplevel.drvPath
~/tools/fleet-build-lock -- nix build --no-link --print-out-paths .#nixosConfigurations.amd.config.system.build.toplevel
```

The evaluation succeeded and resolved `/nix/store/pxvspk40dvf5n28g1xs8g32v1r7krfgy-nixos-system-amd-26.11.20261102.f9887a8.drv`.

## Results

The first build reached an external fetch failure while building `cf-1.0.0-rc.6-npm-deps`: fetching `@cloudflare/workerd-darwin-64-1.20261123.1.tgz` from `registry.npmjs.org` failed with curl error 56 (“Failure when receiving data from the peer”). That was inconclusive, so the same command was retried after the failed derivation was available.

The retry progressed further but failed building `atlas-search-0.1.0` (derivation `/nix/store/csb5v4rmnd424x1izq6y4riipwlf2lpm-atlas-search-0.1.0.drv`). The failing test was:

```text
atlas-core/tests/chats_cli.rs::run_stages_the_drop_then_a_replay_stages_nothing
```

Its expected status was `Completed`; actual status was `Aborted`, with the report alert `guardrail/src-space-critical` and zero files staged. Other three tests in `chats_cli` passed. The dependency failure prevented building the amd system toplevel. Full captured output is local to the lane run at `/tmp/codef-toplevel.out` and `/tmp/codef-toplevel-2.out`.

This is distinct from the earlier `metadata_contract` failure noted on #14043: that test has since been repaired by merged PR #22013. The current failing package/test is reported to the active main-breakage owner under #21916 rather than changed here; that issue already has an active holder and remediation task. No claim is made that the amd configuration currently builds or can be activated.

## S5 disposition

S5 remains **not ready**. The most recent source-level gate is now the `chats_cli` test above, and the `pm-aggregator` live deployment remains unchanged. Once the active #21916 remediation yields a green current-main build, the deployment owner can rebuild and activate S3+S4; only then can the machine-leg verifier and design §7 live proof run. Drew's phone tap remains the hands step.

## Verification oracle

The command's oracle is successful realization of the `nixosConfigurations.amd.config.system.build.toplevel` derivation. Both attempts failed before realization; therefore the result is a measured unmet gate, not a pass.
