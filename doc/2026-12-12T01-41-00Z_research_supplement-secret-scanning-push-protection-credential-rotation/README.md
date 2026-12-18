# Track E Supplement (E49-E51): Secret Scanning, Push Protection & Credential Rotation

- **Status**: Additive research supplement (producer-complete, statically audited; awaiting review and merge)
- **Workstream**: `developing-today/code#21513` (parent `#18437`, epic `#20785`)
- **Track / Matrix Cells**: Track E (Security, Auth, Crypto & Sandboxing) -- `E49`, `E50`, `E51`
- **Created**: 2026-12-12T01:41:00Z

## 1. Scope & Motivation

Accidental commits of API tokens, signing keys, or `.env` files to public Git
repositories are scraped rapidly by automated scanners. Relying solely on local
developer hooks fails whenever contributors skip hooks or commit from new machines.
Effective credential hygiene combines local pre-commit checks, server-side push
protection, and short-lived federated tokens that limit exposure windows.

## 2. Scanner & Guardrail Comparison (`E49`)

| Tool / Control                               | Detection Engine                                     | Live Validity Check                        | Enforcement Point                                      | Strengths & Limitations                                                                              |
| -------------------------------------------- | ---------------------------------------------------- | ------------------------------------------ | ------------------------------------------------------ | ---------------------------------------------------------------------------------------------------- |
| **Gitleaks**                                 | Regex patterns + Shannon entropy (`.gitleaks.toml`)  | No (pattern/entropy only)                  | Local pre-commit hook & CI PR check (SARIF)            | Fast standalone Go binary; configurable allowlists; flags synthetic test fixtures unless allowlisted |
| **TruffleHog**                               | Regex + entropy + provider API probes                | Yes (verified vs. unverified)              | Scheduled CI scans & git-history audits                | High signal-to-noise on active credentials; slower and subject to provider rate limits               |
| **GitHub Secret Scanning & Push Protection** | Partner patterns, custom patterns, generic detectors | Yes (validity checks + partner revocation) | Server-side on push, web UI edits, and REST API writes | Cannot be skipped by missing local hooks; records audited bypass reasons when overridden             |

Primary references:

- GitHub REST API for Secret Scanning Push Protection: https://docs.github.com/en/rest/secret-scanning/push-protection
- GitHub REST API for Secret Scanning: https://docs.github.com/en/rest/secret-scanning/secret-scanning
- GitHub Secret Scanning API Overview: https://docs.github.com/rest/secret-scanning
- Secret Scanning Tools Comparison (Gitleaks, TruffleHog, GitHub Secret Scanning): https://nurbak.com/en/blog/secret-scanning-tools/

## 3. Rotate-First Incident Response (`E50`)

Removing a leaked credential in a subsequent commit leaves it reachable in Git
history and fork clones. Incident response for public repositories follows a
rotate-first, purge-second order:

1. **Revoke & Rotate First**: Invalidate the exposed credential at the issuing
   provider and generate a replacement stored in a managed secret store.
2. **Audit Access Logs**: Review provider audit logs across the exposure window for
   unexpected usage or newly issued sub-tokens.
3. **Clean Repository History**: Remove the file from tracked source, add the path
   to `.gitignore`, and rewrite history only after rotation is confirmed.

## 4. Recommendations for ID Repositories (`E51`)

1. **Reference Credentials by Name Only**: Configuration docs and CI templates should
   reference environment variable names rather than literal token values.
2. **Layered CI + Server Enforcement**: Pair GitHub Push Protection as the server-side
   gate with fast CI scanning (Gitleaks with a versioned `.gitleaks.toml` allowlist
   for synthetic unit-test fixtures) to keep false-positive rates low.
3. **Short-Lived Federated Tokens**: Prefer OIDC workload identity tokens or scoped
   GitHub App installation tokens over static long-lived personal access tokens in
   automated workflows.
