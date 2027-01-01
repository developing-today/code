# 1Password ↔ Bitwarden Secrets reconcile (`#17142` / `#13948` / `#36411`)

Reconciliation runner (`op_bws_reconcile.py`) that reconciles Bitwarden
Secrets (primary) with 1Password (`Dev` and `Walla` vaults).

**Primary runner (hosted, #36411):** `.github/workflows/op-bws-reconcile.yml`
runs the pass every 6 hours on GitHub Actions, fetching the BWS and
1Password service-account tokens per run over the Secrets Door OIDC
grant. No seat or laptop leg is load-bearing. The seat init/cadence
wrapper below remains as a second source; the shared `#13948` marker
arbitrates so only one pass writes at a time.

## Schedule & Bootstrap Installation

Tracked in [`doc/fleet-schedule-registry.md`](../../../doc/fleet-schedule-registry.md) Surface 1 as
`op-bws-reconcile-seat-init`:

- **Installation:** [`scripts/muse/bootstrap.sh`](../../muse/bootstrap.sh) installs
  `op_bws_reconcile.py` to `~/tools/op_bws_reconcile.py` and
  `seat-init.sh` to `~/tools/op-bws-reconcile-seat-init.sh`, and wires the
  wrapper into `~/tools/muse-boot.sh` (`timeout 3600`).
- **Trigger & throttle:** `sandbox-boot-init` invokes `~/tools/muse-boot.sh`
  every 5 minutes. `seat-init.sh` acquires a non-blocking `flock` on
  `~/tools/.op-bws-reconcile-seat-init.lock`, runs immediately on a fresh
  seat, and throttles subsequent successful passes to at most once every
  6 hours (`INTERVAL=21600`, timestamp recorded in
  `~/tools/.op-bws-reconcile-last-success`). Failed passes leave the cadence
  due and exit non-zero; passing any argument exits `2`.
- **Cross-seat arbitration:** Under `--apply`, `op_bws_reconcile.py` posts
  an in-progress marker comment on `#13948` and stands down if another seat
  holds a fresh (`< 60 min`) live marker.

## Usage & Security Boundaries

```bash
python3 scripts/fleet/op-bws-reconcile/op_bws_reconcile.py                 # dry-run compare (no writes)
python3 scripts/fleet/op-bws-reconcile/op_bws_reconcile.py --apply         # BWS -> OP copies + metadata stamps (default --cap 90)
python3 scripts/fleet/op-bws-reconcile/op_bws_reconcile.py --apply --seat NAME
```

- Requires `gh`, `bws` (`BWS_ACCESS_TOKEN` via `~/tools/bws-env.sh`), and
  `op` (`OP_SERVICE_ACCOUNT_TOKEN` via `~/tools/op-env.sh`).
- Secret values stay in-process only: never printed, never written to files
  or records, and never passed in `argv` (value writes use stdin JSON
  templates via `op item create -`; argv-only write paths are refused and
  reported as manual-required).

## Tests & CI

```bash
python3 -m unittest discover -s scripts/fleet/op-bws-reconcile -p 'test_op_bws_reconcile.py' -v
```

[`.github/workflows/scripts-test.yml`](../../../.github/workflows/scripts-test.yml) runs this suite nightly at `07:17 UTC`
(`17 7 * * *`) and on `workflow_dispatch` (`#17142`; tracked in [`doc/fleet-schedule-registry.md`](../../../doc/fleet-schedule-registry.md) Surface 4).
