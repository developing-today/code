# Cluster Resources

This directory contains all cluster resources that should be applied to cluster: `in-cluster`.
For example `Namespace` resources that are shared by multiple applications on the same namespace.

## Automation & Schedule Registry

Recurring repository CI and fleet delivery schedules—including
`.github/workflows/nix-ci.yml` (`17 8 * * *`, daily 08:17 UTC) and
`.github/workflows/fleet-delivery.yml` (`7,37 * * * *`, every 30 min UTC)—are
tracked in the central [Fleet Schedule Registry](../../../doc/fleet-schedule-registry.md).
