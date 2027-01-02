# Laptop runtime and verification venues

## The active service on November 23

At 17:58–18:00 UTC on November 23, the AMD user unit `mcpx.service` was enabled, active and running. Its MainPID owned the listening Unix socket. A read-only `GET /v1/status` against that socket returned the same PID and version 0.1.0. Only the version, PID and pool name/live/tool count were projected. This procedure starts no daemon and executes no upstream tool. The unit's running executable and the user profile's CLI resolved to different Nix store outputs, both labelled 0.1.0. The corresponding source commits are unknown.

The repository declaration at `1f9bc15391ca` has 16 server names. The running unit reported the 15 names below. Atlas appears in the declaration and was absent from this unit's status. This observation narrows #8625's readiness gate. The follow-up below identifies which configuration the unit selected. Private config contents were not collected. [Declaration](https://github.com/developing-today/code/blob/1f9bc15391ca1c2efa639463a6369392456c27e5/home/common/mcpx-settings.nix) · [Status handler](https://github.com/developing-today/code/blob/1f9bc15391ca1c2efa639463a6369392456c27e5/pkgs/mcpx/internal/daemon/server.go#L994) · [Atlas acceptance](https://github.com/developing-today/code/issues/8625)

| Status measure             | Observed result                                                                                                                                                                                              |
| -------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| Names in the active unit   | antigravity, chrome-devtools, cloudrun, codebase-memory, codedb, codex-connectors, context7, deepwiki, desktop-commander, fff, fff-nix, fff-worktree, gopls-mcp-server, mcp-server-neon, sequential-thinking |
| Live instances             | All 15 pools reported zero at sampling time. Idle pool state alone cannot establish an outage.                                                                                                               |
| Tool metadata              | 14 pools reported a positive tool count. mcp-server-neon reported zero. No call or readiness probe established upstream health.                                                                              |
| Next Atlas acceptance step | Identify the daemon actually selected by each harness and compare its status with the declared server list before attempting any authorized per-client fixture.                                              |

## Which configuration reached the service

After the 18:06 UTC service restart, the active unit still reported 15 configured command-backed servers. The Atlas route returned HTTP 404. The service and the default configuration resolved to the same Nix store configuration. Its symlink timestamp was 02:25:41 UTC. The source commit adding Atlas was recorded at 03:06:29 UTC. This ordering and the observed server list explain why restarting the frontend alone did not load Atlas: the selected configuration generation predates the source change. The evidence applies to the observed unit. A different daemon or harness may select a different configuration. [Declaration commit](https://github.com/developing-today/code/commit/0e0d85e6f238224e963845dffc1157ee64c7375a) · [Atlas acceptance](https://github.com/developing-today/code/issues/8625)

Once an authorized configuration activation installs the intended generation, verify the unit reads that generation and exposes the Atlas namespace. Then collect the four independent client-fixture receipts, including identity, denial, audit and source attribution. A running unit or visible namespace satisfies only the first part.

## CI and release receipts

The newest completed `mcpx-test.yml` run returned by the main-branch workflow query was a failed manual dispatch at `4518255b08f8`. Its predecessor was cancelled. The November 22 schedule also failed. A venue claim needs the specific job, commit and asserted behavior. [November 23 failed dispatch](https://github.com/developing-today/code/actions/runs/45227606720) · [Cancelled dispatch](https://github.com/developing-today/code/actions/runs/45227033087) · [November 22 scheduled run](https://github.com/developing-today/code/actions/runs/45038359692)

The release API lists three v0.1.0 archives, Linux x86-64, Linux AArch64 and Darwin AArch64, plus SHA256SUMS. It records publication at 19:14:13 UTC on October 30. This receipt covers the GitHub release channel. GHCR publication remains a distinct acceptance check. [Release](https://github.com/developing-today/code/releases/tag/mcpx%2Fv0.1.0) · [Container publication](https://github.com/developing-today/code/issues/9900)

## Browser compatibility and existing-session coverage (January 2, #37281)

This is a source and test inventory, not authorization to attach to a browsing
profile. Evidence is classified as **declared** (source/configuration),
**isolated fixture** (real software on synthetic pages), or **hosted verified**
(an authenticated deployed call with policy and audit evidence). A declaration
is not a successful connection; a fixture is not proof about a live session.

### Browser protocol matrix

| Browser family                       | Native automation protocol                                         | Repository evidence                                                                                                                                                                        | Current coverage                                                              |
| ------------------------------------ | ------------------------------------------------------------------ | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ | ----------------------------------------------------------------------------- |
| Chromium, Helium                     | Chrome DevTools Protocol (CDP)                                     | Browser configuration in [nixos/environment/default.nix](../../../../nixos/environment/default.nix); pinned Chromium fixture in [real-browser-servers.nix](../../real-browser-servers.nix) | Declared local support; isolated Chromium MCP fixture; hosted unverified      |
| Chrome, Brave, Chromium-derived Edge | CDP (vendor/version dependent)                                     | Chromium family compatibility; names in the local configuration do not establish actual installed browser/adapter health                                                                   | Declared conventions only, not per-browser live verification                  |
| Firefox, Zen                         | WebDriver BiDi, not CDP on current Firefox                         | Browser configuration in [nixos/environment/default.nix](../../../../nixos/environment/default.nix) and [nixos/users/user/default.nix](../../../../nixos/users/user/default.nix)           | Declared local support; no browser-specific hosted receipt                    |
| Safari                               | WebDriver, or supported official Safari MCP on applicable versions | No repository fixture for Safari in this census                                                                                                                                            | Not verified; report unsupported/unavailable rather than pretending it is CDP |
| Other/unknown engines                | Discover the supported protocol and version; do not assume CDP     | No per-engine receipt                                                                                                                                                                      | Unsupported until capability is explicitly supported and tested               |

Vendor references: [Firefox 141 release notes (CDP removal)](https://developer.mozilla.org/en-US/docs/Mozilla/Firefox/Releases/141),
[Chromium debugging protection](https://developer.chrome.com/blog/remote-debugging-port),
[Edge DevTools protocol](https://learn.microsoft.com/en-us/microsoft-edge/test-and-automation/devtools-protocol),
[Safari WebDriver](https://developer.apple.com/documentation/safari-developer-tools/webdriver),
[Safari agent integration](https://developer.apple.com/documentation/safari-developer-tools/connecting-an-ai-agent-to-safari).
Compatibility is distinct from a permission: Chromium protects ordinary browser profiles,
and automation should not weaken that protection.

### Required browser-operation boundary

The caller may keep its explicitly authorized, compatible managed session.
Do not silently launch, restart, replace, switch profiles, or change browser flags.
If the requested session no longer exists, return unavailable. If the protocol
or operation is not supported by that session, return unsupported; never
substitute another engine or session as a fallback.

Authorization must cover the requesting owner/tenant and the approved host,
protocol, existing session, and operation. Enforce the grant at discovery and
use, including revocation, not just in the displayed tool list. Only explicit,
operation-scoped browser actions are in scope: navigation within authorized
origins, bounded screenshot, page/DOM snapshot, and filtered console
diagnostics. UI inputs, where supported and approved, must use the same boundary.
The native protocol is an adapter detail, not a blanket permission. Unrestricted
debugger traffic, arbitrary script/OS execution, browser credential or token
export, password/profile access, and unauthorized session/host access are
outside the supported contract. Audit outcomes without retaining sensitive
page data, private URLs, or credentials. No live session or profile was accessed
or reconfigured for this inventory.

### Defensive conformance inventory

The [real-browser package](../../real-browser-servers.nix) pins Playwright MCP and
matching Chromium separately from the general real-software closure.
The [nightly workflow](../../../../.github/workflows/mcpx-realsoftware-nightly.yml)
runs the `TestRealPlaywright*` subset. On January 1, the isolated browser job
and general real-software job succeeded in
[run 53148183112](https://github.com/developing-today/code/actions/runs/53148183112)
at `f421d278c4f6b7fa6d9b1e4277453f44477e9ee3`.
This is historical fixture evidence, not a deployed authorization receipt.

| Behavior                                               | Oracle and existing fixture                                                                                                                         | Evidence / remaining work                                                        |
| ------------------------------------------------------ | --------------------------------------------------------------------------------------------------------------------------------------------------- | -------------------------------------------------------------------------------- |
| Navigate, history, snapshot                            | Page marker returned by actual browser, previous marker restored, forward marker absent: [NavigateBack](../../internal/e2e/real_playwright_test.go) | Isolated Chromium verified                                                       |
| Click, drag, select, type, hover, key                  | Browser-visible DOM/result changes: [fixture suite](../../internal/e2e/real_playwright_test.go) and sibling select/type/hover/key tests             | Isolated Chromium verified                                                       |
| Console diagnostic                                     | Actual synthetic page console marker: [ConsoleMessages](../../internal/e2e/real_playwright_console_test.go)                                         | Isolated Chromium verified; filtered hosted output still unverified              |
| Screenshot                                             | Controlled fixture known visual/pixel marker, with unrelated pages absent                                                                           | No matching real Playwright receipt in this census                               |
| Session isolation                                      | Concurrent browser sessions return their own marker, never the other: [SessionIsolation](../../internal/e2e/real_playwright_test.go)                | Local process isolation verified; tenant/host-grant enforcement still unverified |
| Lifetime cleanup                                       | Managed test process disappears on stop: [BrowserProcessesDoNotSurviveStop](../../internal/e2e/real_playwright_test.go)                             | Isolated local fixture; not permission to stop an existing session               |
| Existing session preservation                          | Same opaque authorized session before and after repeated calls; no new/restarted/replaced session on unavailable or unsupported requests            | Required synthetic hosted adapter regression; unverified                         |
| Unauthorized host, protocol, command, origin or tenant | Denial with no action and no unrelated marker; discovery excludes unavailable capabilities                                                          | Required synthetic hosted adapter regression; unverified                         |
| Revocation and audit                                   | Previously valid operation denied after grant revoked; truthful, sanitized audit entry                                                              | Required synthetic hosted adapter regression; unverified                         |
| Firefox/Zen/Safari/other protocol availability         | Native-protocol fixture rather than a Chromium substitute; explicit unsupported/unavailable outcome where absent                                    | Unverified                                                                       |

The hosted [managed registry](../../worker/src/managed-mcp.ts) and
[upstream registry](../../worker/src/upstream-registry.ts) show generic managed
tool registration and filtering but no dedicated browser capability adapter
in this census. Generic scope filtering alone does not prove browser operation
or session enforcement. Keep #37281 open until authorized hosted adapter tests
demonstrate these gaps, with exact source ref, engine/protocol/version, fixture,
denial and audit results. No raw debugger relay or live profile changes are
needed for these conformance tests.

The [machine-readable compatibility catalog](../../browser-compatibility.json)
is versioned static source inventory. It deliberately has no runtime endpoint,
profile, session identifier or credential; it grants no access and makes no live
availability claim. A future authenticated status projection must follow the
[shared relay contract](https://github.com/developing-today/code/pull/37283)
and actual tenant/host/protocol/operation authorization. See #36467 and #37281.
