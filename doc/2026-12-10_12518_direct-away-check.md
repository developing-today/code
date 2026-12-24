# #12518 Cloudflare direct-mode away-window check

Observed on 2026-12-10 UTC. The Cloudflare Worker already had direct mode
enabled before the away window: at 16:22:01Z, `/console/health` reported
`directEnabled: true`, `primary: true`, both direct tokens configured, and
successful self-checks for board, PRs, priorities, asks, census, done,
agents, pipeline, and question sets. The self-check timestamp was
16:13:54Z.

## Laptop-away window

The `pm-console.service` and its one-minute `pm-console-redeploy.timer`
were active before the check. The redeploy timer was stopped temporarily
so it could not restart the console during the acceptance window.

| UTC time            | Console service         | Redeploy timer          | Worker `hostSeen` | Direct mode |
| ------------------- | ----------------------- | ----------------------- | ----------------- | ----------- |
| 2026-12-10 16:21:48 | stop requested          | stopped                 | —                 | —           |
| 2026-12-10 16:22:01 | inactive                | inactive                | 16:21:37Z         | on; primary |
| 2026-12-10 16:23:46 | inactive                | inactive                | 16:21:37Z         | on; primary |
| 2026-12-10 16:26:04 | inactive                | inactive                | 16:21:37Z         | on; primary |
| 2026-12-10 16:27:10 | inactive before restart | inactive before restart | 16:21:37Z         | on; primary |
| 2026-12-10 16:27:15 | active                  | active                  | 16:27:12Z         | on; primary |

The confirmed inactive interval lasted 5m09s (16:22:01Z–16:27:10Z), and
the stop request to restart lasted 5m22s. The Worker continued to answer
health throughout; its last laptop report stayed at 16:21:37Z while the
console was stopped, then advanced to 16:27:12Z after restart. Both the
service and timer were restored to their original active state.

## Regression coverage

Remote Fleet run
[dezren39/fleet#48592431816](https://github.com/dezren39/fleet/actions/runs/48592431816)
passed 301 tests across `edge.test.ts`, `direct.test.ts`, and
`edge-queue-door.test.ts`. `edge.test.ts` includes the reply idempotency
check: a device's repeated `ask.reply` with the same action ID posts one
GitHub comment, returns the same result after an edge restart, and does
not repeat the write.

## Evidence boundary

This confirms the laptop console remained down for more than five minutes
while the deployed Worker remained direct-enabled and its previously
successful nine-kind self-check stayed available. It also confirms that
the Worker did not receive a new laptop report during the stop and did
receive one after restart.

No authenticated console browser was available in this session, and the
health endpoint exposes control-plane status rather than rendered board,
PR, or prompt contents. No prompt reply was sent. Therefore this check
does not establish that the signed-in app displayed fresh board/PR/prompt
data during the outage or that a real prompt reply appeared exactly once
across laptop recovery. Existing `edge.test.ts` coverage exercises those
reads and the idempotent reply path with the real classes and stand-ins;
it is not a live authenticated UI observation. #12518 remains open for
that remaining acceptance evidence.
