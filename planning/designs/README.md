# Designs

Design records for this repo live in [`doc/`](../../doc/). This folder holds none. Each record is a folder named `<UTC datetime>_<kind>_<name>`, with the document inside it. [`doc/DOCUMENTATION_PROTOCOL.md`](../../doc/DOCUMENTATION_PROTOCOL.md) says when a record is needed, how to append updates to it, and what to do when a newer design replaces an older one.

This folder exists so that the three planning levels (roadmap, design, plan) are all visible from [`planning/`](../README.md). It holds no records of its own.

Use the [design record template](../templates/design.md) for the sections a record should cover. Link the record from the roadmap row it belongs to.

The records that set the direction of the current work:

- [Issue #21492 design spikes](../../doc/2026-12-11T16-00-16Z_design_id-21492-feature-spikes/2026-12-11T16-00-16Z_design_id-21492-feature-spikes.md) — records the authoring, offline delta sync, and pure-world input-reflection proposals; count the design-spike criterion as resolved only after #21492's progress note links this record. The Inspector and Glk/Quetzal work stay open.
- [Next stage of the platform](../../doc/2026-10-17T15-00-00Z_architecture_next_stage_platform/2026-10-17T15-00-00Z_architecture_next_stage_platform.md), which orders Phase 11 and Phase 12 for `id`.
- [Remaining work after phase 8](../../doc/2026-10-11T11-08-42Z_design_remaining_work/).
- [Portable world surfaces](../../doc/2026-10-14T19-39-30Z_architecture_portable_world_surfaces/).

## Automation & Schedule Registry

Recurring repository automation and fleet delivery schedules—including
`.github/workflows/fleet-delivery.yml` (`7,37 * * * *`, every 30 min UTC) and
`.github/workflows/nix-ci.yml` (`17 8 * * *`, daily 08:17 UTC)—are tracked in
the central [Fleet Schedule Registry](../../doc/fleet-schedule-registry.md).
