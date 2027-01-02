# Secrets naming — canonical scheme

Settled 2027-01-02 (Drew: vault highly normalized, predictable
names, notes + runbook links). Census that day: 302 Bitwarden
Secrets Manager items, 289 already conforming, 13 legacy names
(now aliased, see below).

## Scheme

```
<provider>.<account-or-service>.<kind>
```

- Lowercase kebab-case segments, dot-separated, at least two
  segments. No spaces, no `@`, no underscores, no uppercase.
- `provider`: the system that issued it (`google`, `cloudflare`,
  `turso`, `github-app`, `onepassword`, `ssh`, ...).
- `account-or-service`: whose it is (`drewrypope`, `0x111dev`,
  `amd`, `cold-store-reaper`, a database or worker name). Nested
  dots allowed for service sub-parts (`google.drewrypope.drive.*`,
  `google.drewrypope.oauth.*`).
- `kind`: fixed vocabulary — `api-key`, `api-token`,
  `access-token`, `refresh-token`, `client-id`, `client-secret`,
  `service-account-key`, `service-account-token`,
  `account-password`, `admin-password`, `private-key`,
  `machine-bearer`, `webhook-secret`, `caller-token`.
- Revoked items keep the name with a `-revoked` suffix on the kind
  segment, never an uppercase marker.

Predictable examples:

- `google.<gmail-username>.drive.service-account-key`
- `google.<gmail-username>.oauth.{client-id,client-secret,refresh-token}`
- `google.<gmail-username>.drive.api-key`
- `cloudflare.<account>.api-token`, `turso.<database>.token`

Drive root-cert fetch (`fleet cert trust fetch --from
drive://<subpath>` / `drive://<gmail-username>/<subpath>` /
drive.google.com URL) discovers credentials in exactly this
order: canonical Drive service-account key, canonical OAuth
refresh token (+ client pair), canonical Drive API key, then the
legacy aliases below.

## Notes

Every item's note carries: what it is, where it is used, and a
runbook link. Machine sync metadata (`[sync-metadata v1] ...`)
stays at the end of the note. `scripts/secrets-normalize.py
--apply` appends the standard footer when missing:

```
runbook: https://github.com/developing-today/code/blob/main/pkgs/fleet/doc/secrets-naming.md
```

## Renames: copy-first, alias forever until census-clean

A rename never moves or deletes the old item in the same pass:

1. Create the canonical item (same value, note + alias line).
2. Register the pair in
   `pkgs/fleet/crates/fleet-secrets/src/aliases.rs` — resolution
   tries canonical then legacy and legacy then canonical, so
   consumers keep working under either spelling.
3. Delete the legacy item only after a consumer census (repo
   grep + broker logs) shows zero references.

Legacy set from the 2027-01-02 census (canonical ← legacy):
`android-signing.*` ← `android-key*` (canonical copies already
existed), `github.dezren39.account-password` ← `GitHub`,
`google.popesdrew.account-password` ← `popesdrew@gmail.com`,
`ssh.amd.{muse,user}-password` ← `{muse,user}@amd`,
`exaone.drewrypope.account-id` ← `exaone-id`,
`opencode.0x111dev.api-key` ← `opencode.0x111dev_api_key`,
`onepassword.muse{,-rw}.service-account-token` ← the two
space-named `op muse...` items (never resolvable by name through
the broker chain; canonical copies fix that),
`google.drewrypope.drive.{service-account-key,caller-token}` ←
`drive-door.*`, `google.drewrypope.oauth.*` ←
`google.cold-store-reaper.*`,
`google.0x111dev.oauth.refresh-token` ←
`google.backup-0x111dev.refresh-token`.

## Tooling

`scripts/secrets-normalize.py` — `--plan` (default, read-only
census: non-conforming names, missing canonical copies, missing
runbook footer) and `--apply` (create canonical copies + append
note footers via `bws`; never deletes, never prints values).
