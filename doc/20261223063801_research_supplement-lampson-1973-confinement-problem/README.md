# Lampson (1973): A Note on the Confinement Problem

## Scope and Context

- **Batch / Track**: `21513-b572` / Track A (`A760-A762`)
- **Primary Paper**: Butler W. Lampson, _"A Note on the Confinement Problem"_, _Communications of the ACM_, Vol. 16, No. 10, pp. 613-615 (1973)
- **Secondary References**:
  - [The Confinement Problem in the Presence of Faults (ICFEM 2012)](https://harrisonwl.github.io/assets/papers/icfem12.pdf)
  - [Sandboxes & Execution Isolation Overview](https://ai.engineer/topics/sandboxes-and-execution-isolation)

## Problem Statement

Classical access control restricts which subjects can invoke or read an object, but does not by itself prevent an untrusted service from leaking sensitive inputs it legitimately receives during a call. Lampson's confinement problem extends protection analysis to **information exits** and **state retained across calls**: ensuring that a confined program cannot transmit caller-supplied data to unauthorized observers or persist it for later retrieval.

## Three-Channel Taxonomy

Lampson categorizes potential leakage paths out of a confined execution environment into three classes:

1. **Legitimate Channels**: Intended outputs and protocol surfaces of the service itself -- such as return values, messages, or accounting/billing records -- that can encode hidden bits if not tightly constrained.
2. **Storage Channels**: Persistent or shared system state written by the confined process and read later by another principal, including retained memory, temporary files, shared mounts, and surviving file descriptors.
3. **Covert Channels**: Shared-system behaviors not designed for data transfer (such as CPU timing, lock contention, or resource exhaustion) modulated by the confined process to signal information to a colluding observer.

## Implications for Modern Sandboxes

- **Address Spaces Are Insufficient**: A separate address space or restricted filesystem root (`chroot`/container rootfs) does not automatically guarantee confinement if open descriptors acquired prior to confinement survive `exec`, if bind mounts expose live host storage, or if symlinks and mount crossings redirect trusted exporters.
- **State Scrubbing Between Calls**: Confined workers handling multi-tenant inputs must eliminate retained memory and ephemeral filesystem state between invocations, and isolate shared-resource telemetry to bound covert-channel bandwidth.
