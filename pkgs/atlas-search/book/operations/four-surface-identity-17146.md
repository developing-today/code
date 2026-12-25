# #17146 four-surface identity issuance and probe runbook

**Purpose:** finish the live-operation remainder of [code#17146](https://github.com/developing-today/code/issues/17146): configure credential-derived identities for OpenClaw, OpenCode, OpenChamber, and Muse lanes; verify the selected mcpx generation on each caller; and record four probe receipts. This runbook is for a zero-context operator with access to the trusted laptop, the four caller surfaces, the Fleet secrets broker, and the deployed Atlas Worker.

**Do not close #17146 or its parent #8625 until all four receipts and the wider-scope cache-isolation check are recorded.** Do not paste, print, log, or post any token values. Post only secret names, config-generation identifiers, and probe metadata.

## Why this needs the trusted laptop

The production MCP endpoint is `https://atlas-search.developing-today.workers.dev/mcp`. `AGENT_TOKENS` is an optional Cloudflare Worker secret and `AGENT_POLICY` is another Worker secret; when token auth is configured, the shared `GATE_TOKEN` is not accepted on `/mcp`. The four tokens must also reach their respective client environments without becoming part of a Nix store, source file, command history, or issue comment. The configured mcpx daemon's source of truth is `home/common/mcpx-settings.nix`; `~/.config/mcpx/config.json` is a link to the generated configuration, not an independent file to edit.

Run on the trusted laptop after confirming that its normal Fleet secret sync and Cloudflare Worker deployment access are healthy. Do not use a sandbox token or a shared gate token as a surface identity.

## Policy proposal

The ceiling choices follow the current service/client pins: the Worker service is pinned at `personal`; OpenCode/fork agents, OpenChamber, Muse sandbox scripts are documented at `personal`; OpenClaw is deliberately kept at the lower `shareable` rung. Corpus scopes follow #8567 §§1, 3–4: OpenClaw owns `agent-memory`; Muse owns the Muse memory tree and notes vault; OpenCode and OpenChamber need repo documentation. No caller is granted a corpus merely because Atlas indexes it.

Use this exact policy JSON for the first rollout; it contains no secrets:

```json
{
  "openclaw": { "ceiling": "shareable", "corpora": ["agent-memory"] },
  "opencode": { "ceiling": "personal", "corpora": ["repo-docs"] },
  "openchamber": { "ceiling": "personal", "corpora": ["repo-docs"] },
  "muse-lane": { "ceiling": "personal", "corpora": ["fleet-memory", "zettelkasten"] }
}
```

`agent-memory`, `fleet-memory`, `zettelkasten`, and `repo-docs` are the registered corpora described in #8567 §1. `research-reports` is intentionally outside every allowlist and is used as the negative-test corpus if it contains a suitable known fixture. These are starting least-privilege scopes: if a surface cannot complete its documented task, record the concrete need and obtain a reviewed policy change rather than silently widening access.

## 1. Preflight: deployed policy and callers

1. In this checkout, run the targeted Worker tests:

   ```sh
   cd pkgs/atlas-search/worker
   npm ci
   npx vitest run test/surface_policy.test.ts test/mcp_policy.test.ts test/service_scope.test.ts
   ```

2. Confirm the deployed Worker version and secret **names**, not values:

   ```sh
   curl -fsS https://atlas-search.developing-today.workers.dev/version
   CLOUDFLARE_API_TOKEN="$(fleet secrets get cloudflare.api-token-account-wide)" \
     wrangler secret list --name atlas-search
   ```

   Stop if the deployed revision is older than the code that enforces `AGENT_POLICY`, authenticates `AGENT_TOKENS`, and binds corpus scope into the cache key. The secret-name listing must show `AGENT_TOKENS` and `AGENT_POLICY` after issuance.

3. For each caller (OpenClaw, OpenCode, OpenChamber, Muse lane), identify the actual active process, host, config source, and generated config generation. Verify that its selected MCP configuration contains the Atlas server URL and resolves auth from that surface's dedicated secret name. Record the generation id/hash and server name, never the rendered auth value. On the laptop mcpx daemon, check the service's effective `ExecStart` and the generated config target; do not edit the generated file in place. A stale generation is a stop condition, not a successful probe.

4. Before issuance, confirm no legacy/shared credential is configured as any of the four MCP callers' bearer auth. Once `AGENT_TOKENS` exists, the Worker rejects the shared MCP gate token by design.

## 2. Issue and distribute four distinct credentials

Create four independent random bearer tokens, each at least 32 bytes from a cryptographically secure generator. Store them in the Fleet secrets vault under these names, and configure only the matching surface to resolve its own name:

| Surface     | Authenticated Worker id | Fleet secret name             |
| ----------- | ----------------------- | ----------------------------- |
| OpenClaw    | `openclaw`              | `atlas.mcp.openclaw-token`    |
| OpenCode    | `opencode`              | `atlas.mcp.opencode-token`    |
| OpenChamber | `openchamber`           | `atlas.mcp.openchamber-token` |
| Muse lane   | `muse-lane`             | `atlas.mcp.muse-lane-token`   |

Use the documented `fleet secrets put NAME` stdin path to save each token to both stores. Do not put values in shell arguments, shell history, a file in the checkout, a Nix expression/store, or a command transcript. Configure the selected client-generation secret expansion using the existing secret-to-environment pattern for that specific surface. OpenCode and OpenChamber are separate identities even if they share a daemon or host. Do not put one surface's credential in another surface's environment.

Prepare a mode-0600 temporary file outside the checkout containing the `AGENT_TOKENS` JSON object, populated by resolving the four vault names in a process that does not echo command tracing (`set +x`). Pipe that file to the normal Cloudflare Worker secret route:

```sh
wrangler secret put AGENT_TOKENS --name atlas-search < /secure/path/agent-tokens.json
```

Likewise provision the policy JSON above to `AGENT_POLICY` using a mode-0600 temporary file. The policy contains no credential, but use the same route so both deployed values have the same source and audit trail. Remove the temporary files immediately after successful writes, unset token-bearing shell variables, and confirm the secret names only with `wrangler secret list --name atlas-search`. Never run `cat`, `set -x`, or a command that prints the temporary token file. If a token is exposed in terminal output or logs, revoke/rotate it before proceeding.

A failed write is not a partial success. Re-read the deployed secret-name list and retry only after establishing which write succeeded. Do not issue probes until the four clients have refreshed their config generation and the active selected generation is confirmed on each.

## 3. Four-surface probe matrix

Run each row from the named real caller, using its normal selected mcpx/harness config and the identity in the table above. Do not use a direct curl with copied bearer credentials as a substitute for the calling surface. Capture the query/tool-call id, timestamp, config generation, returned `cache` status, corpus and `source_ref` for a positive hit, and the Worker audit event's `agent_id`, status, and cache outcome. Do not capture raw query text if it contains personal or sensitive material.

| Caller      | Required ceiling | Required allowlist             |
| ----------- | ---------------- | ------------------------------ |
| OpenClaw    | `shareable`      | `agent-memory`                 |
| OpenCode    | `personal`       | `repo-docs`                    |
| OpenChamber | `personal`       | `repo-docs`                    |
| Muse lane   | `personal`       | `fleet-memory`, `zettelkasten` |

For each surface:

1. **Positive + provenance:** ask a query with a known, non-sensitive hit in its allowed corpus. Confirm the response contains at least one hit whose `corpus` is in that row's allowlist and whose `source_ref` is populated. Confirm the effective ceiling/scope in the response metadata matches the row; a Worker 200 alone is not evidence of a hit or correct scope.
2. **Audit identity:** verify a corresponding `atlas_mcp_query` Worker log event names exactly that row's `agent_id`; the query is represented only by its hash. A hit served without the matching audit identity is a failed probe.
3. **Above-ceiling refusal:** choose a known indexed record classified strictly above the row's ceiling and search for a distinctive term that would match it. Confirm no result exposes that record and that no result/cache entry is served under a higher effective ceiling. For `openclaw`, use a `personal`-or-higher record; for the three `personal` callers, use a `local-only` or `secret-bearing` record. If no safe known fixture exists, record the test as **not run** and do not claim acceptance.
4. **Out-of-corpus refusal:** choose a known hit from a corpus absent from the row's allowlist (prefer `research-reports`, which is excluded from all four), query its distinctive term, and confirm that hit does not appear. Verify the request is enforced under exactly the row's corpus scope. A service response reporting a wider scope must fail closed (Worker 502/tool error), not be accepted.
5. **Wider-scope cache isolation:** from a temporary test identity with a wider scope that includes the chosen out-of-corpus corpus, run the same normalized query first and confirm a cache miss and the known positive hit. Then run the identical query from the narrow surface and confirm that the wider-scope result is not served (it must be a separate key/miss or a narrow-scope answer without the forbidden hit). Record both cache statuses. Remove the temporary test identity/credential and restore the exact four-entry `AGENT_TOKENS` and `AGENT_POLICY` immediately after this check; re-read secret names and verify the policy is back to the four-entry mapping.

If any required safe fixture is unavailable, the relevant row is incomplete; do not substitute a fabricated result. Do not place synthetic sensitive content into a live corpus just to make the probe pass.

## 4. Receipt template for issue #17146

Post one receipt per surface in this shape, with secret **names only**:

```text
Surface: <OpenClaw | OpenCode | OpenChamber | Muse lane>
Worker agent id: <openclaw | opencode | openchamber | muse-lane>
Worker secret names present: AGENT_TOKENS, AGENT_POLICY; caller vault name: <name>
Selected config generation: <generation/hash>; Atlas server: present
Policy: ceiling=<shareable|personal>; corpora=<comma-separated allowlist>
Positive: <query/tool-call id>; cache=<hit|miss>; hit corpus=<id>; source_ref=<path-or-URL>
Audit: event=atlas_mcp_query; agent_id=<id>; status=<status>; cache=<outcome>
Above-ceiling: <refused/no hit | not run + reason>; no wider result served: <yes/no>
Out-of-corpus: corpus=<id>; <refused/no hit | not run + reason>
Wider-cache isolation: wide=<identity/cache/hit>; narrow=<identity/cache/result>; forbidden hit leaked=<yes/no>
Outcome: <pass | incomplete>; evidence time (UTC): <timestamp>
```

Attach no token, token hash, raw authorization header, or secret-bearing query text. After four passing receipts and the temporary-identity cleanup are verified from deployed state, close #17146 and then its linked #8625 remainder as directed by the issue.

## 5. Rollback

If any caller gets the wrong identity/scope, an out-of-scope result, or a failed audit identity: stop all probes. Revert the affected client to a disabled Atlas server entry (not to the shared gate token), remove/revoke the affected surface credential from the Worker token map, and restore the last known safe policy through `wrangler secret put`. Verify the affected secret names and client generation without printing values. Record the failure and rotate any credential whose exposure is uncertain. Never widen a ceiling or corpus list as an on-the-spot workaround.
