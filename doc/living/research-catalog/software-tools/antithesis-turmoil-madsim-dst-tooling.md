# DST Tooling Landscape (`turmoil`, `madsim`, `shuttle`, Antithesis)

- **Slug**: `antithesis-turmoil-madsim-dst-tooling`
- **Category**: `software-tools`
- **Lane**: `lane-3` (`languages-apps-runtimes`)
- **Status**: `starter-draft` (`r1`)
- **Last Researched**: `2026-12-21`
- **Next Refresh**: `2027-01-21`
- **Tracking Refs**: `#20785`
- **Related Items**:
  - [Deterministic Simulation Testing in Rust (`turmoil` & `madsim`)](../topics-concepts/deterministic-simulation-testing-rust-turmoil-madsim.md)
  - [Testing Doctrine: PBT & MBT](../crosscutting/testing-doctrine-pbt-mbt.md)

## Overview

Rust teams adopting Deterministic Simulation Testing choose along a spectrum from **in-process async shims** (`turmoil`, `madsim`, `shuttle`) to **deterministic hypervisor fuzzing** (Antithesis) ([Awesome DST](https://github.com/ivanyu/awesome-deterministic-simulation-testing), [tokio-rs/turmoil](https://github.com/tokio-rs/turmoil)).

## Initial Takeaways & Open Questions

- **Complementary Layers**: `shuttle` explores concurrent thread interleavings for lock-free/mutex code; `turmoil`/`madsim` simulate multi-node Tokio networks and disks; hypervisor-level DST tests unmodified multi-language binaries (including C/Go/SQLite).
- **Next Deep-Research Questions**:
  1. Compare `turmoil` vs. `madsim` ergonomics for simulating `iroh` / QUIC UDP transports and SQLite/Turso storage.
  2. Evaluate lightweight Nix CI budgets for nightly seeded DST campaigns (10,000+ seeds/night).
