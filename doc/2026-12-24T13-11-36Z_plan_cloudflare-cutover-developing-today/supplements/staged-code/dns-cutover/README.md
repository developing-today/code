# infra/dns-cutover — the nameserver switcher pair

Staged by the 2026-12-24 cutover plan (see the plan record under
`doc/2026-12-24T12-40-00Z_plan_cloudflare-cutover-developing-today/`).
This root pair is the whole registrar-side mechanism of the
developing.today / developing-today.com Cloudflare cutover, in both
directions:

| Step                | Root               | What it does                                                                                                                                                                                   |
| ------------------- | ------------------ | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Flip (or roll back) | `porkbun-ns/`      | Sets both domains' nameservers at Porkbun via the Porkbun API (`updateNs` + `getNs` read-back), to the Cloudflare pair or back to the Porkbun pair, selected by `-var target=`.                |
| Gate                | `cloudflare-gate/` | Reads both Cloudflare zones and fails its apply until both report `status = "active"`. Post-flip applies (infra/cloudflare incl. `workers.tf` and the PKI R2 custom domain) wait on this gate. |

Why not a provider resource for the Porkbun half: the
`cullenmcdermott/porkbun` provider used by `infra/dns` (v0.3.0, the
latest) exposes only `porkbun_dns_record`. Nameservers and DS records
are API-only, driven here by the checked-in `update_ns.py` under
`terraform_data` triggers.

Prerequisites and sequencing (DNSSEC multi-signer rollover for
developing.today, mail parity checks, propagation windows) live in
the plan's runbook — this pair is deliberately just the switch.
