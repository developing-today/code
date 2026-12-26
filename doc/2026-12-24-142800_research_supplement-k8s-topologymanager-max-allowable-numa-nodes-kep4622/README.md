# Research Supplement: Kubernetes KEP-4622 TopologyManager `maxAllowableNUMANodes`

- Batch: `21513-b646` (`offset-producer-seat`)
- Track / Cells: Track F (`F853-F855`)
- References: `Refs #21513`, `Refs #18437`, `Refs #20785`
- Primary Source: https://github.com/kubernetes/enhancements/blob/master/keps/sig-node/4622-topologymanager-max-allowable-numa-nodes/README.md

## Overview

Kubernetes KEP-4622 (SIG Node) introduces a TopologyManager policy option
allowing cluster administrators to configure `maxAllowableNUMANodes` above the
legacy hardcoded default of 8 NUMA nodes. It targets high-end x86 sub-NUMA
systems, massively parallel ARM edge chips, and AI accelerator super-chips
that expose more than 8 NUMA nodes to kubelet.

## Core Specification Points

1. **Scope Without Policy Re-Architecture**: Existing TopologyManager policies
   remain unchanged; the KEP exclusively adds a policy option to raise the
   supported NUMA node ceiling at kubelet startup.
2. **Startup Validation Floor**: Kubelet parses the option as an integer via
   `strconv.Atoi` and aborts startup if the configured value is lower than
   `defaultMaxAllowableNUMANodes` (8), preventing invalid configurations from
   crashing kubelet during pod admission.
3. **Admission Latency Trade-Off**: Because TopologyManager hint bitmask
   enumeration scales combinatorially with NUMA node count, setting values
   substantially above 8 can degrade pod admission latency. Kubelet logs a
   warning on startup when a high value is configured.
4. **Feature Gate & Graduation**: Initially guarded by the
   `TopologyManagerPolicyBetaOptions` feature gate and graduated to GA in
   Kubernetes 1.31+ as the `max-allowable-numa-nodes` policy option.

## Implementation Notes for Scheduling Specs

- Reject any `maxAllowableNUMANodes < 8` deterministically at configuration
  validation time rather than clamping silently.
- Treat admission-time latency scaling as an explicit operational constraint
  when modelling topology-aware resource allocation on >8 NUMA hosts.
