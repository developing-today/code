# Runbook — agent last-resort GitHub access (tier 5)

For the local agent when **every** `fleet gh` tier has failed (local daemon, laptop daemon, Cloudflare token endpoint, in-process direct). Drew's order, 2026-11-29: "if all that fails the local agent can retry with gh or curl api or something directly with each secret."

Rules that never bend:

- Secrets are fetched **by name only** via `fleet secrets get <name>` (broker-first; the value is used in-process — environment variable or stdin — and **never** printed, logged, written to a file, or placed on a command line where `ps` can see it).
- Rotation order is `fleet gh`'s own: **GitHub App installations first, personal tokens last**. Do not invent a second list; if a source refuses (401/403/rate-limit), move to the next source, one attempt each.
- Every attempt is bounded (`timeout`, `curl -m`). A hang is a failure — record it and move on; never wait minutes on one source.
- This path is for keeping work moving during an incident, not a routine route: when `fleet gh` recovers, go back to it and record the incident on the programme issue.

## Token sources, in order (names in the secrets broker)

1. App installation token, minted in-process: App private key by name (`github-app.developing-today-fleet.private-key`; the code-automation App record is `github.developing-today-code-automation`). Mint = RS256 JWT (iss = App ID, 9-minute expiry) → `POST https://api.github.com/app/installations/<installation_id>/access_tokens`. App/installation IDs are config, recorded with the fleet gh credential code (pkgs/fleet) and the Cloudflare tier's worker vars — read them from there, not from memory.
2. Cloudflare tier bearer + URL, if the seat carries them (precedent names: `github-app.backup-worker-bearer`, `github-app.backup-worker-url`): `GET <url>/token` with the bearer → `{token, expires_at}`.
3. Personal tokens, last: `github.project-token`, then the classic PAT names on record (`github.ghcr-classic-pat` is GHCR-scoped — expect it to fail for general API use; that failure is information, not a surprise).

## Recipes

Plain gh with a chosen token (value via environment only):

```sh
TOKEN="$(fleet secrets get <name>)"          # in-process; never echo it
GH_TOKEN="$TOKEN" gh-orig api rate_limit     # gh-orig = pristine gh, bypasses the fleet shim
unset TOKEN
```

Raw API with curl:

```sh
TOKEN="$(fleet secrets get <name>)"
curl -sS -m 20 -H "Authorization: Bearer $TOKEN" \
     -H 'Accept: application/vnd.github+json' \
     https://api.github.com/rate_limit
unset TOKEN
```

Git operations (fetch/push) under a chosen token use the fleet-first credential helper (`~/tools/git-credential-fleet-first.sh`); if it is also down, a one-shot `git -c credential.helper= ...` with the token in the environment — never in the remote URL, never in `.git/config`.

## What to record

On the incident/programme issue: which tiers failed and how (refused / timed out / HTTP status), which source finally answered, and the observed timings. Names only — a record that contains a token value is itself an incident.

## Related: fleet schedule registry

Scheduled GitHub Actions workflows and recurring fleet automations that may be affected during a multi-tier GitHub access incident are listed in the [fleet schedule registry](../../../doc/fleet-schedule-registry.md). Cross-check that registry when pausing, retiming, or auditing scheduled jobs after recovery.
