# Roadmap: Fleet

The fleet is the set of agents that work this repository and the ones around it, and the tool they do it through: the `fleet` binary (`pkgs/fleet`) with its queue, dispatch, search and proxy, the lanes that claim tasks and work them, and the pools of models and machines they run on. Where its work is planned and watched is the PM stack ([`pm-stack.md`](pm-stack.md)); this file is where the fleet itself is going.

Written on 2026-11-23 from the programme's epics and checked against them on 2026-12-24. A row's status is read from its issue's own labels on that day: an issue in review or in progress is `in-progress`, one filed with its steps and not started is `planned`, a design is `shaped`.

## Now

| Title                                                            | Status      | Intent                                                                                                                                                         | Links                          |
| ---------------------------------------------------------------- | ----------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------ |
| The queue lives in D1                                            | in-progress | Hosted and gateway bindings verified. Confirm the Hatch timer, three D1 refreshes with no Turso writes, priority-15 recovery and the supervised replica drill. | #22556, #14942, #14987, #23208 |
| Disk headroom on the laptop                                      | in-progress | Builds and worktrees never fill the disk that every local lane depends on.                                                                                     | #6797, #8988                   |
| The fleet tool: one door for coordination, mirroring and backups | in-progress | One tool owns every coordination route and every fallback, so no agent reaches a database, a mirror or a backup by a road of its own.                          | #8990, #8575                   |
| Unification slice 5: a local coordination replica                | in-progress | Work goes on when the database cannot be reached.                                                                                                              | #8583                          |
| Queue fleet reliability                                          | in-progress | A lane worker for every queue and certified shift reports, so the fleet runs for a week at a time without an operator's repairs.                               | #1233, #17145, #19567          |
| OpenChamber session dispatch                                     | in-progress | Larger code tasks run as OpenChamber sessions with admission control, and scheduled jobs move there from their wrappers.                                       | #1187, #2174, #1658            |

## Next

| Title                                                                | Status      | Intent                                                                                                                                                      | Links                      |
| -------------------------------------------------------------------- | ----------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------- | -------------------------- |
| Unification slice 7: label de-mirroring and the final reconciliation | planned     | The last of the old mirrors goes, and what is left is checked against the one home per fact.                                                                | #8585                      |
| Pool and routing intelligence                                        | in-progress | Lanes on every queue, live dispatch and babysitting, a steward for quota, a reviewer of the reviewers, and model choices measured against our own sessions. | #1334, #8991, #1340, #1342 |
| Quota operations that predict                                        | in-progress | Admission and placement act on a forecast of quota instead of on a wall already hit.                                                                        | #12694                     |
| Orchestration and dispatch                                           | in-progress | The design families for priority, dispatch, the life of a work item, sweeps and review jobs, and the slices that build them.                                | #9196, #12950              |
| More machines as job nodes                                           | in-progress | Machines join a pool and placement is designed around it. The PM stack's side of this is a second machine under its own key (#13492).                       | #2179                      |
| Connection performance                                               | in-progress | Streams that share one tunnel. The claim in one round trip has landed.                                                                                      | #5756                      |
| Fleet CA, credentials and secrets                                    | in-progress | The fleet's certificate authority, its credentials and its secrets, each behind a tested provider.                                                          | #9155, #9163               |

## Later

| Title                     | Status      | Intent                                                                                                                                      | Links  |
| ------------------------- | ----------- | ------------------------------------------------------------------------------------------------------------------------------------------- | ------ |
| Content-creation throttle | in-progress | A shared ledger and pacing budgets, with what was filed checked by reading it back. It warns today; enforcing waits on the evidence window. | #2227  |
| Any protocol as a carrier | shaped      | The fleet and `id` stay reachable over whatever transport happens to work.                                                                  | #13926 |
