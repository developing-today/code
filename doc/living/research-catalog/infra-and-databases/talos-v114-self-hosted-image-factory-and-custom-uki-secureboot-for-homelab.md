---
slug: talos-v114-self-hosted-image-factory-and-custom-uki-secureboot-for-homelab
title: "Designing a Self-Hosted Talos v1.14 Image Factory & Custom-Key UKI SecureBoot Pipeline for Threadripper Homelab"
category: infra-and-databases
lane: databases-authz-infra
status: r1
last_researched_at: "2026-12-22"
next_refresh_at: "2027-02-01"
related_items:
  - talos-linux-v114-sep-2026-sandboxd-image-factory-only-secureboot-lockdown-and-omni-2026.md
---

# Designing a Self-Hosted `Talos v1.14` `Image Factory` & Custom-Key UKI `SecureBoot` Pipeline for Threadripper Homelab

## Starter Summary

Applies [`Talos Linux v1.14` (`Image Factory`-only installers + `lockdown=integrity` UKI `SecureBoot`)](talos-linux-v114-sep-2026-sandboxd-image-factory-only-secureboot-lockdown-and-omni-2026.md) to bare-metal Threadripper cluster provisioning with custom PK/KEK/db keys.

## Key Questions for `r2` Promotion

1. **System Extensions**: Pin exact `Image Factory` schematic extensions (`nvidia`, `drbd`/`iscsi-tools`, `qemu-guest-agent`) for Threadripper nodes.
2. **TPM2 + `imager` Flow**: Automate `talosctl gen secureboot uki|pcr` key custody and rolling minor-version upgrades ahead of `Omni` support floors.

## Primary Citations

- [OneUptime — Configuring `SecureBoot` with `Talos Linux` (Mar 3, 2026)](https://oneuptime.com/blog/post/2026-03-03-configure-secureboot-with-talos-linux/view)
