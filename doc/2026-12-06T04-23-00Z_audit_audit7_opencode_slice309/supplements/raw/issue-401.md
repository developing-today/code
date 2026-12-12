## Problem

After an upstream 401 for an Antigravity keyring access token whose stored expiry is still more than a minute away, the retry path can send the same rejected token again. `invalidate()` clears the in-memory cache, but `loadToken()` re-reads the keyring entry and accepts its still-future expiry, so it does not call the refresh-token endpoint. Repeated requests can keep failing until the keyring entry changes or its recorded expiry approaches.

## Evidence

- The merged Antigravity provider change is PR #1457. Its [Codex review finding](https://github.com/developing-today-forks/opencode/pull/1457#discussion_r4448844403) describes the rejected-token path.
- Current `packages/ai/src/providers/antigravity-auth.ts` still clears only the in-memory `cached` value in `invalidate()`, then reuses a keyring access token when `expiryMs - Date.now() > 60_000`.
- Related #2693 / PR #2763 fixed a different case: carrying the token endpoint's `unauthorized_client` facts through refresh classification. It does not force refresh after the provider API rejects an otherwise unexpired access token.

## Acceptance criteria

- When an upstream 401 rejects a keyring access token, the one allowed retry must obtain a refreshed token rather than resend the rejected token solely because its stored expiry is in the future.
- Preserve a bounded retry: a second rejection is returned as failure and does not loop.
- Tests cover an unexpired rejected access token, successful refresh to a new token, and a second 401.
- Keep the plan-backed auth path; do not add an API-key fallback.

## Scope

- Change Antigravity auth/retry handling and its tests only.
- Keep the already fixed token-endpoint status/OAuth-error propagation from #2693 intact.
