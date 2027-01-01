# Projects

This directory contains all of your `argocd-autopilot` projects. Projects provide a way to logically group applications and easily control things such as defaults and restrictions.

### Creating a new project

To create a new project run:

```bash
export GIT_TOKEN=<YOUR_TOKEN>
export GIT_REPO=<REPO_URL>

argocd-autopilot project create <PROJECT_NAME>
```

### Creating a new project on different cluster

You can create a project that deploys applications to a different cluster, instead of the cluster where Argo-CD is installed. To do that run:

```bash
export GIT_TOKEN=<YOUR_TOKEN>
export GIT_REPO=<REPO_URL>

argocd-autopilot project create <PROJECT_NAME> --dest-kube-context <CONTEXT_NAME>
```

Now all applications in this project that do not explicitly specify a different `--dest-server` will be created on the project's destination server.

## Automation & Schedule Registry

Recurring repository CI and fleet delivery schedules—including
`.github/workflows/nix-ci.yml` (`17 8 * * *`, daily 08:17 UTC) and
`.github/workflows/fleet-delivery.yml` (`7,37 * * * *`, every 30 min UTC)—are
tracked in the central [Fleet Schedule Registry](../doc/fleet-schedule-registry.md).
