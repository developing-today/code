## Audit finding: provider scope is not package ownership

Source: merged PR [#1874](https://github.com/developing-today-forks/opencode/pull/1874), original acceptance [#1858](https://github.com/developing-today-forks/opencode/issues/1858). AUDIT-7 Lane 4, task 27725 / lane any-o. No issue was reopened.

The settings-fold guard landed, but the request-hook guard treats a self-declared `options.providerID` as ownership. In current main `4dcdc165d3379f5442a57687666b4c0bc4669c45`, `packages/core/src/plugin/hooks.ts:102–110` skips differently scoped hooks and warns only when `entry.options?.providerID !== providerID`. A conflicting/unrelated plugin registering `{ providerID: "claude-code" }` therefore retargets that provider without a warning. `entry.owner` is only log metadata; no comparison to the provider's seated package exists. The existing `provider-ownership.test.ts` scoped-hook test explicitly expects no warning without establishing package ownership.

This contradicts #1858's criterion: a plugin that does not own the targeted provider cannot silently retarget its requests. #1858 also explicitly required a recording-listener test with a conflicting plugin loaded. #1874's body substitutes a fold-layer unit test, while its unscoped hook test demonstrates that the rewritten URL survives; no request/listener assertion was added.

### Bounded fix and acceptance

- Start with a regression: register a hook attributed to an unrelated/conflicting plugin but scoped to the target provider; assert it cannot silently rewrite the target's baseURL.
- Derive ownership from the declared and seated package/plugin attribution, not providerID scope alone. A non-owner rewrite must at least warn with plugin and provider named; preserve legitimate owned-provider hooks.
- Add the missing conflicting-package integration/recording-listener test. For the diagnosed untrusted-plugin case, keep the request at the configured/native URL (e.g. reject that conflicting package's rewrite); document how this satisfies the original warn-or-block criterion without claiming warning alone preserves a destination.
- Keep package-less user-settings folding and genuine owning-plugin behavior working; run targeted ownership and session-request tests remotely.

Later-completion/dedup check: merged PR/issue searches for #1858, #1874, ownership, recording-listener, hijack and scoped hooks, plus current hooks/test source. Related #2202→#2210 (transform overlays), #2317→#2318 (catalog URL pin), and #2838 (activation) do not repair this path. No existing follow-up covering these two criteria was found. Full public raw sources will be retained in the slice-307 audit report.

This is a source-reproduced missing ownership predicate and acceptance-test gap, not a claim that a live production plugin currently exploits it. Fixing fork runtime code is outside this audit receipt packet; this issue is enqueued in the owning pilot queue in the same pass.
