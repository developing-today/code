# infra/cloudflare — Cloudflare IaC root

OpenTofu/Terraform root for the fleet Cloudflare account's DNS layer.
Created 2026-12-14 when Drew moved `developing.today` and
`developing-today.com` DNS from Porkbun to Cloudflare for the PKI
distribution hosts (decision record
`doc/2026-11-13T01-34-11Z_design_fleet_ca_credentials_secrets/sources/DECISION_2026-12-14_ml-dsa-tiering-and-distribution-hosting.md`).

Run with the account-wide API token in the environment (never in a
file in this repo):

    export CLOUDFLARE_API_TOKEN=...   # vault name: cloudflare.api-token-account-wide
    export AWS_ACCESS_KEY_ID="$R2_ACCESS_KEY_ID"
    export AWS_SECRET_ACCESS_KEY="$R2_SECRET_ACCESS_KEY"
    tofu init -backend-config=/tmp/backend-r2.hcl
    tofu plan
    tofu apply

Remote state is stored in Cloudflare R2 via `backend "s3" {}` in
`versions.tf` (use `tofu init -backend=false` for offline validation).
The registrar stays Porkbun; `infra/dns` remains the Porkbun root for
the other domains and records the nameserver move for these two.

## Non-destructive import inventory (`import_inventory.py`)

Before applying against existing live Cloudflare resources, generate
non-destructive OpenTofu `import { ... }` blocks and a drift/coverage
report with `import_inventory.py` (pure Python stdlib, strict CLI):

```sh
# Dry check against empty live state:
python3 -I infra/cloudflare/import_inventory.py --empty-live

# Reconcile against a read-only Cloudflare API snapshot:
python3 -I infra/cloudflare/import_inventory.py \
  --live-json /tmp/live-inventory.json \
  --imports-out /tmp/imports.tf \
  --report-out /tmp/import-report.json
```

Each declared resource is classified as `matched-import`,
`declared-missing-live`, or `ambiguous`, and unclaimed live resources
are listed as `live-unmanaged`. If any resource is `ambiguous` (for
example duplicate records, a CNAME with different content, or an
existing `import {}` block whose ID conflicts with the live ID), the
tool exits `3` and refuses to guess an ID. Import blocks already
declared in `zones.tf` are recognized and never duplicated.

Run the unit and property-based tests:

```sh
python3 -I infra/cloudflare/test_import_inventory.py -v
```

## Cloudflare R2 remote backend

`versions.tf` declares `backend "s3" {}` so OpenTofu stores state in
Cloudflare R2 (`key = "infra/cloudflare/terraform.tfstate"`), and
`imports.tf` holds the generated `cloudflare_zone_setting` import
blocks.

To initialize against R2 locally:

1. Copy `backend-r2.hcl.example` to a gitignored `backend-r2.hcl`
   (or `/tmp/backend-r2.hcl`) and replace `<TFSTATE_BUCKET>` and
   `<CLOUDFLARE_ACCOUNT_ID>`. Never put `access_key` or `secret_key` in
   the file.
2. Supply R2 S3 credentials via environment variables and initialize:

   ```sh
   export AWS_ACCESS_KEY_ID="$R2_ACCESS_KEY_ID"
   export AWS_SECRET_ACCESS_KEY="$R2_SECRET_ACCESS_KEY"
   tofu -chdir=infra/cloudflare init -backend-config=/tmp/backend-r2.hcl
   ```

3. Before applying, verify the plan safety guard reports zero
   destructive actions:

   ```sh
   tofu -chdir=infra/cloudflare plan -out=tfplan
   tofu -chdir=infra/cloudflare show -json tfplan > /tmp/tfplan.json
   python3 -I .github/scripts/check-tofu-plan-safe.py --plan-json /tmp/tfplan.json
   rm -f /tmp/tfplan.json
   ```

In [`.github/workflows/tofu-cloudflare.yml`](../../.github/workflows/tofu-cloudflare.yml), `use_remote_backend: true`
initializes the R2 `s3` backend with `vars.CLOUDFLARE_TFSTATE_BUCKET`
and R2 credentials from Fleet/BWS or repo secrets, while
`use_remote_backend: false` writes a temporary `backend_override.tf`
with `backend "local" {}` for non-remote dry runs.

## GitHub Actions workflow (`.github/workflows/tofu-cloudflare.yml`)

Triggered via `workflow_call` and `workflow_dispatch` only (never
scheduled directly). Event-driven `push: [main]` delivery and its
`7,37 * * * *` (every 30 min UTC) missed-event recovery fallback stay
owned by [`.github/workflows/fleet-delivery.yml`](../../.github/workflows/fleet-delivery.yml) (see
[`doc/fleet-schedule-registry.md`](../../doc/fleet-schedule-registry.md), Surface 4, `#25896`).

- **Modes**: `validate` (no credentials required), `import-check`
  (read-only Cloudflare API snapshot + `import_inventory.py`), `plan`
  (produces a sanitized plan summary artifact; never uploads raw
  `tfplan` files), and `apply` (applies the exact verified plan file and
  runs a post-apply `--require-empty` check).
- **Production main-only guard**: `mode=apply` on `environment=production`
  refuses to run unless the checked-out `source_ref` SHA equals
  `origin/main` HEAD.
- **Zero-destroy guard**: [`.github/scripts/check-tofu-plan-safe.py`](../../.github/scripts/check-tofu-plan-safe.py)
  fails closed (exit `3`) if any `resource_changes[].change.actions`
  contains `"delete"` (including replace `["delete", "create"]` /
  `["create", "delete"]`). `allow_destroy=true` is honored only on an
  explicit `workflow_dispatch`, never via `workflow_call`.
- **Credential resolution**: resolves via Fleet/BWS when
  `BWS_ACCESS_TOKEN` is set, falling back to repo secrets
  `CLOUDFLARE_API_TOKEN`, `CLOUDFLARE_ACCOUNT_ID`, `R2_ACCESS_KEY_ID`,
  and `R2_SECRET_ACCESS_KEY`. Only the resolution mode is logged; values
  are masked and never printed.

## Porkbun migration + GHA delivery (2027-01-02)

`domains.tf` is the migration registry: all 47 Porkbun-registered
domains (39 LLC + 8 personal), with `var.cloudflare_managed_domains`
naming those whose DNS this root manages. `security.tf` applies the baseline zone
security settings to every managed zone. A domain migrates in one
PR: zone + records (import blocks for live resources) + managed-list
entry, then the Porkbun nameserver flip; DNSSEC DS at Porkbun after
the zone is active. No manual-only Cloudflare changes: anything
done live during migration is encoded here in the same pass.

Delivery is `.github/workflows/tofu-cloudflare.yml`: PRs touching
this root run validate; push to main applies against R2 remote
state (zero-destroy guard, post-apply empty-plan check); a daily
schedule runs drift detection (import-check). Credentials on
main-ref events come from the Secrets Door over Actions OIDC
(grant in `pkgs/fleet/hosted-worker/src/secrets-door.ts`); PR jobs
never receive production credentials.

## Personal-domain split (2027-01-02, #37263)

Drew: "do personal too" — DNS only, registrar stays Porkbun. The
8 personal domains (`dezren39.com/.dev`, `drewpope.com/.dev`,
`drewry.dev`, `drewrypope.com/.dev/.net`) are active zones in the
LLC account with records, MX/SPF/DMARC/CAA, and DNSSEC DS live.
Splitting them into Drew's personal Cloudflare account is blocked
on access: no `cloudflare.personal-*` token/account-id exists in
Bitwarden or 1Password, and both held Cloudflare tokens list only
the LLC account. Unblock: file `cloudflare.personal-api-token`
(scoped: Zone Edit, DNS Edit, Zone Settings Edit, SSL and
Certificates Edit, Account Settings Read) and
`cloudflare.personal-account-id` in the vault, then per domain:
create personal zone, copy records + settings, enable DNSSEC,
flip Porkbun nameservers + DS, verify MX/SPF/DMARC/DS, and only
then remove the LLC zone.

## DNS security completeness (2027-01-02)

`security.tf` now also carries, per managed zone: HSTS
(`security_header`, max-age 31536000, nosniff; includeSubDomains on
developing-today.com only — pki.developing.today is plain HTTP by
design; preload off everywhere until verified live, it is
near-irreversible), DNSSEC signing (`cloudflare_zone_dnssec`,
DS output for the Porkbun registrar step), DMARC monitoring
(`p=none`, strict alignment, aggregate reports to
dmarc@developing.today; ramp only after reports + DKIM), and
explicit CAA (issue/issuewild for the Cloudflare Universal SSL CAs

- iodef). Always-use-HTTPS and automatic HTTPS rewrites are on;
  the developing.today redirect target is HTTPS. Deliberately not
  here: TLSA/DANE (belongs in the MX host's zone, MXroute's),
  MTA-STS (needs a policy host first), HTTPS/SVCB records
  (Cloudflare generates them for proxied names).

## Dual accounts (#37268)

Both Cloudflare accounts set up, switchover by DNS delegation —
design, partition, state constraints, and runbook in
[`DUAL-ACCOUNT.md`](DUAL-ACCOUNT.md); IaC in `dual_account.tf`,
automation in `switchover.py`. Gated no-op until the personal
token lands (#37263).
