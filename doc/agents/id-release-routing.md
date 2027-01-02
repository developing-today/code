# ID release routing and pre-merge checks

A green build or a plan-only Fleet run does not prove that a merge is
deployment-free. Several independent workflows can run on a single push.
Check the workflow files on current main, and account for changes to
those files in the proposed PR. This is an inventory, not permission to
publish.

| Surface                                    | Workflow                                                                                                                                                              | Trigger and observable result                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                    |
| ------------------------------------------ | --------------------------------------------------------------------------------------------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| ID shell builds                            | [id-shell-release.yml](../../.github/workflows/id-shell-release.yml)                                                                                                  | Manual dispatch selects an app and platform. Look for the resulting Actions artifact; do not interpret it as a published release tag.                                                                                                                                                                                                                                                                                                                                                                                            |
| ID runtime binary                          | [id-runtime-artifact.yml](../../.github/workflows/id-runtime-artifact.yml)                                                                                            | Manual dispatch uploads an Actions artifact for the selected checkout; it does not promote a Worker.                                                                                                                                                                                                                                                                                                                                                                                                                             |
| Public Launchpad and enabled Explorer jobs | [id-explorer-deploy.yml](../../.github/workflows/id-explorer-deploy.yml)                                                                                              | Manual dispatch, qualifying release events, or matching pushes to main. Shared ID package and app paths are included, with explicit exceptions for some readmes and Explorer test files. Roc test source can still match. Verify the publish and deploy jobs separately, along with the public revision. Android has a conditional job and a separate, manual recovery input.                                                                                                                                                    |
| Hosted Worker                              | [id-hosted-worker-deploy.yml](../../.github/workflows/id-hosted-worker-deploy.yml)                                                                                    | Manual dispatch or main pushes matching the hosted Worker paths. Verify this run separately from the public Launchpad run.                                                                                                                                                                                                                                                                                                                                                                                                       |
| ID mail Worker                             | [id-mail-worker-publish.yml](../../.github/workflows/id-mail-worker-publish.yml) and [id-mail-worker-promote.yml](../../.github/workflows/id-mail-worker-promote.yml) | Separate manual publish and promote workflows. An upload or receipt is not proof of promotion.                                                                                                                                                                                                                                                                                                                                                                                                                                   |
| ID book                                    | [id-docs.yml](../../.github/workflows/id-docs.yml) and [mcpx-docs.yml](../../.github/workflows/mcpx-docs.yml)                                                         | The first builds (on `workflow_call`, matching `main` pushes, nightly `17 7 * * *` UTC, and `workflow_dispatch`); the second builds on matching `main` pushes, nightly `17 7 * * *` UTC, and `workflow_dispatch`, and publishes the whole repository Pages site on `main` pushes or explicit `main` dispatch (not on nightly `schedule`). The active publish can finish; a newer matching push can replace a pending run. Both schedules are tracked in [fleet-schedule-registry.md](../fleet-schedule-registry.md) (Surface 4). |

## Verify the effect of a proposed merge

1. List the PR's changed files and resolve the current main commit.
2. On that commit, read each matching workflow's event, branch and path
   filters. Include workflows without a path filter and check conditions
   on jobs that publish, deploy, or promote. If the PR changes a workflow,
   inspect the proposed version as well.
3. Keep the affected surfaces separate. Plan-only or skipped promotion
   in [fleet-delivery.yml](../../.github/workflows/fleet-delivery.yml)
   (`push: [main]`, `7,37 * * * *` UTC recovery fallback, `workflow_call`,
   `workflow_dispatch`; tracked in [fleet-schedule-registry.md](../fleet-schedule-registry.md)
   Surface 4) does not suppress Launchpad, hosted Worker, or Pages workflows.
4. If the merge is authorized, check each matching run for the actual
   merged commit. Distinguish an artifact upload, a skipped deployment,
   and a successful live deployment. Do not use a different run or
   commit as proof.

The roadmap's proposed common product/platform version tags are not a
description of the current workflows. Migrating tags, signed release
manifests, or the book domain is separate from documenting this routing.
