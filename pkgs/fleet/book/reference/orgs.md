# fleet orgs

`fleet orgs` maintains and reads the Turso-backed registry of GitHub Apps,
organizations and installations. The registry is populated using each
configured fleet App's own GitHub App JWT; it does not use OAuth-token
organization reads as a substitute for installation coverage.

```text
fleet orgs list [--app SLUG] [--org LOGIN] [--permission NAME[=LEVEL]] [--json]
fleet orgs list --drift [--app SLUG] [--org LOGIN] [--json]
fleet orgs sync
```

## `list`

Reads the stored registry and prints one row per installation: organization,
App, installation ID, repository selection and permissions. Output includes
the last successful sync time. Options may be combined:

| Option                    | Meaning                                                                           |
| ------------------------- | --------------------------------------------------------------------------------- |
| `--app SLUG`              | Match the GitHub App slug.                                                        |
| `--org LOGIN`             | Match the account login.                                                          |
| `--permission NAME`       | Match installations granting that permission at any level.                        |
| `--permission NAME=LEVEL` | Match a permission at the specified level.                                        |
| `--json`                  | Emit the same filtered rows as JSON.                                              |
| `--drift`                 | Re-read GitHub directly instead of the store and report permission drift (below). |

### `list --drift`

Re-reads GitHub directly (each App's `GET /app` and paginated `GET /app/installations`
using its JWT; the Turso store is neither read nor written) and names every
installation whose granted permissions differ from its App's declared set
(missing, extra, or at another level). `--app SLUG` validates against the known
fleet Apps (`app`, `devtoday`, `backup`), and `--permission` cannot be combined
with `--drift` (exit `2`). Exits `1` when any installation drifts, `0` when none
does, `2` on usage errors, and `69` on secret or GitHub errors.

## `sync`

Records a sync run, then for each fleet App (`app`, `devtoday`, `backup`) calls
`GET /app` and paginated `GET /app/installations` with that App's JWT. It
upserts the Apps, organizations and installations; installations no longer
returned by GitHub are removed. A successful command prints the sync-run ID
and per-App counts. Missing configuration, unresolved secrets, or GitHub/
database failures are operational errors (exit 69); unknown verbs and invalid
options are usage errors (exit 2).

## Configuration

| Name                                                        | Purpose                                                                                  |
| ----------------------------------------------------------- | ---------------------------------------------------------------------------------------- |
| `FLEET_ORGS_TURSO_URL`                                      | HTTP URL of the registry database (not required for `list --drift`).                     |
| `turso.fleet-orgs-token`                                    | Secret name resolved for the Turso auth token.                                           |
| `FLEET_GH_APP_ID`                                           | Optional env override for the public `app` slug's GitHub App ID (defaults to `5612056`). |
| `github-app.developing-today-fleet.private-key`             | Private key secret for fleet App `app`.                                                  |
| `kaneo.github-app-private-key`, `kaneo.github-app-id`       | Private key and App ID secrets for fleet App `devtoday`.                                 |
| `github-app.backup-private-key`, `github-app.backup-app-id` | Private key and App ID secrets for fleet App `backup`.                                   |

The command is implemented by `fleet-orgs`; see [The crates](../library/crates.md#fleet-orgs)
for the storage model and sync details. The binary must include the `orgs`
capability for these verbs to be available.

## Related documentation

- [Fleet schedule registry](../../../../doc/fleet-schedule-registry.md) — canonical inventory of recurring fleet automation, scheduled GitHub Actions workflows, and host timer cadences across the estate.
