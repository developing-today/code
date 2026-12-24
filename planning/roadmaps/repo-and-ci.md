# Roadmap: repo-wide CI and automation

This file covers `.github/workflows`, the pm-dispatch automation (formerly Jules) and the way pull requests are triaged. Each project's own checks are in its roadmap. How to read this file: [planning README](../README.md).

## Now

Queue fleet reliability, OpenChamber dispatch, and pool and routing intelligence were listed here as well as in the fleet's roadmap. They are kept in one place now: [fleet](fleet.md).

| Title                            | Status      | Intent                                                                                                                                                                                                            | Links                                         |
| -------------------------------- | ----------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | --------------------------------------------- |
| Main is green and stays readable | in-progress | Get a full `id` verdict after the runner disk fixes and restore the benchmark check. Track new failures under #8976.                                                                                              | #8976, #29822, #30424                         |
| Main runs finish                 | in-progress | Since #29704 a new manual `id` dispatch on main waits for the active run. Check that three consecutive full dispatches reach a verdict. A replaced pending run does not count.                                    | #29507, #8985                                 |
| Open-PR clearance                | in-progress | Every open PR is merged, fixed and merged, or has a task.                                                                                                                                                         | #14166                                        |

## Next

| Title                              | Status      | Intent                                                                                                            | Links                           |
| ---------------------------------- | ----------- | ----------------------------------------------------------------------------------------------------------------- | ------------------------------- |
| Adopt the planning folder          | in-progress | New plans and roadmap changes go through `planning/`.                                                             | [planning README](../README.md) |
| GitHub and dynamic compute         | in-progress | Rulesets, CI capacity and elastic runners across the orgs, sized to what the fleet merges.                        | #8985                           |
| Everything keeps itself up to date | in-progress | A pin names the intended version, a gated path moves the running thing to it, and a census says when they differ. | #14134                          |

## Ideas

| Title                                | Status | Intent                                                                                                           | Links  |
| ------------------------------------ | ------ | ---------------------------------------------------------------------------------------------------------------- | ------ |
| Prevent repeated Bolt/Palette themes | idea   | The guard belongs in account-managed Jules prompts, outside this repo; carry it into the Bolt/Palette migration. | #15345 |

## Done

Completed work is recorded in GitHub — see closed issues and merged PRs.
