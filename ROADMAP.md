# Roadmap

This is the overall roadmap for the repository. The repo holds several projects that move on their own schedules, so each has a roadmap file in [`planning/roadmaps/`](planning/roadmaps/). This page shows where they stand next to each other. How the roadmap works, and how it connects to design records and plans, is in [`planning/README.md`](planning/README.md).

A row here records intent. It does not settle a product question and it is not a go-ahead to build.

## Projects

| Project                                                           | Roadmap                                                   | Current focus                                                                                                                                                                                    |
| ----------------------------------------------------------------- | --------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| `id`, the peer-to-peer CLI and worlds platform                    | [id](planning/roadmaps/id.md)                             | Complete the pre-merge gate (#12229). The Phase 12 audit met all nine criteria. Verify the release gate on current main before tagging `id/v0.12.0` (#12231).                                    |
| `mcpx`, the MCP gateway and Code Mode runner                      | [mcpx](planning/roadmaps/mcpx.md)                         | Verify the push on the release commit (#12231), then gateway parity (#8993) and the backlog in its recorded order (#1900).                                                                       |
| The NixOS flake and infra manifests                               | [nixos-and-infra](planning/roadmaps/nixos-and-infra.md)   | The laptop rebuilds itself daily behind health gates (#18338); today it defers while a desktop session is open (#20473)                                                                          |
| Repo-wide CI and automation                                       | [repo-and-ci](planning/roadmaps/repo-and-ci.md)           | Get a full `id` verdict after the disk fixes (#29822), address the benchmark regression (#30424) and clear open PRs (#14166).                                                                    |
| The basement home cluster (Talos, Cozystack)                      | [basement-cluster](planning/roadmaps/basement-cluster.md) | Nothing built yet. Everything waits on two physical steps: the hardware inventory (#1080) and power and space (#1083)                                                                            |
| The PM stack (Kaneo, Pad, Grist, the aggregator, the queue fleet) | [pm-stack](planning/roadmaps/pm-stack.md)                 | Everything that can leaves the laptop for Workers and D1 (#14866, 15 of 29 children closed); the coherence epic #1184 has 9 of 20 children open                                                  |
| The fleet: the agents, their tool, queue and pools                | [fleet](planning/roadmaps/fleet.md)                       | Finish the queue's move to D1 (#22556), get disk headroom back on the laptop (#6797), then the local replica (#8583)                                                                             |
| Atlas, the search and memory index                                | [atlas](planning/roadmaps/atlas.md)                       | The backup mesh (#9093, 13 of 17 children closed) and getting secret-bearing rows out of the production store (#8479)                                                                            |

## Now, across the repo

Order set on 2026-12-24 from the live state of the open issues. It replaces the order of the [results-first plan](planning/plans/2026-11-21_results-first.md), most of which has landed; the plan keeps the evidence and the progress log.

1. **Disk headroom on the laptop.** 70 GB of 3,371 GB is free (2.1%), against the watchdog's floor of 10% (#6797, #8988). A full disk stops the fleet.
2. **Finish the queue's move to D1.** Production claims reach D1 (#22556, #14942). Verify three scheduled snapshot refreshes and the replica drill (#14987). Four priority-15 tasks remain blocked after the December 14–16 rejections (#23208).
3. **Test `id` before it merges.** The smoke path landed in #29706. The batched gate still needs ten consecutive green batches and two qualifying weeks (#12229).
4. **Verify the release gate before tagging `id/v0.12.0`** (#12231). [Audit 9](doc/2026-12-24T08-43-39Z_phase_id_phase12_exit_audit_rerun/2026-12-24T08-43-39Z_phase_id_phase12_exit_audit_rerun.md) met all nine exit criteria. The [release gate](.github/ci-policy.md#release-gate-1782) separately requires all ten workflow signals on a current main candidate, including an `mcpx` push on that exact commit.

## Next

1. Secret-bearing rows leave the Atlas production store: #8479, #12406, once the four safeguards close.
2. The PM stack's hosted read surfaces: #14945, then #14946 and #14947.
3. Sign-in across our own services: #9077, under the identity provider story #13658.
4. Atlas answers agents over MCP: #8625.
5. The remaining #9106 rows, in their recorded sequence.

## Later

1. `id` product lines held behind a named trigger — currency, jurisdictions, boards and notes, messaging, the serverless edition, importers. The triggers are in the results-first plan's Later table; nothing is dropped.
2. `mcpx` policy and auth: write policy, argument rules, principals, bearer token.

## Themes that cross projects

| Theme                                      | Where it shows up                                                                                                                      |
| ------------------------------------------ | -------------------------------------------------------------------------------------------------------------------------------------- |
| A CI result people believe                 | `id` flakes and out-of-disk failures, dispatch runs that skip, concurrency groups that drop runs                                       |
| One source of truth per component          | `mcpx` lives only here; `dezren39/darwin-nix` builds it from a pinned input, and the OpenCode and OpenChamber forks consume the result |
| Handing a running service to its successor | `mcpx` daemon takeover, `id` takeover of idle connections, the OpenCode `serve` handover                                               |

## Related repositories

| Repository                           | Relation                                                                                                                                        |
| ------------------------------------ | ----------------------------------------------------------------------------------------------------------------------------------------------- |
| `dezren39/darwin-nix`                | The macOS flake. Builds `mcpx` from here via a pinned source-only input; its vendored copy was deleted on 2026-10-19 (dezren39/darwin-nix#468). |
| `developing-today-forks/opencode`    | OpenCode fork. Calls the `mcpx` CLI and daemon.                                                                                                 |
| `developing-today-forks/openchamber` | OpenChamber fork, built against the fork of OpenCode.                                                                                           |

## Done

Completed work is recorded in GitHub — see closed issues and merged PRs.
