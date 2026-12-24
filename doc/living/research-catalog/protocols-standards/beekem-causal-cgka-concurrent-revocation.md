# BeeKEM — Causal Continuous Group Key Agreement & Concurrent Revocation

- **Slug**: `beekem-causal-cgka-concurrent-revocation`
- **Category**: `protocols-standards`
- **Lane**: `lane-2` (`decentralization-and-protocols`)
- **Status**: `starter-draft` (`r1`)
- **Last Researched**: `2026-12-21`
- **Next Refresh**: `2027-01-21`
- **Tracking Refs**: `#20785`
- **Related Items**:
  - [Keyhive & Subduction Local-First Causal E2EE](./keyhive-subduction-local-first-causal-e2ee.md)

## Overview

**BeeKEM** is Keyhive's causal Continuous Group Key Agreement (CGKA) protocol designed by Ink & Switch to provide forward secrecy (FS) and post-compromise security (PCS) for local-first groups without a central Delivery Service ([Keyhive Dev Notebook](https://www.inkandswitch.com/keyhive/notebook/)).

## Initial Takeaways & Open Questions

- **Partition Tolerance over Linear Epochs**: Unlike MLS TreeKEM (which requires linear epoch ordering), BeeKEM tracks key-tree updates over a causal DAG so partitioned peers can concurrently add members or rotate keys and converge upon reconnection.
- **Next Deep-Research Questions**:
  1. Compare BeeKEM's blanking/resolution overhead on concurrent updates against Causal TreeKEM and `p2panda-encryption` (DCGKA).
  2. Track formal proof/audit status of `keyhive_core`'s BeeKEM implementation as it moves toward 1.0.
