# infra/cloudflare — Cloudflare IaC root

OpenTofu/Terraform root for the fleet Cloudflare account's DNS layer.
Created 2026-12-14 when Drew moved `developing.today` and
`developing-today.com` DNS from Porkbun to Cloudflare for the PKI
distribution hosts (decision record
`doc/2026-11-13T01-34-11Z_design_fleet_ca_credentials_secrets/sources/DECISION_2026-12-14_ml-dsa-tiering-and-distribution-hosting.md`).

Run with the account-wide API token in the environment (never in a
file in this repo):

    export CLOUDFLARE_API_TOKEN=...   # vault name: cloudflare.api-token-account-wide
    tofu init
    tofu plan
    tofu apply

State is local for now (gitignored). The registrar stays Porkbun;
`infra/dns` remains the Porkbun root for the other domains and records
the nameserver move for these two.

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

## Enabling the R2 remote backend safely

Do **not** switch `versions.tf` away from `backend "local" {}` until
every live resource has been imported and verified clean. Follow this
sequence so existing local state is untouched until import succeeds:

1. Back up any existing local `terraform.tfstate` outside the repo.
2. Run `import_inventory.py` (or the `import-check` mode of
   `.github/workflows/tofu-cloudflare.yml`) and review the generated
   `imports.tf` and `import-report.json` until `ambiguous == 0`.
3. Copy the reviewed `imports.tf` into `infra/cloudflare/` and run
   `tofu plan -out=tfplan` locally (still on `backend "local" {}`).
   Verify the plan safety guard reports zero destructive actions:

   ```sh
   tofu -chdir=infra/cloudflare show -json tfplan > /tmp/tfplan.json
   python3 -I .github/scripts/check-tofu-plan-safe.py --plan-json /tmp/tfplan.json
   rm -f /tmp/tfplan.json
   ```

4. Apply the import-only plan and confirm `tofu plan -detailed-exitcode`
   returns `0` (empty plan).
5. Create a dedicated private R2 bucket for state (for example
   `fleet-tofu-state`) and copy `backend-r2.hcl.example` to a
   gitignored `backend-r2.hcl` (or `/tmp/backend-r2.hcl`), replacing
   `<TFSTATE_BUCKET>` and `<CLOUDFLARE_ACCOUNT_ID>`. Never put
   `access_key` or `secret_key` in the file.
6. Temporarily create a gitignored `infra/cloudflare/backend_override.tf`
   containing:

   ```hcl
   terraform {
     backend "s3" {}
   }
   ```

7. Migrate state without modifying live infrastructure:

   ```sh
   export AWS_ACCESS_KEY_ID="$R2_ACCESS_KEY_ID"
   export AWS_SECRET_ACCESS_KEY="$R2_SECRET_ACCESS_KEY"
   tofu -chdir=infra/cloudflare init -migrate-state -backend-config=/tmp/backend-r2.hcl
   tofu -chdir=infra/cloudflare plan -detailed-exitcode
   ```

8. Once verified empty against R2, replace `backend "local" {}` in
   `versions.tf` with `backend "s3" {}`, remove `backend_override.tf`,
   set repository variable `CLOUDFLARE_TFSTATE_BUCKET`, and dispatch
   `.github/workflows/tofu-cloudflare.yml` with `use_remote_backend: true`.

## GitHub Actions workflow (`.github/workflows/tofu-cloudflare.yml`)

Triggered via `workflow_call` and `workflow_dispatch` only (`push`
delivery stays owned by `fleet-delivery.yml`).

- **Modes**: `validate` (no credentials required), `import-check`
  (read-only Cloudflare API snapshot + `import_inventory.py`), `plan`
  (produces a sanitized plan summary artifact; never uploads raw
  `tfplan` files), and `apply` (applies the exact verified plan file and
  runs a post-apply `--require-empty` check).
- **Production main-only guard**: `mode=apply` on `environment=production`
  refuses to run unless the checked-out `source_ref` SHA equals
  `origin/main` HEAD.
- **Zero-destroy guard**: `.github/scripts/check-tofu-plan-safe.py`
  fails closed (exit `3`) if any `resource_changes[].change.actions`
  contains `"delete"` (including replace `["delete", "create"]` /
  `["create", "delete"]`). `allow_destroy=true` is honored only on an
  explicit `workflow_dispatch`, never via `workflow_call`.
- **Credential resolution**: resolves via Fleet/BWS when
  `BWS_ACCESS_TOKEN` is set, falling back to repo secrets
  `CLOUDFLARE_API_TOKEN`, `CLOUDFLARE_ACCOUNT_ID`, `R2_ACCESS_KEY_ID`,
  and `R2_SECRET_ACCESS_KEY`. Only the resolution mode is logged; values
  are masked and never printed.
