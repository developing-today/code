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
