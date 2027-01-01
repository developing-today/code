# infra/dns-cutover — the nameserver switcher pair

Staged by the 2026-12-24 cutover plan (see the plan record under
`doc/2026-12-24T13-11-36Z_plan_cloudflare-cutover-developing-today/`)
and landed with the flip. This root pair is the whole registrar-side
mechanism of the developing.today / developing-today.com Cloudflare
cutover, in both directions:

| Step                    | Root               | What it does                                                                                                                                                                                                   |
| ----------------------- | ------------------ | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Flip (or roll back)     | `porkbun-ns/`      | Sets both domains' nameservers at Porkbun via the Porkbun API (`updateNs` + `getNs` read-back), to the Cloudflare pair or back to the Porkbun pair, selected by `-var target=`.                                |
| DS removal (or restore) | `porkbun-ns/`      | Deletes developing.today's pre-flip DS record (key tag 2371) via `update_ds.py` when `-var today_ds=absent`; returning it to `"present"` destroys that resource and its destroy provisioner re-creates the DS. |
| Gate                    | `cloudflare-gate/` | Reads both Cloudflare zones and fails its apply until both report `status = "active"`. Post-flip applies (infra/cloudflare incl. `workers.tf` and the PKI R2 custom domain) wait on this gate.                 |

Why not a provider resource for the Porkbun half: the
`cullenmcdermott/porkbun` provider used by `infra/dns` (v0.3.0, the
latest) exposes only `porkbun_dns_record`. Nameservers and DS records
are API-only, driven here by the checked-in `update_ns.py` /
`update_ds.py` under `terraform_data` triggers.

Prerequisites and sequencing (the DNSSEC disposition for
developing.today — Drew's 2026-12-24 order lets it lapse at the flip,
overriding the plan's multi-signer rollover — mail parity checks,
propagation windows) live in the plan's runbook and the execution
logs in the plan record's `supplements/` — this pair is deliberately
just the switch.

## Automation & Schedule Registry

Recurring repository CI and fleet delivery schedules covering infrastructure
definitions—including `.github/workflows/nix-ci.yml`
(`17 8 * * *`, daily 08:17 UTC, plus `workflow_dispatch`) and
`.github/workflows/fleet-delivery.yml`
(`push` to `main`, `7,37 * * * *` every 30 min UTC, and `workflow_call`)—are
tracked in the central
[Fleet Schedule Registry](../../doc/fleet-schedule-registry.md).
