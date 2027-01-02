# References

This directory holds shared reference material, external standards, and specifications referenced across documentation packages.

## Structure

- Design records reference documents here when citing shared specifications or external standards.
- Project-specific references that belong to a single package live within that package's directory instead.

## Automation & Schedule Registry

Scheduled workflows covering this area are indexed in the [Fleet Schedule Registry](../fleet-schedule-registry.md):

- [`fleet-delivery.yml`](../../.github/workflows/fleet-delivery.yml) (`push` to `main`, `7,37 * * * *` every 30 minutes at :07 and :37 UTC, `workflow_call`, and `workflow_dispatch`): Drives scheduled fleet delivery and automation dispatch.
- [`fleet-docs.yml`](../../.github/workflows/fleet-docs.yml) (`push` to `main`, `17 7 * * *` daily at 07:17 UTC, and `workflow_dispatch`): Runs scheduled documentation maintenance and registry checks.
