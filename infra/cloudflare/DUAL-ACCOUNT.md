# Dual Cloudflare accounts — setup on both, switchover by DNS

Drew, 2027-01-02 05:39 CST: "could we set everything up on both
switchover dns not where installed". Issue #37268. Coordinates
the second-Workers-plan/cost lane and #37263 (personal token).

## Answer in one paragraph

Yes — with one correction to the naive version. A hostname
cannot CNAME-flip between accounts: Workers custom domains
attach only to a zone in the same account as the Worker, and a
proxied CNAME into another account's zone is refused (error
1014). The DNS switchover that works is **NS delegation**: each
movable service gets a subzone (e.g. `ai.developing.today`)
delegated to whichever account is active; that account's zone
holds the records and custom domains. Everything is deployed
on both accounts (standby dark), and switching is flipping the
parent zone's NS records — DNS decides, install location does
not.

## Partition (cleanest logical break)

Catalog of record: `local.dual_account_services` in
`dual_account.tf`.

| Home     | Services                                                        | Why                                                                          |
| -------- | --------------------------------------------------------------- | ---------------------------------------------------------------------------- |
| LLC      | pm-service, mcpx, id-hosted, d1-gateway                         | Tightly coupled PM/MCP/ID data; d1-gateway fronts LLC D1 only                |
| Personal | nix-cache, ai-router, atlas-search/enrichment, 8 personal zones | Separable, write-heavy; moves ≥10.7M D1 writes/mo, erasing the write overage |

Quota model (second-plan lane): 1 account ≈ $23/mo, 2 ≈ $14,
3 ≈ $16. Two total is the buy; the split only pays if the
D1-write workload actually moves, which this partition does.

## State/data constraints (account-local, no auto-replication)

- **D1**: account-local. Sync = export/import or Time Travel
  restore into the other account; cutover is a planned
  freeze-copy-flip, never live dual-write.
- **KV**: account-local. Bulk export/import; ai-router cache
  and metering are rebuildable, query log is exported.
- **Durable Objects**: account-local, no export API. Partition
  by object id; a DO-backed service's home account is sticky —
  standby is read-only until a data migration is built.
- **R2**: buckets account-local; cross-account sync over the
  S3 API (rclone/Worker). nix-cache content is rebuildable.
- **Queues / service bindings**: account-local; cross-account
  calls go over public HTTPS with capability auth, never
  bindings.
- **Secrets**: names only in code; each account's Workers get
  their secrets from the Secrets Door by name at deploy time.
- **Atlas/Turso**: account-neutral already; enrichment moves
  with atlas-search at no data cost.

## Setup sequence

1. File `cloudflare.personal-api-token` +
   `cloudflare.personal-account-id` in the vault (#37263) and
   buy the second Workers plan on the personal account.
2. Workflow door lookup already requests those names; when
   present they flow to `TF_VAR_personal_cloudflare_*` (see
   `tofu-cloudflare.yml`). Until then every personal resource
   is gated off and apply is a no-op.
3. Deploy standby Workers dark on the non-home account (same
   code, account-scoped bindings/secrets).
4. List a subzone in `var.dual_account_delegated_subzones`;
   apply creates the zone in the personal account. No traffic
   moves yet.
5. Seed the personal zone's records + custom domains; verify
   against the zone's own nameservers directly.
6. Switchover: flip parent NS records to the personal zone's
   nameservers (`switchover.py --execute`, below). TTLs: lower
   parent NS TTL a day ahead where the registrar/parent allows.
7. Verify health + quota shift on both accounts; keep the LLC
   copy dark as standby. Rollback = flip NS back.

## Switchover automation

`switchover.py` in this directory: strict CLI, dry-run by
default, prints the exact NS change; `--execute` applies it
via the Cloudflare API using a token from the environment
(name only in code). It refuses to run when the target zone's
nameservers do not answer for the subzone.

## Status

- IaC: aliased personal provider, service catalog, gated
  delegated-subzone zones, status output — landed with #37268.
- Blocked on: personal token/account-id (#37263) + second
  plan purchase (cost lane). Nothing live changes before both.
